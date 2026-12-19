---
title: 'RFC-027a: Explicit Measure for Termination Checking'
status: 'Under review'
author: 'Chen Xu'
created: '2026-09-14'
updated: '2026-12-12'
issue: '#318'
impl_status: 'partial'
---

# RFC-027a: Explicit Measure for Termination Checking

## Summary

RFC-027 §7 defines the termination-checking criterion as **refinement types** (a refinement means
entering verification mode), and §6.9 gives the language form of explicit measures (the built-in
predicate `Terminates`, a core primitive alongside `Int` and `Never`). Both are language-design
issues and belong to the parent RFC, which has been finalized.

This sub-RFC takes on the implementation mechanisms: how obligations are generated from
computational structures, how the decision pipeline is orchestrated, how diagnostics report errors
with a direction for inspection when a proof cannot be established, how mutually recursive measures
are shared (SCC optimization), and how error codes are registered. It **does not repeat the language
semantics**; it specifies only the mechanisms.

## Motivation

### Why a Sub-RFC Is Needed

The criterion (refinement types in verification mode) and the form (`Terminates` written in the type
position) were settled in RFC-027 at the language level. The remaining questions are too
fine-grained and would make the parent RFC unwieldy:

- Where obligations come from (recursive call sites, loop back edges, path guards)
- How a measure that returns a tuple is compared (lexicographic expansion)
- Whether well-foundedness and strict decrease are two independent obligations or one combined
  obligation
- How automatic exploration and explicit measures coexist in the same pipeline
- How mutual recursion avoids writing and verifying the same measure repeatedly
- How to report an error with a **direction for inspection** when a proof cannot be established

### Trigger

This is triggered by #318: non-structural recursion (gcd-like cases without direct decreases, mutual
recursion, merge partitioning) exceeds the template sequence used for measure exploration (all four
strategies in RFC-027 §6.2–6.5 take either a “variable of a bounded type” or a “target type +
swapping operation” as input), and cannot be rewritten into an analyzable iterative pattern without
compromising readability. The reconsideration clause in RFC-027’s “Open Questions” section is
therefore activated.

## Proposal

### Relationship to Automatic Exploration

Explicit measures and automatic exploration **share the same proof pipeline** and verify the same
set of obligations: the producer (including SMT) submits a candidate certificate, `Kernel::check`
decides it, and `unsat` does not lead directly to `Proved` (RFC-027 §8). A falsified obligation
produces an error with a counterexample, while an unprovable obligation produces an error with a
direction for inspection. `L0` skips the termination proof; `L1` verifies only the explicit
`Terminates(m)` and does not run automatic exploration; `L2` runs automatic exploration for a
`while` loop whose measure variable has a refinement annotation and likewise verifies the explicit
measure.

This means that both paths share all downstream mechanisms—obligation generation, decision,
lexicographic expansion, and diagnostic formatting each have only one implementation.

### Obligation Generation

For a function `f` and a measure `m`, generate two **independent** obligations, expanded at each
recursive call site (including cross-function calls within an SCC):

1. **Well-foundedness**: `m(args) >= 0`—the measure ranges over the natural numbers; when the
   measure returns a non-natural-number type, use the lower bound of a suitable well-founded order
   on that type. Derive it from argument refinements; if it cannot be derived, it remains an
   unproved obligation and is reported according to the “Decision Pipeline” section; there are no
   skippable residual obligations. A loop’s well-foundedness obligation uses the loop condition as a
   guard: non-negativity of the measure is required only while the loop continues.
2. **Strict decrease**: at every call site, `m(callee_args) < m(caller_args)`, decided under a
   **path guard**—the guard comes from the branch condition containing the call site, reusing
   RFC-009a path-condition collection.

Keeping them separate rather than combining them is because their failure directions differ: a
well-foundedness failure means the measure’s value domain is wrong (for example, `Int` may be
negative), whereas a decrease failure means the recursive arguments did not move in that direction.
The diagnostics must distinguish the two in order to provide the correct direction for inspection
(see “Diagnostics”).

**Loops work the same way**, with “call site” replaced by “back edge”: on every execution path
through the loop body, `m(next-iteration state) < m(current-iteration state)`, with guards coming
from the loop condition and branches within the body.

