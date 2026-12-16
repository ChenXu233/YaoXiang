---
title: 'RFC-027a: Explicit Measure for Termination Checking'
status: 'Under Review'
author: 'Chenxu'
created: '2026-09-14'
updated: '2026-12-12'
issue: '#318'
impl_status: 'partial'
---

# RFC-027a: Explicit Measure for Termination Checking

## Summary

RFC-027 §7 defines the criterion for termination checking as **refinement types** (a refinement
means entering verification mode), while §6.9 gives the language form of the explicit measure (the
built-in predicate `Terminates`, a core primitive alongside `Int` and `Never`). Both are
language-design decisions covered by the parent RFC and have been finalized.

This sub-RFC takes on the implementation mechanisms: how obligations are generated from computation
structures, how the decision pipeline is orchestrated, how diagnostics report errors and provide
guidance when a proposition cannot be proved, how measures are shared across mutually recursive
functions (SCC optimization), and how error codes are registered. **The language semantics are not
repeated**; this RFC specifies only the mechanisms.

## Motivation

### Why a Sub-RFC Is Needed

The criterion (refinement types entering verification mode) and the form (`Terminates` written in
the type position) were settled at the language level in RFC-027. The remaining issues are too
fine-grained and would bloat the parent RFC:

- Where obligations come from (recursive call sites, loop back edges, path guards)
- How to compare a measure when it returns a tuple (lexicographic expansion)
- Whether well-foundedness and strict decrease are two independent obligations or one combined
  obligation
- How automatic exploration and explicit measures coexist in the same pipeline
- How mutually recursive functions avoid repeatedly specifying and verifying the same measure
- How to report an error while also providing **guidance** when a proposition cannot be proved

### Trigger

This direction was prompted by #318: non-structural recursion (gcd-like non-directly-decreasing
recursion, mutual recursion, merge partitioning) exceeds the template sequence for measure
exploration (all four strategies in RFC-027 §6.2–6.5 take either a “variable of a bounded type” or a
“target type + swap operation” as input), and it cannot be rewritten into an analyzable iterative
pattern without sacrificing readability. The reconsideration clause in RFC-027’s “Open Questions”
section is thereby activated.

## Proposal

### Relationship with Automatic Exploration

Explicit measures and automatic exploration **share exactly the same proof pipeline** and verify the
same set of obligations: the producer (including the SMT producer) submits a candidate certificate,
`Kernel::check` decides it, and `unsat` does not lead directly to `Proved` (RFC-027 §8); a disproof
produces an error with a counterexample, while failure to prove produces an error with checking
guidance. `L0` skips the termination proof; `L1` verifies only the explicit `Terminates(m)` and does
not run automatic exploration; `L2` runs automatic exploration for a `while` whose measure variable
has a refinement annotation and likewise verifies the explicit measure.

This means that both paths share all downstream mechanisms—obligation generation, decision-making,
lexicographic expansion, and diagnostic formatting all have a single implementation.

### Obligation Generation

For a function `f` and a measure `m`, generate two **independent** obligations, expanded at each
recursive call site (including cross-function calls within an SCC):

1. **Well-foundedness**: `m(args) >= 0`—the measure lies in the natural numbers. When the measure
   returns a non-natural-number type, use the lower bound under an appropriate well-founded ordering
   for that type. Infer this from parameter refinements; when it cannot be inferred, it remains an
   unproved obligation and must be reported as an error according to the “Decision pipeline.” There
   are no residual obligations that may be skipped. A loop’s well-foundedness obligation carries the
   loop condition as a guard: the measure is required to be nonnegative only while the loop
   continues executing.
2. **Strict decrease**: At every call site, `m(callee_args) < m(caller_args)` is decided under a
   **path guard**—the guard comes from the branch condition containing the call site and reuses
   RFC-009a path-condition collection.

The two obligations are independent rather than combined because their failure directions differ: a
well-foundedness failure indicates that the measure’s value domain is incorrect (for example, `Int`
may be negative), whereas a decrease failure indicates that the recursive arguments are not moving
in that direction. Diagnostics must distinguish the two to provide the correct checking guidance
(see the “Diagnostics” section).

**Loops work analogously**, with “call site” replaced by “back edge”: on every execution path
through the loop body, `m(next_state) < m(current_state)`, with guards derived from the loop
condition and branches in the body.

**Lexicographic expansion**: When `m` returns a tuple `(m₁, …, mₖ)`, the obligation is expanded
according to lexicographic comparison into a disjunction
chain—`(m₁' < m₁) ∨ (m₁' == m₁ ∧ m₂' < m₂) ∨ …`. The expansion is performed on the
**obligation-generation side**; the SMT side retains linear fragments and does not depend on native
solver support for lexicographic ordering.

