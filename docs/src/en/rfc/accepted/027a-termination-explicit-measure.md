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

RFC-027 §7 defines the termination-checking criterion as **refinement types** (a refinement means
entering verification mode), while §6.9 gives the language-level form of an explicit measure (the
built-in predicate `Terminates`, a core primitive alongside `Int` and `Never`). Both are
language-design issues belonging to the host RFC, which has been finalized.

This sub-RFC takes on the implementation mechanisms: how obligations are generated from
computational structures, how the adjudication pipeline is orchestrated, how diagnostics report an
error and provide guidance when proof fails, how mutually recursive measures share a measure (SCC
optimization), and how error codes are registered. It **does not repeat the language semantics**; it
only defines the mechanisms.

## Motivation

### Why a sub-RFC is needed

The criterion (refinement types in verification mode) and the form (`Terminates` written in the type
position) have already been settled in RFC-027 at language-level granularity. The remaining issues
are too fine-grained and would bloat the host RFC if included there:

- Where obligations come from (recursive call sites, loop back edges, path guards)
- How tuple-valued measures are compared (lexicographic expansion)
- Whether well-foundedness and strict decrease are two independent obligations or one combined
  obligation
- How automatic exploration and explicit measures coexist in the same pipeline
- How mutual recursion can avoid repeatedly writing and verifying the same measure
- How to report an error with **guidance** when proof fails

### Trigger

The direction was triggered by #318: non-structural recursion (gcd-like cases without direct
decrease, mutual recursion, merge partitioning) exceeds the template sequence for measure
exploration (all four RFC-027 §6.2–6.5 strategies take either a “variable of a bounded type” or a
“target type + swapping operation” as input), and cannot be rewritten into an analyzable iterative
pattern without sacrificing readability. The reconsideration clause in RFC-027’s “Open Questions”
section is therefore activated.

## Proposal

### Relationship to automatic exploration

Explicit measures and automatic exploration **share the same proof pipeline** and verify the same
set of obligations: the producer (including SMT) supplies candidate certificates, `Kernel::check`
adjudicates them, and `unsat` does not directly become `Proved` (RFC-027 §8); falsification produces
an error with a counterexample, while failure to prove produces an error with guidance. `L0` skips
termination proofs; `L1` verifies only an explicit `Terminates(m)` and does not run automatic
exploration; `L2` runs automatic exploration for a `while` loop whose measure variables carry
refinement annotations and also verifies explicit measures.

This means that both paths share every downstream mechanism—obligation generation, adjudication,
lexicographic expansion, and diagnostic formatting all have exactly one implementation.

### Obligation generation

For a function `f` and a measure `m`, generate two **independent** obligations, expanded at each
recursive call site (including cross-function calls within an SCC):

1. **Well-foundedness**: `m(args) >= 0`—the measure takes values in the natural numbers. When the
   measure returns a non-natural-number type, use the lower bound of an appropriate well-founded
   order over that type. This is derived from parameter refinements; when it cannot be derived, it
   remains an unproved obligation and is reported according to the “Adjudication Pipeline” section,
   with no residual obligations that may be skipped. A loop’s well-foundedness obligation carries
   the loop condition as a guard: the measure is required to be nonnegative only while the loop
   continues to execute.
2. **Strict decrease**: At every call site, `m(callee_args) < m(caller_args)`, adjudicated under a
   **path guard**—the guard comes from the branch condition containing the call site and reuses
   RFC-009a path-condition collection.

The two obligations remain independent rather than being combined because their failure modes call
for different guidance: a well-foundedness failure means that the measure’s value domain is
incorrect (for example, `Int` may be negative), whereas a decrease failure means that the recursive
arguments are not moving in the measure’s decreasing direction. Diagnostics must distinguish these
cases to provide the correct guidance (see the “Diagnostics” section).

**Loops work in the same way**, with “call site” replaced by “back edge”: on every execution path
through the body, `m(next_iteration_state) < m(current_iteration_state)`, with guards derived from
the loop condition and branches in the body.

**Lexicographic expansion**: When `m` returns a tuple `(m₁, …, mₖ)`, the obligation expands under
lexicographic comparison into a disjunction chain—`(m₁' < m₁) ∨ (m₁' == m₁ ∧ m₂' < m₂) ∨ …`.
Expansion is performed on the **obligation-generation side**; the SMT side retains linear fragments
and does not rely on native solver support for lexicographic ordering.