**Lexicographic expansion**: when `m` returns a tuple `(m₁, …, mₖ)`, the obligation expands into a
lexicographic disjunctive chain—`(m₁' < m₁) ∨ (m₁' == m₁ ∧ m₂' < m₂) ∨ …`. The expansion is
performed on the **obligation-generation side**; the SMT side remains a linear fragment and does not
depend on native lexicographic support from the solver.

**The measure itself must be evaluable at compile time**: `m` must be a function that can be proven
constant-foldable or structurally recursive—recursing the termination problem onto another unproven
function is forbidden (to prevent infinite regress). Pathological measures are caught by the
existing E4012 (constant recursion too deep) and structural checks.

### Decision Pipeline

```
1. L0 → 跳过终止证明，不生成终止义务
2. L1 → 仅对类型位给出的显式测度（Terminates）生成义务并判定，不运行自动探索
3. L2 → 对度量变量带精化标注的 while 运行四策略模板序列（RFC-027 §6.2–6.5）；显式测度同样生成义务
4. 候选测度 → 生成义务 → producer 交候选证书、Kernel::check 判定 → Proved
5. L2 探索失败且未给出显式测度 → E4021（终止无法证明，附建议的检查方向）
6. 义务被判伪（反例经内核确认）→ E4022（测度不成立，附反例）；义务证不出（含求解器不可得时的未判定）→ 编译错误，附检查方向（见「诊断」）
```

These entry points follow the verification layering in RFC-027 §7. Ordinary types with neither a
refinement nor an explicit `Terminates(m)` do not generate termination obligations.

### Anchor: Unary and Binary Forms

RFC-027 §6.9 defined two arities; this RFC specifies where each applies:

| Form                    | Anchor                        | Placement                                                                                                                             |
| ----------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `Terminates(m)`         | Name of the enclosing binding | Default form at the definition site—self-recursive functions, loops                                                                   |
| `Terminates(FnType, m)` | Explicit function type        | When the measure’s owner must be specified explicitly (the measure is defined elsewhere, or one measure serves multiple computations) |

These are not two separate constructs, but two arities of the same predicate: a termination
obligation always applies to “the computation designated by the type position in which the
refinement occurs.” Mutual recursion **does not require** the binary form—each of the two functions
can use the unary form, and the shared relationship is identified by the SCC (see below).

### SCC: Measure-Sharing Optimization

For a group of mutually recursive functions (a strongly connected component in the call graph) that
share one measure, the obligation on a cross-function edge is
`m_callee(callee_args) < m_caller(caller_args)`; when the members share a measure, this reduces to a
decrease under that same measure.

**This is an optimization, not a prerequisite for correctness**: without sharing, each function can
provide its own measure and close its own proof obligation. The SCC’s value lies in recognizing that
“this group uses the same measure,” avoiding repeated authoring and verification.

A new **function-level call graph and SCC collector** is required—the existing `TypeDepGraph`
records dependencies between type annotations on variables (the VC triggers in RFC-027 §6.1); it is
a variable-level graph and cannot be reused.

### Examples

#### gcd: Non-structural Recursion

```yaoxiang
// Measure: a regular function; unit-testable and reusable
gcd_measure: (a: Int, b: Int) -> Int = { b }

gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}
```

Obligation generation:

1. **Well-foundedness**: `gcd_measure(a, b) >= 0`, i.e. `b >= 0`, follows directly from the
   formal-parameter refinement `NonNegative(b)`. Without this refinement (`b: Int`), the obligation
   cannot be proved; it is reported according to the “Decision Pipeline” section, with a suggestion
   to add a lower-bound refinement.
2. **Strict decrease**: at the sole recursive call site `gcd(b, a % b)`, with path guard `b != 0`,
   the obligation is `gcd_measure(b, a % b) < gcd_measure(a, b)`; substituting the measure body
   expands it to `a % b < b`.
3. **Decision**: the producer proves that the negation `b > 0 ∧ a >= 0 ∧ a % b >= b` is
   unsatisfiable and submits a certificate; `Kernel::check` replays it → `Proved` (`a % b` lies in
   `[0, b)` for nonnegative operands). The two actual arguments of the recursive call must also
   satisfy the callee’s parameter refinements (`b > 0`, `a % b >= 0`); these are ordinary call-site
   obligations (RFC-027 §3), decided separately from termination obligations.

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

The `Terminates(m)` refinement applies to the value type of the loop body’s tail expression, and the
anchor is supplied by the binding name `acc`—the loop can therefore **be referred to**, eliminating
the “anonymous construct has no referent” corner case. This also explains the unification of the two
arities: an obligation always applies to the computation designated by the type position in which
the refinement occurs; there is no distinction between functions and loops.