**The measure itself must be evaluable at compile time**: `m` must be a function whose evaluation
can be proven through constant folding or structural recursion—recursively deferring the termination
problem to another unproved function is forbidden (to prevent infinite regress). Pathological
measures are caught by the existing E4012 (constant recursion too deep) and structural checks.

### Decision Pipeline

```
1. L0 → 跳过终止证明，不生成终止义务
2. L1 → 仅对类型位给出的显式测度（Terminates）生成义务并判定，不运行自动探索
3. L2 → 对度量变量带精化标注的 while 运行四策略模板序列（RFC-027 §6.2–6.5）；显式测度同样生成义务
4. 候选测度 → 生成义务 → producer 交候选证书、Kernel::check 判定 → Proved
5. L2 探索失败且未给出显式测度 → E4021（终止无法证明，附建议的检查方向）
6. 义务被判伪（反例经内核确认）→ E4022（测度不成立，附反例）；义务证不出（含求解器不可得时的未判定）→ 编译错误，附检查方向（见「诊断」）
```

These entry points follow the verification layering in RFC-027 §7. Ordinary types without a
refinement and without an explicitly supplied `Terminates(m)` do not generate termination
obligations.

### Anchor: Unary and Binary Forms

RFC-027 §6.9 defines two arities; this RFC explains where each applies:

| Form                    | Anchor                         | Placement                                                                                                                                                             |
| ----------------------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Terminates(m)`         | Name of the containing binding | Default form at the definition site—self-recursive functions and loops                                                                                                |
| `Terminates(FnType, m)` | Explicit function type         | When the function type to which the measure belongs must be specified explicitly (the measure is defined elsewhere, or the same measure serves multiple computations) |

These are not two constructs but two arities of the same predicate: a termination obligation always
applies to “the computation denoted by the type position in which the refinement appears.” Mutual
recursion **does not require** the binary form—each of the two functions can use its own unary form,
and the sharing relationship is identified by the SCC (see the next section).

### SCC: Measure-Sharing Optimization

If a group of mutually recursive functions (a strongly connected component in the call graph) shares
the same measure, the obligation on a cross-function edge is
`m_callee(callee_args) < m_caller(caller_args)`, which degenerates to a decrease under the same
measure when the members share it.

**This is an optimization, not a prerequisite for correctness**: without sharing, each function can
specify its own measure and form its own closed loop. The value of SCC is identifying that “this
group uses the same measure,” eliminating repeated specification and repeated verification.

A new **function-level call graph and SCC collection** is required—the existing `TypeDepGraph`
records dependencies between type annotations on variables (the VC trigger in RFC-027 §6.1); it is a
variable-level graph and cannot be reused.

### Examples

#### gcd: Non-Structural Recursion

```yaoxiang
// Measure: an ordinary function that can be unit-tested and reused
gcd_measure: (a: Int, b: Int) -> Int = { b }

gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}
```

Obligation generation:

1. **Well-foundedness**: `gcd_measure(a, b) >= 0`, that is, `b >= 0`—derived directly from the
   parameter refinement `NonNegative(b)`. Without this refinement (`b: Int`), the obligation cannot
   be proved, so an error is reported according to the “Decision pipeline,” with a suggestion to add
   the lower-bound refinement
2. **Strict decrease**: The sole recursive call site is `gcd(b, a % b)`, with path guard `b != 0`;
   the obligation `gcd_measure(b, a % b) < gcd_measure(a, b)` expands, after substituting the
   measure body, to `a % b < b`
3. **Decision**: The producer proves that the negation `b > 0 ∧ a >= 0 ∧ a % b >= b` is
   unsatisfiable and submits a certificate; `Kernel::check` replays it → `Proved` (`a % b` lies in
   `[0, b)` for nonnegative operands). The two actual arguments of the recursive call must also
   satisfy the callee’s parameter refinements (`b > 0`, `a % b >= 0`); those are ordinary call-site
   obligations (RFC-027 §3), decided separately from the termination obligations

#### Loop: An Anonymous Construct Gains a Denotation

```yaoxiang
loop: (n: Int) -> Int = {
    mut i: Int = 0
    acc: Terminates(n - i) = while i < n {
        i = i + 1
        i
    }
    return acc
}
```

The `Terminates(m)` refinement applies exactly to the value type of the loop body’s tail expression,
and the anchor is supplied by the binding name `acc`—the loop can therefore **be denoted**,
eliminating the blind spot where “an anonymous construct has no denotation.” This also explains the
unity of the two arities: an obligation always applies to the computation denoted by the type
position in which the refinement appears; there is no difference between functions and loops.

**Note the tail of the loop body**: The value of a `while` is the value of the loop-body block (spec
§2.9). If the tail is written as the assignment statement `i = i + 1`, the block’s value is `Void`,
and `return acc` returning `Void` from `-> Int` is invalid. The example above adds the tail
expression `i` after the assignment to provide that value—this example presents only the correct
form.

All obligations carry the guard `i < n`: well-foundedness `n - i >= 0`—the guard yields `n - i > 0`
→ Proved; decrease `(n - i') < (n - i)`, which becomes `1 > 0` after substituting `i' = i + 1` →
Proved.

#### Mutual Recursion: SCC-Shared Measure

```yaoxiang
nat: (n: Int) -> Int = { n }

is_even: (n: NonNegative(n)) -> Terminates(nat) = {
    if n == 0 { return true }
    return is_odd(n - 1)
}
is_odd: (n: NonNegative(n)) -> Terminates(nat) = {
    if n == 0 { return false }
    return is_even(n - 1)
}
```

Each function carries the unary form of `Terminates(nat)`, and its parameters carry lower-bound
refinements—without them, well-foundedness `nat(n) >= 0` cannot be proved. After SCC collection, the
two functions are identified as sharing the same measure; the cross-function edge obligation
`nat(n - 1) < nat(n)` holds under the guard `n != 0`, and both functions are verified in one closed
loop.

Without SCC identification, each function can still verify the same obligation independently—it
merely repeats the verification once. This confirms that SCC’s role is an optimization.

### Diagnostics

**Both well-foundedness and strict decrease must be `Proved`; failure to prove either also produces
an error, and diagnostics distinguish the failure category through the accompanying guidance.** This
is consistent with the parent RFC-027 §6.8 (decrease and well-foundedness each submit a certificate
verified by `Kernel::check`) and §12.2 (`Unproven` must not be silently accepted). The suggested
guidance for each of the four failure categories is:

| Failure                          | Result        | Suggested guidance                                                                                                                                                                  |
| -------------------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Well-foundedness unproven        | Compile error | Whether the measure has a lower bound over its possible values (for example, whether an `Int` measure needs `>= 0`); add a lower-bound refinement to the parameter or loop variable |
| Strict decrease disproved        | E4022         | Whether the recursive arguments actually move in the measure’s decreasing direction; include a counterexample                                                                       |
| Strict decrease unproven         | Compile error | As above, without a counterexample; whether the path guard is strong enough                                                                                                         |
| No measure and exploration fails | E4021         | Suggest binding a name for the computation and supplying a measure in the type position (RFC-027 §6.9)                                                                              |

Counterexample presentation follows the RFC-013 diagnostic-message specification. Under nonlinear
path guards, Sat counterexamples may be unintuitive—this is recorded as a known limitation and will
evolve with RFC-013.

### Error Codes

Align with the E4xxx proof-failure family (E4018 refinement-predicate violation, E4020 proof
function required):

| Proposed Code | Name                         | Trigger                                                                                                    |
| ------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------- |
| E4021         | Termination cannot be proved | Exploration fails and the type position has no explicit measure (suggest providing a `Terminates` measure) |
| E4022         | Measure does not hold        | A measure obligation is disproved (include a counterexample confirmed by the kernel)                       |

The final numbering is subject to the state of the RFC-013 registry at implementation time (the
validity of the code range is enforced by the build.rs gate).

The diagnostic code for an unproved obligation after an explicit measure is supplied (reusing E4021
“termination cannot be proved,” or using the general `Unproven` code) will be decided during the
implementation round according to the RFC-013 registry. This document specifies only two things: an
error must be reported, and the diagnostic must include checking guidance.

### Existing Defects in the Diagnostic Layer

In the current implementation, termination failures within scope are reported as **E8001 “internal
compiler error”** (`Unproven` is formatted as an ICE)—termination checking is not an ICE, and
occupying this code both misleads users and masks genuine failures. This RFC fixes that as well:
termination failures within scope use E4021/E4022, and the ICE code is returned to genuine internal
errors.

### Compiler Changes

| Component                           | Change                                                                                                                                                                                                                                                             |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `typecheck/layers/termination.rs`   | Unify the interface (the exploration path and the explicit-measure path share obligation generation and decision-making); integrate Z3 (production injects `default_solver()` in `checker.rs`; it is not injected under wasm; unit tests may inject a stub solver) |
| Function call graph + SCC (**new**) | There is no cross-function call graph in the repository—`TypeDepGraph` is a variable-level type dependency and cannot be reused. Create a function-level call graph and SCC collection to support measure sharing for mutual recursion                             |
| Obligation generation               | Add: the two well-foundedness / strict-decrease obligations, path-guard injection, and lexicographic expansion                                                                                                                                                     |
| Proof pipeline (RFC-009a / #292)    | Reuse the `ConstExpr → SMTLib` chain and operator mappings such as `Mod`; no backend changes                                                                                                                                                                       |
| `util/diagnostic/codes/e4xxx.rs`    | Register E4021/E4022 (via the RFC-013 registry; the build.rs gate takes effect)                                                                                                                                                                                    |
| locales ×6                          | Templates for the two new codes in six languages                                                                                                                                                                                                                   |
| Diagnostic layer                    | Move termination failures within scope out of E8001 and onto the proof-failure family                                                                                                                                                                              |

### Backward Compatibility

- Programs previously rejected due to termination checking but **without refinement annotations** do
  not enter verification mode under the new criterion and compile directly—a deliberate relaxation
  that only loosens and never tightens the rules.
- Programs previously rejected due to termination checking and with refinement annotations can pass
  after supplying a measure.
- Programs that specify an explicit measure but whose well-foundedness or decrease cannot be proved
  (for example, `gcd: (a: Int, b: Int) -> Terminates(b)` without lower-bound refinements on the
  parameters) now produce a compile error, with diagnostics suggesting lower-bound refinements. This
  is a deliberate tightening—“not rejecting residual obligations” would mean accepting an unproved
  termination assertion. The behavior change is recorded in the parent revision list and is subject
  to user adjudication before rollout.
- Structural-recursion positive examples and existing termination tests: expected output unchanged.

## Trade-offs

### Advantages

- **Zero new syntax**: The measure is written in the type position, reusing the refinement-predicate
  application mechanism; there is no syntax position such as `decreases`.
- **Aligned proof-domain behavior**: The termination domain gains a fallback channel consistent with
  the correctness domain, but at a different location—propositions that cannot be proved in the
  correctness domain write a proof function in the **body**, whereas measures that exploration
  cannot find in the termination domain are declared in the **type position**. The mechanism is the
  same in both cases (both are refinement-type applications).
- **Reuse of existing infrastructure**: Obligations consist of linear arithmetic plus path guards
  and use the pipeline already connected by #292; no new backend is needed.
- **Loops gain denotation**: The binding name is the anchor; loops and functions are fully
  isomorphic with respect to obligation generation, so no special case for loops is needed.

### Drawbacks and Risks

- **The amount of prerequisite infrastructure is no smaller than the “wiring”**: A function-level
  call graph and SCC collection must be created, and Z3 is not yet connected to the production
  pipeline. The SCC portion can be deferred (it is an optimization), but the call-graph work is
  coupled to the SCC work; if deferred, mutually recursive functions can only specify their measures
  separately—still passing, but with repeated verification.
- **Explicit measures add writing overhead on low-frequency paths**: The two-part setup (measure
  function + type-position declaration) is more verbose than an inline annotation. Accept this—the
  fallback is for low-frequency paths, and in exchange the measure is reusable and unit-testable.
  **Noise from the well-foundedness obligation**: Whenever the measure returns `Int`, `>= 0` must be
  proved. Mitigation: if the parameter refinement already supplies a lower bound, derive it
  automatically; when it cannot be proved, report an error and identify which lower bound is
  missing, after which adding the parameter refinement suffices. Do not provide a “do not reject
  residual obligations” escape hatch—that would mean accepting an unproved termination assertion
  (RFC-027 §6.8, §12.2).
- **Counterexample quality**: Sat counterexamples under nonlinear guards are unintuitive. This is a
  known limitation.
- **`Terminates` is the only predicate for which the compiler generates the body**: This departs
  from the purity of “all predicate bodies can be written by users.” The reason is that its
  assertions (measure decrease at every call site/back edge) are inherent to the computation
  structure, and user-written predicates cannot refer to the function body or loop body. The
  built-in surface is reduced to a single name, with no new mechanism.

## Alternatives

- **Inline annotation syntax for `with decreases (b)`**: An early proposal in this issue, now
  withdrawn. “Termination checking must not leave an opening for **annotation syntax**” was the
  final decision of RFC-027. Inline annotations would turn unsupported termination patterns into a
  syntax position rather than a type position, contrary to the worldview that “everything is a
  YaoXiang function and everything is verified by the type checker.”
- **Standalone proof function (a `gcd_proof` returning `Terminates(f, m)`, discovered by scanning
  return types)**: An early design. It has been discarded because it introduced four kinds of
  complexity: a “discovery mechanism,” a “naming convention,” “selecting the first among multiple
  candidates,” and “how names in a proof-function body are resolved.” All four disappear once the
  proof is written in the type position.
- **Allow only the measure to enter the type (`Terminates(m)`) and eliminate the binary form**: This
  is shorter, but it loses the expressive position for “explicitly specifying measure ownership”
  (when the measure is defined elsewhere or the same measure serves multiple computations, there is
  nowhere to put it). The two arities belong to the same predicate, and retaining them costs
  virtually nothing.
- **Do not provide a fallback and require users to rewrite into an analyzable iterative pattern**:
  This is the status quo. gcd / merge partitioning / mutual recursion cannot be rewritten without
  sacrificing readability—this is precisely the trigger condition for the reconsideration clause.

## Non-Goals

- Do not add syntax, keywords, or annotation positions.
- Do not pursue a generalized extension for automatic measure synthesis (the four strategies retain
  RFC-027’s established plan; out-of-scope cases use an explicit measure). General measure inference
  belongs to the undecidable side of “discovery”; only template boundaries can be specified, and
  completeness cannot be promised.
- Do not jointly solve borrowed propositions with RFC-009a (each is decided independently while
  sharing the backend).
- Do not perform totality checking at the dependent-type level.
- Do not require the measure to return a natural-number type (do not pursue Lean’s
  `WellFoundedRelation` type-class mechanism)—the measure’s return type is unrestricted, and
  well-foundedness is handled as an independent obligation by refinement inference or SMT.

## Phases and Acceptance

- [x] Obligation generation: well-foundedness / strict decrease, path-guard injection
- [x] Explicit-measure wiring: unary-form anchor resolution (return type position / binding
      position) + type-position measure extraction
- [x] SMT decision wiring (reuse the #292 pipeline; inject Z3 into the production pipeline—the
      previous injection point was never called)
- [ ] Function-level call graph + SCC collection (measure-sharing optimization). Unblocking
      condition: the need for “one measure to serve multiple computations” or for avoiding repeated
      verification of mutual recursion appears
- [ ] Lexicographic expansion (when the measure returns a tuple). Unblocking condition: a real use
      case for a tuple-returning measure appears
- [x] Register E4021/E4022 + six-language locales (three-way consistency: codes ↔ locales ↔ RFC-013
      code table)
- [x] Diagnostic-layer correction: move termination failures within scope out of E8001 and onto the
      proof-failure family. E4021 already exists; E4022 takes the user-facing path via
      `DisproofKind::MeasureNotDecreasing`; a test case pins it so it cannot be downgraded to an ICE
- [ ] E2E positive case: gcd (parameters with lower-bound refinements, both well-foundedness and
      decrease `Proved`), zero regressions for structural recursion The existing test case
      `explicit_termination_measure.yx` lacks lower-bound refinements and must be rewritten under
      the mandatory-obligation rule; subject to user adjudication before rollout
- [ ] E2E negative case: well-foundedness or decrease of an explicit measure cannot be proved →
      compile error with checking guidance
- [ ] Path obligations for loop measures: a decreasing assignment inside a conditional branch is
      counted only on paths that traverse it (RFC-027 “6.1 Design Principles”); an explicit measure
      on `while true` likewise generates both obligations
- [x] E2E negative case: measure does not hold → E4022 (with counterexample); no measure → E4021
- [x] E2E positive case (loop · type side): type checking for the binding form of
      `Terminates(n - i)` succeeds (D5 resolved)
- [ ] E2E pending implementation: `is_even`-`is_odd` mutual recursion (awaiting SCC)
- [ ] Binary form `Terminates(FnType, m)` (park). Unblocking condition: see §Anchor
- [x] Criterion regression: recursive functions and loops without refinement annotations are no
      longer rejected by termination checking; when refinement annotations are present, obligations
      are triggered as usual
- [x] Acceptance demo: write a declaration whose measure does not hold → compilation fails with a
      readable counterexample (`measure_not_decreasing_err.yx`); after correcting it, it passes
      (`measure_decreasing.yx`)

## Related Documents

- #318 (the issue that initiated this RFC), #251 (parent milestone P1)
- RFC-027 (parent: §7 refinement-type criterion, §6.1–6.5 four measure-exploration strategies, §6.9
  explicit measure, §Open Questions reconsideration clause)
- RFC-009a / #292 (shared SMT pipeline and path-condition collection—prerequisite infrastructure)
- RFC-013 (error-code registry and proof-failure semantic family)