**The measure itself must be evaluable at compile time**: `m` must be a function provable through
constant folding or structural recursion—recursively delegating the termination problem to another
unproven function is prohibited (preventing infinite regress). Pathological measures are caught by
the existing E4012 (constant recursion too deep) and structural checks.

### Adjudication pipeline

```
1. L0 → 跳过终止证明，不生成终止义务
2. L1 → 仅对类型位给出的显式测度（Terminates）生成义务并判定，不运行自动探索
3. L2 → 对度量变量带精化标注的 while 运行四策略模板序列（RFC-027 §6.2–6.5）；显式测度同样生成义务
4. 候选测度 → 生成义务 → producer 交候选证书、Kernel::check 判定 → Proved
5. L2 探索失败且未给出显式测度 → E4021（终止无法证明，附建议的检查方向）
6. 义务被判伪（反例经内核确认）→ E4022（测度不成立，附反例）；义务证不出（含求解器不可得时的未判定）→ 编译错误，附检查方向（见「诊断」）
```

These entry points follow the verification layering in RFC-027 §7. Ordinary types with neither
refinement annotations nor an explicit `Terminates(m)` do not generate termination obligations.

### Anchor: unary and binary forms

RFC-027 §6.9 defines two arities; this RFC explains the respective placement of each:

| Form                    | Anchor                    | Placement                                                                                                                                                  |
| ----------------------- | ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Terminates(m)`         | Containing binding’s name | Default form at the definition site—self-recursive functions, loops                                                                                        |
| `Terminates(FnType, m)` | Explicit function type    | When the measure must be explicitly assigned to a particular function type (the measure is defined elsewhere, or one measure serves multiple computations) |

These are not two different constructs, but two arities of the same predicate: a termination
obligation always attaches to “the computation designated by the type position in which the
refinement occurs.” Mutual recursion **does not require** the binary form—each of the two functions
may use the unary form, with the sharing relationship identified by SCC (see the next section).

### SCC: measure-sharing optimization

For a mutually recursive group of functions (a strongly connected component in the call graph) that
shares the same measure, the cross-function edge obligation is
`m_callee(callee_args) < m_caller(caller_args)`; when the members share a measure, this degenerates
into a decrease of that same measure.

**This is an optimization, not a correctness prerequisite**: when they do not share a measure, each
function can write its own measure and close its own verification loop. The value of SCC is
recognizing that “this group uses the same measure,” avoiding repeated authoring and verification.

A new **function-level call graph and SCC collection mechanism** is required—the existing
`TypeDepGraph` records type-annotation dependencies between variables (the VC trigger in RFC-027
§6.1), so it is a variable-level graph and cannot be reused.

### Examples

#### gcd: non-structural recursion

```yaoxiang
// Measure: an ordinary function; independently testable and reusable
gcd_measure: (a: Int, b: Int) -> Int = { b }

gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}
```

Obligation generation:

1. **Well-foundedness**: `gcd_measure(a, b) >= 0`, i.e. `b >= 0`, follows directly from the
   parameter refinement `NonNegative(b)`. Without this refinement (`b: Int`), the obligation cannot
   be proved; it is reported according to the “Adjudication Pipeline” section, with guidance to add
   a lower-bound refinement.
2. **Strict decrease**: The sole recursive call site `gcd(b, a % b)` has the path guard `b != 0`,
   producing the obligation `gcd_measure(b, a % b) < gcd_measure(a, b)`; substituting the measure
   body expands this to `a % b < b`.
3. **Adjudication**: The producer proves that the negation `b > 0 ∧ a >= 0 ∧ a % b >= b` is
   unsatisfiable and supplies a certificate; `Kernel::check` replays it → `Proved` (`a % b` lies in
   `[0, b)` for nonnegative operands). The two actual arguments of the recursive call must also
   satisfy the callee’s parameter refinements (`b > 0`, `a % b >= 0`); these are ordinary call-site
   obligations (RFC-027 §3), adjudicated separately from the termination obligations.

#### Loops: giving an anonymous construct a denotation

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

The `Terminates(m)` refinement applies precisely to the value type of the loop body’s tail
expression, with the binding name `acc` providing the anchor—the loop can therefore **be referred to
by name**, eliminating the “anonymous construct has no denotation” corner case. This also explains
the unity of the two arities: a termination obligation always attaches to the computation designated
by the type position in which the refinement occurs, with no distinction between functions and
loops.

**Note the tail expression of the loop body**: The value of a `while` loop is the value of its body
block (spec §2.9). If the tail is written as the assignment statement `i = i + 1`, the block value
is `Void`, and `return acc` returning `Void` from `-> Int` is invalid. The example adds the tail
expression `i` after the assignment to provide that value—the example shows only the correct form.

All obligations carry the guard `i < n`: well-foundedness `n - i >= 0`—the guard implies `n - i > 0`
→ Proved; decrease `(n - i') < (n - i)`, and substituting `i' = i + 1` gives `1 > 0` → Proved.

#### Mutual recursion: sharing a measure through SCC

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

Each function carries the unary form `Terminates(nat)`, and its parameters carry lower-bound
refinements—without them, well-foundedness `nat(n) >= 0` cannot be proved. SCC collection identifies
that both functions share the same measure, and the cross-function edge obligation
`nat(n - 1) < nat(n)` holds under the guard `n != 0`, closing both verification loops in one pass.

Without SCC recognition, each function can still verify the same obligation independently and pass;
the verification is merely repeated. This confirms that SCC is an optimization.

### Diagnostics

**Both well-foundedness and strict decrease must be `Proved`; failure to prove is also an error, and
the diagnostic distinguishes the failure kinds through the accompanying guidance.** This is
consistent with the host RFC-027 §6.8 (decrease and well-foundedness each provide a certificate
verified by `Kernel::check`) and §12.2 (`Unproven` must not pass silently). The four failure modes
have the following guidance:

| Failure                           | Result | Suggested guidance                                                                                                                                                                      |
| --------------------------------- | ------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Well-foundedness cannot be proved | E4021  | Whether the measure has a lower bound over its possible values (for example, whether an `Int` measure requires `>= 0`); add a lower-bound refinement to the parameters or loop variable |
| Strict decrease is falsified      | E4022  | Whether the recursive arguments actually move in the measure’s decreasing direction; include a counterexample                                                                           |
| Strict decrease cannot be proved  | E4021  | The same as above, without a counterexample; whether the path guard is strong enough                                                                                                    |
| No measure and exploration failed | E4021  | Suggest assigning the computation a name and providing a measure in the type position (RFC-027 §6.9)                                                                                    |

Counterexamples are rendered according to the RFC-013 diagnostic-message specification. Under
nonlinear path guards, a Sat counterexample may be unintuitive—this is recorded as a known
limitation and will evolve with RFC-013.

### Error codes

These align with the E4xxx proof-failure family (E4018 refinement predicate violation, E4020 proof
function required):

| Proposed code | Name                         | Trigger                                                                                                                                                                                     |
| ------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E4021         | Termination cannot be proved | Exploration failed and the type position contains no explicit measure, or the well-foundedness or strict decrease of an explicit measure cannot be proved; the diagnostic includes guidance |
| E4022         | Measure does not hold        | A measure obligation was falsified (with a kernel-confirmed counterexample)                                                                                                                 |

The final code number is subject to the state of the RFC-013 registry at implementation time
(validity of the code range is enforced by the build.rs gate).

After an explicit measure has been provided, any obligation that cannot be proved is diagnosed with
E4021, “Termination cannot be proved”; the diagnostic includes guidance based on the four failure
modes in the “Diagnostics” section.

### Existing defects in the diagnostic layer

In the current implementation, in-scope termination failures are reported as **E8001 “Internal
compiler error”** (`Unproven` is formatted as an ICE)—termination checking is not an ICE, and
occupying this code is both misleading to users and liable to conceal actual faults. This RFC
corrects that as well: in-scope termination failures go through E4021/E4022, and the ICE code is
returned to genuine internal errors.

### Compiler changes

| Component                           | Change                                                                                                                                                                                                                                        |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `typecheck/layers/termination.rs`   | Unify the interface (the exploration and explicit-measure paths share obligation generation and adjudication); integrate Z3 (production injects `default_solver()` in `checker.rs`, while wasm does not; unit tests may inject a stub solver) |
| Function call graph + SCC (**new**) | There is no repository-wide cross-function call graph—`TypeDepGraph` is a variable-level type-dependency graph and cannot be reused. Add a function-level call graph and SCC collection to support measure sharing in mutual recursion        |
| Obligation generation               | Add the two obligations—well-foundedness and strict decrease—plus path-guard injection and lexicographic expansion                                                                                                                            |
| Proof pipeline (RFC-009a / #292)    | Reuse the `ConstExpr → SMTLib` path and operator mappings such as `Mod`; no backend changes                                                                                                                                                   |
| `util/diagnostic/codes/e4xxx.rs`    | Register E4021/E4022 (through the RFC-013 registry, with the build.rs gate in effect)                                                                                                                                                         |
| locales ×6                          | Provide six-language templates for the two new codes                                                                                                                                                                                          |
| Diagnostic layer                    | Migrate in-scope termination failures away from E8001 and onto the proof-failure family                                                                                                                                                       |

### Backward compatibility

- Programs **without refinement annotations** do not enter verification mode and compile
  successfully.
- Programs with refinement annotations can compile after a measure is supplied.
- A program that specifies an explicit measure but whose well-foundedness or decrease cannot be
  proved (for example, `gcd: (a: Int, b: Int) -> Terminates(b)`) fails to compile, and the
  diagnostic asks for a lower-bound refinement (R-26).
- Positive structural-recursion cases and existing termination tests: expected output remains
  unchanged.

## Trade-offs

### Advantages

- **Zero new syntax**: The measure is written in the type position and reuses the
  refinement-predicate application mechanism; there is no `decreases`-style syntax position.
- **Aligned proof-domain behavior**: The termination domain gains a fallback channel consistent with
  the correctness domain, although their placements differ—a proposition that cannot be proved in
  the correctness domain is handled by writing a proof function in the **body**, whereas a measure
  that cannot be found by exploration in the termination domain is declared in the **type
  position**. Both use the same mechanism (both are refinement-type applications).
- **Reused infrastructure**: The obligations consist of linear arithmetic plus path guards and use
  the pipeline already connected by #292, with no new backend.
- **Loops gain a denotation**: The binding name provides the anchor, making loops and functions
  completely isomorphic in obligation generation and eliminating the need for a special case for
  loops.

### Disadvantages and risks

- **The amount of foundational infrastructure is no smaller than for “wiring”**: A function-level
  call graph and SCC collection must be built, and Z3 is not yet connected to the production
  pipeline. The SCC portion may be deferred because it is an optimization; the call graph is
  developed together with SCC. Deferring them means mutually recursive functions can only each write
  their own measure—programs will still pass, but verification will be repeated.
- **The authoring burden of an explicit measure on infrequent paths**: The pair (measure function +
  type-position declaration) is more verbose than an inline annotation. This is acceptable—the
  fallback is for infrequent paths, and it makes the measure reusable and independently testable.
  **Noise from the well-foundedness obligation**: Whenever a measure returns `Int`, `>= 0` must be
  proved each time. Mitigation: a lower bound is derived automatically when the parameter
  refinements already provide one; if proof fails, the error identifies the missing lower bound,
  which can be supplied by refining the parameter. There is deliberately no provision for “residual
  obligations are not rejected”; that would amount to accepting an unproved termination assertion
  (RFC-027 §6.8, §12.2).
- **Counterexample quality**: Sat counterexamples under nonlinear guards may be unintuitive. This is
  a known limitation.
- **`Terminates` is the only predicate for which the compiler writes the body**: This deviates from
  the purity of “all predicate bodies are writable by users.” The reason is that its assertion
  (measure decrease at each call site/back edge) is embedded in the computational structure, and
  user-written predicates cannot refer to a function body or loop body. The built-in surface
  converges on a single name, with no mechanism added.

## Alternatives

- **`with decreases (b)` inline annotation syntax**: An early proposal from this issue, now
  withdrawn. The decision in RFC-027 is that termination checking provides **no annotation-syntax
  entry point**; an inline annotation would turn unsupported termination patterns into syntax
  positions rather than type positions, contrary to the worldview that “everything is a YaoXiang
  function and everything is verified by the type checker.”
- **Standalone proof function (`gcd_proof` returns `Terminates(f, m)`, discovered by scanning return
  types)**: An early design, now discarded. It introduces four classes of complexity—discovery
  mechanism, naming convention, selecting the first of multiple candidates, and resolving names
  inside a proof function’s body—all because the proof is placed outside the computation. Once it is
  written in the type position, all four classes of complexity disappear.
- **Place only the measure in the type (`Terminates(m)`), removing the binary form**: This is
  shorter but loses the expressive position for explicitly identifying measure ownership (when the
  measure is defined elsewhere or one measure serves multiple computations). The two arities are two
  arities of the same predicate, and retaining them costs almost nothing.
- **Provide no fallback and require users to rewrite programs into analyzable iterative patterns**:
  This is the current behavior. gcd / merge partitioning / mutual recursion cannot be rewritten
  without sacrificing readability—this is precisely the condition that triggers the reconsideration
  clause.

## Non-goals

- No new syntax, keywords, or annotation positions.
- No general extension for automatic measure synthesis (the four strategies retain RFC-027’s
  established plan; cases beyond its scope use explicit measures). General measure inference belongs
  to the undecidable side of “discovery”; only template boundaries can be stipulated, and
  completeness cannot be promised.
- No joint solving with propositions borrowed from RFC-009a (each is adjudicated independently while
  sharing a backend).
- No totality checking at the dependent-type level.
- No requirement that a measure return a natural-number type (and no pursuit of Lean’s
  `WellFoundedRelation` type-class mechanism)—the measure’s return type is unrestricted, and
  well-foundedness is left as an independent obligation for refinement inference or SMT.

## Phases and acceptance

- [x] Obligation generation: well-foundedness / strict decrease, path-guard injection
- [x] Explicit-measure wiring: unary-form anchor resolution (return-type position / binding
      position) + type-position measure extraction
- [x] SMT adjudication wiring (reuse the #292 pipeline; inject Z3 into the production pipeline)
- [ ] Function-level call graph + SCC collection (measure-sharing optimization). Release condition:
      a need arises to “have one measure serve multiple computations” or to avoid repeated
      verification in mutual recursion
- [ ] Lexicographic expansion (when a measure returns a tuple). Release condition: a real use case
      appears for a tuple-valued measure
- [x] E4021/E4022 registration + six-language locales (three-way consistency: codes ↔ locales ↔
      RFC-013 code table)
- [x] Diagnostic-layer correction: in-scope termination failures have been migrated away from E8001
      and onto the proof-failure family. E4021 already exists; E4022 reaches the user-facing domain
      through `DisproofKind::MeasureNotDecreasing`, with a test case pinning the requirement that it
      must not be downgraded to an ICE
- [ ] E2E positive case: gcd (parameters carry lower-bound refinements, with both well-foundedness
      and decrease `Proved`), and no regressions in structural recursion The existing test case
      `explicit_termination_measure.yx` lacks lower-bound refinements and must be rewritten under
      the hard-obligation rule (already ruled)
- [ ] E2E negative case: the well-foundedness or decrease of an explicit measure cannot be proved →
      compilation error with guidance
- [ ] Path obligations for loop measures: a decreasing assignment inside a conditional branch is
      counted only on paths that pass through it (RFC-027 “6.1 Design Principles”); an explicit
      measure on `while true` likewise generates both obligations
- [x] E2E negative case: measure does not hold → E4022 (with a counterexample); no measure → E4021
- [x] E2E positive case (loop, type-side): the type adjudication for the binding form
      `Terminates(n - i)` succeeds (D5 resolved)
- [ ] E2E implementation pending: `is_even`–`is_odd` mutual recursion (awaiting SCC)
- [ ] Binary form `Terminates(FnType, m)` (parked). See the “Anchor” section for the release
      condition
- [x] Criterion regression: recursion and loops without refinement annotations are no longer
      rejected by termination checking; obligations still trigger when refinement annotations are
      present
- [x] Acceptance demo: write a declaration with an invalid measure → compilation fails and the
      counterexample is readable (`measure_not_decreasing_err.yx`); correct it and it passes
      (`measure_decreasing.yx`)

## References

- #318 (the issue that originated this RFC), #251 (parent milestone P1)
- RFC-027 (host RFC: §7 refinement-type criterion, §6.1–6.5 four measure-exploration strategies,
  §6.9 explicit measures, §Open Questions reconsideration clause)
- RFC-009a / #292 (shared SMT pipeline and path-condition collection—foundational prerequisite)
- RFC-013 (error-code registry and proof-failure semantic family)