**Pay attention to the loop body’s tail**: the value of a `while` loop is the value of its body
block (spec §2.9). If the tail is written as the assignment statement `i = i + 1`, the block value
is `Void`, and `return acc` from a `-> Int` function would be invalid because it returns `Void`. The
example above adds the tail expression `i` after the assignment to provide the value—this example
shows only the correct form.

All obligations carry the guard `i < n`: well-foundedness `n - i >= 0`—the guard yields `n - i > 0`
→ Proved; decrease `(n - i') < (n - i)`, and substituting `i' = i + 1` yields `1 > 0` → Proved.

#### Mutual Recursion: Shared Measure via SCC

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

Both functions carry the unary form `Terminates(nat)`, and their parameters carry lower-bound
refinements—without them, well-foundedness `nat(n) >= 0` cannot be proved. After SCC collection
recognizes that they share the same measure, the cross-function-edge obligation
`nat(n - 1) < nat(n)` holds under the guard `n != 0`, and the two functions close the proof loop in
a single verification.

Without SCC recognition, verifying the same obligation separately for each function would still
pass—it merely duplicates the work. This confirms that SCC is an optimization.

### Diagnostics

**Both well-foundedness and strict decrease must be `Proved`; failure to prove them is also an
error, and the diagnostic uses the attached direction to distinguish the kind of failure.** This is
consistent with the parent RFC-027 §6.8 (decrease and well-foundedness each submit a certificate
checked by `Kernel::check`) and §12.2 (`Unproven` must not be silently allowed through). Each of the
four failure classes has the following advice:

| Failure                           | Result | Suggested direction                                                                                                                                                                |
| --------------------------------- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Well-foundedness unproven         | E4021  | Does the measure establish a lower bound over its possible values (for example, does an `Int` measure need `>= 0`)? Add a lower-bound refinement to the parameter or loop variable |
| Strict decrease falsified         | E4022  | Do the recursive arguments actually move in the direction in which the measure decreases? Include a counterexample                                                                 |
| Strict decrease unproven          | E4021  | As above, without a counterexample; is the path guard strong enough?                                                                                                               |
| No measure and exploration failed | E4021  | Suggest binding a name to the computation and providing a measure in the type position (RFC-027 §6.9)                                                                              |

Counterexamples are presented according to the RFC-013 diagnostic-message specification. With
nonlinear path guards, a Sat counterexample may be unintuitive—a known limitation to be addressed
iteratively under RFC-013.

### Error Codes

These align with the E4xxx proof-failure family (E4018 refinement-predicate violation, E4020 proof
function required):

| Proposed code | Name                         | Trigger                                                                                                                                                                                                       |
| ------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E4021         | Termination cannot be proved | Exploration failed and there is no explicit measure in the type position, or well-foundedness or strict decrease of the explicit measure cannot be proved; the diagnostic includes a direction for inspection |
| E4022         | Measure does not hold        | The measure obligation was falsified (with a kernel-confirmed counterexample)                                                                                                                                 |

The final numbering shall follow the actual state of the RFC-013 registry at implementation time
(range validity is enforced by the build.rs gate).

When an explicit measure is provided but its obligations cannot be proved, the diagnostic code is
E4021 “Termination cannot be proved”; the diagnostic includes a direction for inspection, selected
from the four failure classes in “Diagnostics.”

### Existing Defects in the Diagnostic Layer

In the current implementation, in-scope termination failures are reported as **E8001 “internal
compiler error”** (`Unproven` is formatted as an ICE). Termination checking is not an ICE; occupying
this code both misleads users and masks genuine failures. This RFC corrects this as well: in-scope
termination failures now use E4021/E4022, and the ICE code is returned to actual internal errors.

### Compiler Changes

