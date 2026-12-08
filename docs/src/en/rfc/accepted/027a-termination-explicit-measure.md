---
title: 'RFC-027a: Explicit Measure for Termination Checking'
status: 'Under review'
author: 'Chenxu'
created: '2026-09-14'
updated: '2026-10-02'
issue: '#318'
impl_status: 'partial'
---

# RFC-027a: Explicit Measure for Termination Checking

## Abstract

RFC-027 §7 defines **refinement types** as the criterion for termination checking (a refinement
enters verification mode), while §6.9 specifies the language form of an explicit measure (the
built-in predicate `Terminates`, a core primitive alongside `Int` and `Never`). Both are
language-design decisions belonging to the parent RFC and have been finalized.

This sub-RFC takes up the implementation mechanisms: how obligations are generated from
computational structures, how the decision pipeline is orchestrated, how diagnostics provide
direction when a conclusion cannot be derived, how mutually recursive measures are shared (the SCC
optimization), and how error codes are registered. **It does not repeat the language semantics**; it
defines only the mechanisms.

## Motivation

### Why a Sub-RFC Is Needed

The criterion (refinement types enter verification mode) and the form (`Terminates` written in the
type position) have already been settled in RFC-027 at language-level granularity. The remaining
issues are too fine-grained and would bloat the parent RFC if included there:

- Where obligations come from (recursive call sites, loop back edges, path guards)
- How comparisons work when a measure returns a tuple (lexicographic expansion)
- Whether well-foundedness and strict decrease are two independent obligations or should be combined
- How automatic exploration and explicit measures coexist in the same pipeline
- How mutual recursion avoids repeated authoring and validation of the same measure
- How to provide **direction** rather than outright rejection when proof fails

### Trigger

This was triggered by #318: nonstructural recursion (gcd-like cases without direct decrease, mutual
recursion, merge partitioning) falls outside the template sequence used for measure exploration (all
four strategies in RFC-027 §6.2–6.5 take either a “variable of a bounded type” or a “target type +
swap operation” as input), and it cannot be rewritten into an analyzable iterative pattern without
undermining readability. The re-discussion clause in RFC-027's “Open Questions” section is therefore
activated.

## Proposal

### Relationship to Automatic Exploration

An explicit measure is **not another pipeline**; it is input supplied after exploration fails. Once
a measure is provided, the same SMT solver still verifies the same set of obligations; if the
measure does not hold, an error with a counterexample is reported. Full automation remains the
priority: exploration always runs first, and user intervention occurs only after exploration fails.

This means that both paths share every downstream mechanism—obligation generation, SMT decisioning,
lexicographic expansion, and diagnostic formatting—with only one implementation of each.

### Obligation Generation

For a function `f` and a measure `m`, generate two **independent** obligations, expanded at each
recursive call site (including cross-function calls within an SCC):

1. **Well-foundedness**: `m(args) >= 0`—the measure ranges over natural numbers; when the measure
   returns a non-natural-number type, use the lower bound of a well-founded ordering on that type.
   The obligation is inferred from parameter refinements; if it cannot be inferred, it becomes a
   residual obligation.
2. **Strict decrease**: at every call site, `m(callee_args) < m(caller_args)`, evaluated under a
   **path guard**—the guard comes from the branch condition containing the call site and reuses
   RFC-009a path-condition collection.

Keeping these obligations independent rather than combining them is warranted because their failure
directions differ: a well-foundedness failure means that the measure's value domain is incorrect
(for example, `Int` may be negative), whereas a decrease failure means that the recursive arguments
did not move in that direction. Diagnostics must distinguish them to provide the correct checking
direction (see the “Diagnostics” section).

**The same applies to loops**, with “call site” replaced by “back edge”: on every execution path
through the loop body, `m(next-round state) < m(current-round state)`, with guards taken from the
loop condition and branches within the body.