| Component                           | Change                                                                                                                                                                                                                                                  |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `typecheck/layers/termination.rs`   | Unify the interface (the exploration path and explicit-measure path share obligation generation and decision); integrate Z3 (production injects `default_solver()` in `checker.rs`; it is not injected under wasm; unit tests may inject a stub solver) |
| Function call graph + SCC (**new**) | There is no cross-function call graph in the repository—`TypeDepGraph` captures variable-level type dependencies and cannot be reused. Add a function-level call graph and SCC collector to support measure sharing for mutual recursion                |
| Obligation generation               | Add: well-foundedness / strict decrease obligations, path-guard injection, lexicographic expansion                                                                                                                                                      |
| Proof pipeline (RFC-009a / #292)    | Reuse the `ConstExpr → SMTLib` pipeline and operator mappings such as `Mod`; no backend changes                                                                                                                                                         |
| `util/diagnostic/codes/e4xxx.rs`    | Register E4021/E4022 (through the RFC-013 registry; enforced by the build.rs gate)                                                                                                                                                                      |
| locales ×6                          | Templates for the two new codes in all six languages                                                                                                                                                                                                    |
| Diagnostic layer                    | Move in-scope termination failures out of E8001 and onto the proof-failure family                                                                                                                                                                       |

### Backward Compatibility

- Programs previously rejected by termination checking but with **no refinement annotation**: under
  the new criterion they do not enter verification mode and compile successfully—an intentional
  relaxation that only loosens the rules.
- Programs with a refinement annotation: they can pass after supplying a measure.
- Programs with an explicit measure but whose well-foundedness or decrease cannot be proved (for
  example, `gcd: (a: Int, b: Int) -> Terminates(b)` without lower-bound refinements on the
  parameters): these now produce a compile error whose diagnostic suggests adding a lower-bound
  refinement. This is an intentional tightening—“not rejecting residual obligations” would mean
  accepting an unproved termination assertion. The behavior change is recorded in the parent RFC’s
  revision list (R-26).
- Positive structural-recursion cases and existing termination tests: expected output is unchanged.

## Trade-offs

### Advantages

- **No new syntax**: the measure is written in the type position and reuses the refinement-predicate
  application mechanism; there is no `decreases`-style syntax slot.
- **Aligned behavior in proof domains**: the termination domain gains the same fallback channel as
  the correctness domain, but at a different location—when a proposition in the correctness domain
  cannot be proved, the proof function is written in the **body**; when automatic exploration cannot
  find a measure in the termination domain, the measure is declared in the **type position**. Both
  use the same mechanism (a refinement-type application).
- **Reuse of infrastructure**: obligations are linear arithmetic plus path guards and use the
  pipeline connected by #292, with no new backend.
- **Loops gain a denotation**: the binding name itself serves as the anchor, and loops and functions
  are fully isomorphic in obligation generation, so no special case for loops is needed.

### Drawbacks and Risks

- **The amount of prerequisite infrastructure is no smaller than “wiring”**: a function-level call
  graph and SCC collector must be created, and Z3 is not yet integrated into the production
  pipeline. The SCC portion can be deferred (it is an optimization); the call-graph portion comes
  from the same source, and if it is deferred, mutually recursive functions must each provide their
  own measure—this still passes, but verification is duplicated.
- **Explicit measures impose authoring overhead on a low-frequency path**: the two-part combination
  (measure function + declaration in the type position) is more verbose than an inline annotation.
  Accept this—the fallback is for low-frequency paths, and it buys reusable, unit-testable measures.
  **Noise from well-foundedness obligations**: whenever a measure returns `Int`, `>= 0` must be
  proved. Mitigation: if a parameter refinement already provides a lower bound, it is derived
  automatically; if proof fails, the error identifies which lower bound is missing, and adding the
  parameter refinement is enough. There is no “do not reject residual obligations” escape hatch—that
  would mean accepting an unproved termination assertion (RFC-027 §6.8, §12.2).
- **Counterexample quality**: Sat counterexamples under nonlinear guards are unintuitive. This is a
  known limitation.
- **`Terminates` is the only predicate for which the compiler writes the body**: this departs from
  the purity of “all predicate bodies can be written by users.” The reason is that its assertion
  (measure decrease at each call site/back edge) is embedded in the computational structure, and a
  user-written predicate cannot refer to the function body or loop body. The built-in surface
  converges on a single name, with no new mechanism.

## Alternatives

- **Inline annotation syntax (`with decreases (b)`)**: an early proposal in this issue, now
  withdrawn. “No annotation-syntax opening for termination checking” is a finalized decision of
  RFC-027; inline annotation would turn an unsupported termination mode into a syntax position
  rather than a type position, contrary to the worldview that “everything is a YaoXiang function and
  everything is checked by the type checker.”
- **Standalone proof function (a `gcd_proof` returning `Terminates(f, m)`, discovered by scanning
  return types)**: an early design, now discarded. It introduced four kinds of complexity—“discovery
  mechanism,” “naming convention,” “take the first of multiple candidates,” and “how names in the
  proof-function body are resolved”—all because the proof was placed outside the computation. Moving
  it to the type position eliminates all four.
- **Allow only the measure in the type (`Terminates(m)`) and remove the binary form**: shorter, but
  loses the place to express explicit measure ownership (when the measure is defined elsewhere or
  one measure serves multiple computations). The two arities are two arities of the same predicate,
  and retaining them costs virtually nothing.
- **No fallback; require users to rewrite into an analyzable iterative pattern**: the status quo.
  gcd / merge partitioning / mutual recursion cannot be rewritten without compromising
  readability—this is precisely what activates the reconsideration clause.

## Non-goals

- No new syntax, keywords, or annotation positions.
- No generalization of automatic measure synthesis (the four strategies retain RFC-027’s established
  plan; anything beyond that scope uses an explicit measure). General measure inference belongs to
  the undecidable “discovery” side; only template boundaries can be agreed upon, and completeness
  cannot be promised.
- No joint solving with borrowed propositions under RFC-009a (each is decided independently, with a
  shared backend).
- No totality checking at the dependent-type level.
- Do not require the measure to return a natural-number type (do not pursue Lean’s
  `WellFoundedRelation` type-class mechanism)—the measure’s return type is unrestricted, and
  well-foundedness remains an independent obligation handled by refinement inference or SMT.

## Phases and Acceptance

- [x] Obligation generation: well-foundedness / strict decrease, path-guard injection
- [x] Explicit-measure wiring: unary-form anchor resolution (return type position / binding
      position) + type-position measure extraction
- [x] SMT decision wiring (reuse the #292 pipeline; inject Z3 into the production pipeline—the
      previous injection point was never called)
- [ ] Function-level call graph + SCC collection (measure-sharing optimization). Exit criterion: a
      need arises for “one measure serving multiple computations” or mutual recursion without
      duplicate verification
- [ ] Lexicographic expansion (when a measure returns a tuple). Exit criterion: a real use case with
      a tuple-returning measure appears
- [x] E4021/E4022 registration + six-language locales (three-way consistency: codes ↔ locales ↔
      RFC-013 code table)
- [x] Diagnostic-layer correction: move in-scope termination failures out of E8001 and onto the
      proof-failure family. E4021 already exists; E4022 goes through the user domain via
      `DisproofKind::MeasureNotDecreasing`, with a use case locking in that it must not be
      downgraded to an ICE
- [ ] E2E positive: gcd (formal parameters with lower-bound refinements; both well-foundedness and
      decrease `Proved`), structural recursion with no regression. The existing case
      `explicit_termination_measure.yx` has no lower-bound refinement and must be rewritten under
      the hard-obligation rule (already adjudicated)
- [ ] E2E negative: well-foundedness or decrease of an explicit measure cannot be proved → compile
      error with a direction for inspection
- [ ] Loop-measure path obligations: a decreasing assignment inside a conditional branch counts only
      on paths that pass through it (RFC-027 “6.1 Design Principles”); an explicit measure on
      `while true` likewise generates two obligations
- [x] E2E negative: measure does not hold → E4022 (with counterexample); no measure → E4021
- [x] E2E positive (loop, type side): type checking of the `Terminates(n - i)` binding form succeeds
      (D5 resolved)
- [ ] E2E pending: `is_even`–`is_odd` mutual recursion (awaiting SCC)
- [ ] Binary form `Terminates(FnType, m)` (on hold). Exit criterion: see “Anchor: Unary and Binary
      Forms”
- [x] Criterion regression: recursion and loops without refinement annotations are no longer
      rejected by termination checking; obligations still trigger when refinement annotations are
      present
- [x] Acceptance demo: write a declaration whose measure does not hold → compilation fails with a
      readable counterexample (`measure_not_decreasing_err.yx`); after correction, it passes
      (`measure_decreasing.yx`)

## Related Work

- #318 (the issue that initiated this RFC), #251 (parent milestone P1)
- RFC-027 (parent: §7 refinement-type criterion, §6.1–6.5 four measure-exploration strategies, §6.9
  explicit measure, “Open Questions” reconsideration clause)
- RFC-009a / #292 (shared SMT pipeline and path-condition collection—prerequisite infrastructure)
- RFC-013 (error-code registry and proof-failure semantic family)