**Lexicographic expansion**: when `m` returns a tuple `(m₁, …, mₖ)`, the obligations are expanded
lexicographically into a disjunctive chain—`(m₁' < m₁) ∨ (m₁' == m₁ ∧ m₂' < m₂) ∨ …`. Expansion is
performed on the **obligation-generation side**, while the SMT side retains linear fragments and
does not depend on native lexicographic support from the solver.

**The measure itself must be evaluable at compile time**: `m` must be constant-foldable or be a
function whose termination can be established through structural recursion—recursively deferring the
termination problem to another unproved function is forbidden (to prevent infinite regress).
Pathological measures are stopped by the existing E4012 (constant recursion too deep) and structural
checks.

### Decision Pipeline

```
1. 形参递减（结构递归，最强路径，先试）
2. 测度探索：四策略模板序列（RFC-027 §6.2–6.5），找到一个即停止
3. 探索成功 → 生成义务 → SMT 判定 → Proved
4. 探索失败 → 检查类型位是否给出显式测度（Terminates）
     有 → 取该测度生成义务 → SMT 判定
     无 → E4021（终止无法证明，附建议的检查方向）
5. 义务被 SMT 判伪 → E4022（测度不成立，附反例）
```

Levels 1–3 are the established path from RFC-027; this RFC adds Level 4 and two error codes. The
entire pipeline runs only when triggered by refinement types (RFC-027 §7)—ordinary types without
refinements generate no obligations.

### Anchor: Unary and Binary Forms

RFC-027 §6.9 defines two arities; this RFC explains where each applies:

| Form                    | Anchor                 | Placement                                                                                                                 |
| ----------------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `Terminates(m)`         | Name of the binding    | Default form at the definition site—self-recursive functions, loops                                                       |
| `Terminates(FnType, m)` | Explicit function type | When the measure's owner must be stated explicitly (measure defined elsewhere, one measure serving multiple computations) |

The two are not two constructs but two arities of the same predicate: a termination obligation
always attaches to “the computation denoted by the type position in which the refinement appears.”
Mutual recursion **does not require** the binary form—each of the two functions can use the unary
form, and the sharing relationship is identified by the SCC (see the next section).

### SCC: Measure-Sharing Optimization

If a group of mutually recursive functions (a strongly connected component in the call graph) shares
the same measure, the obligation for a cross-function edge is
`m_callee(callee_args) < m_caller(caller_args)`; when the members share a measure, this reduces to a
decrease under the same measure.

**This is an optimization, not a correctness prerequisite**: when measures are not shared, each
function can write its own measure and close its own proof loop. The value of the SCC is recognizing
that “this group uses the same measure,” thereby avoiding repeated authoring and validation.

A **function-level call graph and SCC collection** must be built—the existing `TypeDepGraph` records
type-annotation dependencies between variables (the VC trigger from RFC-027 §6.1), so it is a
variable-level graph and cannot be reused.

### Example

#### gcd: Nonstructural Recursion

```yaoxiang
// Measure: an ordinary function; it can be unit-tested and reused
gcd_measure: (a: Int, b: Int) -> Int = { b }

gcd: Terminates((a: Int, b: Int) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}
```

The generated obligations are:

1. **Well-foundedness**: `gcd_measure(a, b) >= 0`, that is, `b >= 0`—directly derived from the
   parameter refinement `NonNegative(b)`
2. **Strict decrease**: the sole recursive call site `gcd(b, a % b)`, with path guard `b != 0`,
   produces the obligation `gcd_measure(b, a % b) < gcd_measure(a, b)`; substituting the measure
   body expands this to `a % b < b`
3. **SMT**: verifies that the negation `b != 0 ∧ a % b >= b` is unsatisfiable → Proved

#### Loops: Anonymous Constructs Become Denotable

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

The `Terminates(m)` refinement applies to the value type of the loop body's tail expression, with
its anchor supplied by the binding name `acc`—the loop is therefore **denotable**, and the “an
anonymous construct has no denotation” corner case no longer exists. This also explains the unity of
the two arities: obligations always attach to the computation denoted by the type position in which
the refinement appears; there is no difference between functions and loops.

**Note the tail of the loop body**: the value of `while` is the value of the loop-body block (spec
§2.9). If the tail is written as the assignment statement `i = i + 1`, the block's value is `Void`,
and returning `Void` from `-> Int` via `return acc` is invalid. The example above adds a tail
expression `i` after the assignment to provide that value—this example shows only the correct form.

The obligation on the back edge is `(n - i') < (n - i)`, under the guard `i < n`. Substituting
`i' = i + 1` yields `1 > 0`, which always holds → Proved.

#### Mutual Recursion: SCC-Shared Measures

```yaoxiang
nat: (n: Int) -> Int = { n }

is_even: Terminates(nat) = {
    if n == 0 { return true }
    return is_odd(n - 1)
}
is_odd: Terminates(nat) = {
    if n == 0 { return false }
    return is_even(n - 1)
}
```

Both functions carry the unary form of `Terminates(nat)`. After SCC collection identifies that they
share the same measure, the cross-function-edge obligation `nat(n - 1) < nat(n)` always holds under
the guard `n != 0`, and both functions are verified and closed in a single pass.

Without SCC identification, each function can still verify the same obligation independently—it
merely duplicates the verification once. This confirms that the SCC is an optimization.

### Diagnostics

**When well-foundedness cannot be inferred, do not reject the program outright; suggest a direction
for investigation.** This must be distinguished from diagnostics for a failed decrease obligation:
the former points to the measure's value domain, whereas the latter points to the recursive
arguments. Each of the three failure classes has the following guidance:

| Failure                             | Suggested direction                                                                                                |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Well-foundedness cannot be inferred | Whether the measure satisfies a lower bound over its possible values (e.g., whether an `Int` measure needs `>= 0`) |
| Strict decrease is disproved        | Whether the recursive arguments really move in the measure's decreasing direction; include the SMT counterexample  |
| No measure and exploration failed   | Suggest binding a name to the computation and providing a measure in the type position (RFC-027 §6.9)              |

Counterexamples are rendered according to the RFC-013 diagnostic-message specification. Under
nonlinear path guards, a Sat counterexample may be unintuitive—record this as a known limitation and
iterate alongside RFC-013.

### Error Codes

Align these with the E4xxx proof-failure family (E4018 refinement predicate violation, E4020 proof
function required):

| Proposed code | Name                         | Trigger                                                                                                               |
| ------------- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| E4021         | Termination cannot be proved | Exploration failed and no explicit measure is present in the type position (suggest providing a `Terminates` measure) |
| E4022         | Measure does not hold        | The measure obligation was disproved by the SMT solver (include a counterexample)                                     |

The final numbering shall follow the actual state of the RFC-013 registry at implementation time
(code-range validity is guaranteed by the build.rs gate).

### Existing Diagnostic-Layer Defect

In the current implementation, in-scope termination failures are reported as **E8001 “internal
compiler error”** (`Unproven` is formatted as an ICE). Termination checking is not an ICE, and
occupying that code number both misleads users and masks genuine faults. This RFC corrects that as
well: in-scope termination failures use E4021/E4022, and the ICE code is returned to genuine
internal errors.

### Compiler Changes

| Component                           | Change                                                                                                                                                                                                                                                         |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `typecheck/layers/termination.rs`   | Unify the interface (the exploration path and the explicit-measure path share obligation generation and decisioning); integrate Z3 (production injects `default_solver()` in `checker.rs`; it is not injected under wasm; unit tests may inject a stub solver) |
| Function call graph + SCC (**new**) | There is no cross-function call graph anywhere in the repository—`TypeDepGraph` captures variable-level type dependencies and cannot be reused. Build a function-level call graph and SCC collection to support measure sharing across mutual recursion        |
| Obligation generation               | Add well-foundedness and strict-decrease obligations, path-guard injection, and lexicographic expansion                                                                                                                                                        |
| Proof pipeline (RFC-009a / #292)    | Reuse the `ConstExpr → SMTLib` chain and operator mappings such as `Mod`; no backend changes                                                                                                                                                                   |
| `util/diagnostic/codes/e4xxx.rs`    | Register E4021/E4022 (through the RFC-013 registry; the build.rs gate applies)                                                                                                                                                                                 |
| locales ×6                          | Templates for the two new codes in six languages                                                                                                                                                                                                               |
| Diagnostic layer                    | Move in-scope termination failures out of E8001 and onto the proof-failure family                                                                                                                                                                              |

### Backward Compatibility

- Programs previously rejected due to termination checking but **without refinement annotations** do
  not enter verification mode under the new criterion and compile successfully—an intentional
  relaxation that only loosens, and never tightens, the rules.
- Programs previously rejected due to termination checking and having refinement annotations can
  pass after a measure is added.
- Positive structural-recursion cases and existing termination tests: expected output remains
  unchanged.

## Trade-offs

### Advantages

- **Zero new syntax**: the measure is written in the type position, reusing the refinement-predicate
  application mechanism; there is no `decreases`-style syntax slot.
- **Alignment with proof-domain behavior**: the termination domain now has a fallback channel
  consistent with the correctness domain, although the placement differs—a proposition that the
  correctness domain cannot prove is written as a proof function in the **body**, whereas a measure
  that the termination domain cannot discover is declared in the **type position**. The two
  mechanisms are identical (both are applications of refinement types).
- **Infrastructure reuse**: the obligations consist of linear arithmetic plus path guards and use
  the pipeline connected by #292, with no new backend.
- **Loops become denotable**: the binding name serves as the anchor; loops and functions are
  completely isomorphic in obligation generation, with no special case needed for loops.

### Disadvantages and Risks

- **The amount of prerequisite infrastructure is no smaller than for mere “wiring”**: a
  function-level call graph and SCC collection must be built, and Z3 is not yet connected to the
  production pipeline. The SCC portion may be deferred (it is an optimization); the call-graph
  portion shares its origin with the SCC, so deferring it means mutual recursion must use a
  separately written measure for each function—it can still pass, but validation is duplicated.
- **Explicit measures impose an authoring burden on a low-frequency path**: the two-part solution
  (measure function + declaration in the type position) is more verbose than an inline annotation.
  This is accepted—the fallback is a low-frequency path, and it provides reusable, independently
  unit-testable measures.
- **Noise from the well-foundedness obligation**: when a measure returns `Int`, every use must prove
  `>= 0`. Mitigation: a lower bound supplied by a parameter refinement is derived automatically; a
  residual obligation is created only when it cannot be inferred, and then only guidance is provided
  rather than rejection.
- **Counterexample quality**: Sat counterexamples under nonlinear guards may be unintuitive. This is
  a known limitation.
- **`Terminates` is the only predicate for which the compiler writes the body**: this departs from
  the purity of “all predicate bodies can be written by users.” The reason is that its assertion
  (measure decrease at every call site or back edge) is intrinsic to the computational structure,
  and user-written predicates cannot reference the function body or loop body. The built-in surface
  is reduced to one name, with no new mechanism.

## Alternatives

- **`with decreases (b)` inline-annotation syntax**: an early proposal in this issue, now withdrawn.
  “Termination checking must not leave an **annotation-syntax** opening” was RFC-027's final
  decision. Inline annotation would turn unsupported termination modes into a syntax position rather
  than a type position, contrary to the worldview that “everything is a YaoXiang function and
  everything is verified by the type checker.”
- **Standalone proof function (`gcd_proof` returns `Terminates(f, m)`, discovered by scanning return
  types)**: an early design, now obsolete. It introduced four kinds of complexity—a “discovery
  mechanism,” a “naming convention,” “multiple candidates, choose the first,” and “how names inside
  a proof-function body are resolved”—all because proof was placed outside the type position. After
  moving it into the type position, all four disappear.
- **Allow only the unary measure form (`Terminates(m)`) and remove the binary form**: shorter, but
  it loses the ability to state measure ownership explicitly (when the measure is defined elsewhere
  or one measure serves multiple computations). The two arities are arities of the same predicate,
  and retaining them costs virtually nothing.
- **No fallback; require users to rewrite code into an analyzable iterative pattern**: this is the
  status quo. gcd / merge partitioning / mutual recursion cannot be rewritten without undermining
  readability—this is precisely the trigger condition for the re-discussion clause.

## Non-Goals

- No new syntax, keywords, or annotation slots.
- No generalized extension of automatic measure synthesis (the four strategies retain RFC-027's
  established plan; explicit measures are used beyond that scope). General measure inference belongs
  to the undecidable “discovery” side; only template boundaries can be specified, and completeness
  cannot be promised.
- No joint solving with RFC-009a borrowed propositions (each is decided independently while sharing
  the backend).
- No totality verification at the dependent-type level.
- No requirement that measures return natural-number types (the Lean `WellFoundedRelation`
  type-class mechanism is not pursued)—the measure's return type is unrestricted, and
  well-foundedness is delegated as an independent obligation to refinement inference or the SMT
  solver.

## Stages and Acceptance

- [x] Obligation generation: well-foundedness / strict decrease, path-guard injection
- [x] Explicit-measure wiring: unary-form anchor resolution (return-type position / binding
      position) + type-position measure extraction
- [x] SMT decision wiring (reuse the #292 pipeline; inject Z3 into the production pipeline—the
      previous injection point had never been invoked)
- [ ] Function-level call graph + SCC collection (measure-sharing optimization). Release condition:
      a need arises for “one measure serving multiple computations” or avoiding duplicate validation
      in mutual recursion
- [ ] Lexicographic expansion (when a measure returns a tuple). Release condition: a real use case
      for a tuple-returning measure appears
- [x] E4021/E4022 registration + six-language locales (three-way consistency: codes ↔ locales ↔
      RFC-013 code table)
- [x] Diagnostic-layer correction: move in-scope termination failures out of E8001 and onto the
      proof-failure family. E4021 already exists; E4022 goes through
      `DisproofKind::MeasureNotDecreasing` into the user domain, with a test case pinning it against
      being downgraded to an ICE
- [x] E2E positive case: gcd (including the “residual obligation does not reject” form), zero
      regressions for structural recursion
- [x] E2E negative cases: invalid measure → E4022 (with counterexample); no measure → E4021
- [x] E2E positive case (loop, type side): the type decision for the binding form
      `Terminates(n - i)` succeeds (D5 resolved)
- [ ] Pending E2E: `is_even`-`is_odd` mutual recursion (awaiting SCC)
- [ ] Binary form `Terminates(FnType, m)` (on hold). Release condition: see §Anchor
- [x] Criterion regression: recursion and loops without refinement annotations are no longer
      rejected by termination checking; obligations still trigger when refinement annotations are
      present
- [x] Acceptance demo: write a declaration with an invalid measure → compilation fails and the
      counterexample is readable (`measure_not_decreasing_err.yx`); correct it → compilation
      succeeds (`measure_decreasing.yx`)

## Related

- #318 (the issue that initiated this RFC), #251 (parent milestone P1)
- RFC-027 (parent: §7 refinement-type criterion, §6.1–6.5 four measure-exploration strategies, §6.9
  explicit measure, re-discussion clause under §Open Questions)
- RFC-009a / #292 (shared SMT pipeline and path-condition collection—prerequisite infrastructure)
- RFC-013 (error-code registry and proof-failure semantic family)
