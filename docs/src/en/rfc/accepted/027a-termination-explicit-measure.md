---
title: 'RFC-027a: Explicit Termination Measure'
status: 'Under review'
author: 'Chen Xu'
created: '2026-09-14'
updated: '2026-12-12'
issue: '#318'
impl_status: 'partial'
---

# RFC-027a: Explicit Termination Measure

## Abstract

RFC-027 §7 defines the termination-checking criterion as **refinement types** (the presence of a
refinement enters verification mode), and §6.9 gives the language-level form of explicit measures
(the built-in predicate `Terminates`, a core primitive alongside `Int` and `Never`). Both are
language-design issues and belong to the host RFC, which is finalized.

This sub-RFC takes up the implementation mechanisms: how obligations are generated from
computational structures, how the decision pipeline is orchestrated, how diagnostics report errors
and provide a direction for investigation when a proof cannot be established, how measures for
mutual recursion are shared (SCC optimization), and how error codes are registered. **It does not
repeat the language semantics**; it defines only the mechanisms.

## Motivation

### Why a Sub-RFC Is Needed

The criterion (refinement types enter verification mode) and the form (`Terminates` written in the
type position) have already been settled in RFC-027, at language-level granularity. The remaining
issues are too fine-grained and would bloat the host RFC:

- Where obligations come from (recursive call sites, loop back edges, path guards)
- How tuple-returning measures are compared (lexicographic expansion)
- Whether well-foundedness and strict decrease are separate obligations or should be combined
- How automatic exploration and explicit measures coexist in a single pipeline
- How mutual recursion can share one measure without repeating its definition and verification
- How to report an error while providing **a direction for investigation** when nothing can be
  proved

### Trigger

The impetus came from #318: non-structural recursion (gcd-style non-direct decreases, mutual
recursion, and merge partitioning) lies beyond the template sequences used by measure exploration
(all four strategies in RFC-027 §6.2–6.5 take either "a variable of a bounded type" or "a target
type + swap operation" as input), and it cannot be rewritten into an analyzable iterative pattern
without undermining readability. The re-discussion clause in RFC-027's "Open Questions" section is
therefore activated.

## Proposal

### Relationship to Automatic Exploration

An explicit measure **is not another pipeline**; it is an input used after exploration fails. Once a
measure is supplied, the same proof pipeline still verifies the same set of obligations: the
producer (including SMT) submits a candidate certificate, `Kernel::check` adjudicates it, and
`unsat` does not lead directly to `Proved` (RFC-027 §8). If an obligation is disproved, an error is
reported with a counterexample; if it cannot be proved, an error is reported with a suggested
direction for investigation. Full automation remains the default: exploration always runs first, and
user intervention occurs only after exploration fails.

This makes both paths share every downstream mechanism—obligation generation, adjudication,
lexicographic expansion, and diagnostic formatting each have a single implementation.

### Obligation Generation

For a function `f` and a measure `m`, generate two **independent** obligations, expanded for every
recursive call site (including cross-function calls within an SCC):

1. **Well-foundedness**: `m(args) >= 0`—the measure lies in the natural numbers; when the measure
   returns a non-natural-number type, use the lower bound of a well-founded order on that type.
   Derive this from argument refinements; when it cannot be derived, it remains an unproven
   obligation and is reported according to the "Decision Pipeline" section. There are no residual
   obligations that may be skipped. A loop's well-foundedness obligation uses the loop condition as
   a guard: non-negativity is required only while the loop continues.
2. **Strict decrease**: at every call site, `m(callee_args) < m(caller_args)`, checked under a
   **path guard**—the guard comes from the branch conditions surrounding that call site, reusing
   RFC-009a's path-condition collection.

The two obligations are kept independent rather than combined because their failure directions
differ: a well-foundedness failure means that the measure's range is incorrect (for example, an
`Int` measure may be negative), whereas a decrease failure means that the recursive arguments do not
move in the measure's direction. Diagnostics must distinguish them to provide the correct direction
(see the "Diagnostics" section).

**Loops work the same way**, with "call site" replaced by "back edge": on every execution path
through the loop body, `m(next-round state) < m(current-round state)`, with the guard coming from
the loop condition and the branches in the body.

**Lexicographic expansion**: when `m` returns a tuple `(m₁, …, mₖ)`, the obligation is expanded
lexicographically into a disjunction chain—`(m₁' < m₁) ∨ (m₁' == m₁ ∧ m₂' < m₂) ∨ …`. Expansion is
performed on the **obligation-generation side**; the SMT side retains linear fragments and does not
depend on native solver support for lexicographic order.

**The measure itself must be evaluable at compile time**: `m` must be a function whose evaluation
can be established by constant folding or structural recursion—recursively deferring the termination
problem to another unproven function is forbidden (to prevent infinite regress). Pathological
measures are rejected by the existing E4012 (constant recursion too deep) and structural checks.

### Decision Pipeline

```
1. 形参递减（结构递归，最强路径，先试）
2. 测度探索：四策略模板序列（RFC-027 §6.2–6.5），找到一个即停止
3. 探索成功 → 生成义务 → producer 交候选证书、Kernel::check 判定 → Proved
4. 探索失败 → 检查类型位是否给出显式测度（Terminates）
     有 → 取该测度生成义务 → 同一条判定
     无 → E4021（终止无法证明，附建议的检查方向）
5. 义务被判伪（反例经内核确认）→ E4022（测度不成立，附反例）
6. 义务证不出（含求解器不可得时的未判定）→ 编译错误，附检查方向（见「诊断」）
```

Levels 1–3 are the path already established by RFC-027; this RFC adds level 4, level 6, and two
error codes. The entire pipeline runs only when a refinement type triggers it (RFC-027 §7)—ordinary
types without refinements generate no obligations.

### Anchor: Unary and Binary Forms

RFC-027 §6.9 defines two arities; this RFC explains where each is placed:

| Form                    | Anchor                 | Placement                                                                                                                                                          |
| ----------------------- | ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `Terminates(m)`         | Name of the binding    | Default form at the definition site—self-recursive functions and loops                                                                                             |
| `Terminates(FnType, m)` | Explicit function type | When the function type to which the measure belongs must be stated explicitly (the measure is defined elsewhere, or the same measure serves multiple computations) |

Neither is a separate construct; they are two arities of the same predicate: a termination
obligation always attaches to "the computation segment marked by the type position in which the
refinement appears." Mutual recursion **need not** use the binary form—each of the two functions can
use the unary form, with the sharing relationship identified by SCC (see below).

### SCC: Measure-Sharing Optimization

For a group of mutually recursive functions (a strongly connected component in the call graph) that
shares one measure, the obligation on a cross-function edge is
`m_callee(callee_args) < m_caller(caller_args)`; when the members share a measure, this reduces to a
same-measure decrease.

**This is an optimization, not a correctness prerequisite**: without sharing, each function can
provide its own measure and close its own proof obligations and still pass. SCC's value is
recognizing that "this group uses the same measure," avoiding repeated definition and repeated
verification.

A new **function-level call graph and SCC collection** must be built—the existing `TypeDepGraph`
records type-annotation dependencies between variables (the VC trigger in RFC-027 §6.1); it is a
variable-level graph and cannot be reused.

### Examples

#### gcd: Non-structural Recursion

```yaoxiang
// Measure: an ordinary function that can be unit-tested and reused
gcd_measure: (a: Int, b: Int) -> Int = { b }

gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}
```

Obligation generation:

1. **Well-foundedness**: `gcd_measure(a, b) >= 0`, that is, `b >= 0`, follows directly from the
   parameter refinement `NonNegative(b)`. Without this refinement (`b: Int`), the obligation cannot
   be proved and is reported according to the "Decision Pipeline" section with a prompt to add a
   lower-bound refinement.
2. **Strict decrease**: at the sole recursive call site `gcd(b, a % b)`, with path guard `b != 0`,
   the obligation is `gcd_measure(b, a % b) < gcd_measure(a, b)`; after substituting the measure
   body, this becomes `a % b < b`.
3. **Adjudication**: the producer proves that the negation `b > 0 ∧ a >= 0 ∧ a % b >= b` is
   unsatisfiable and submits a certificate, which `Kernel::check` replays, yielding `Proved`
   (`a % b` lies in `[0, b)` for nonnegative operands). The two actual arguments of the recursive
   call must also satisfy the callee's parameter refinements (`b > 0`, `a % b >= 0`); these are
   ordinary call-site obligations (RFC-027 §3) and are adjudicated separately from the termination
   obligations.

#### Loop: An Anonymous Construct Becomes Denotable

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

The `Terminates(m)` refinement applies to the value type of the loop body's tail expression, and its
anchor is supplied by the binding name `acc`—the loop can therefore **be denoted by a name**,
eliminating the "an anonymous construct has no denotation" dead end. This also explains the unity of
the two arities: an obligation always attaches to the computation segment marked by the type
position in which the refinement appears; there is no distinction between functions and loops.

**Note the loop body's tail**: the value of a `while` expression is the value of its body block
(spec §2.9). If the tail is written as the assignment statement `i = i + 1`, the block's value is
`Void`, and `return acc` returning `Void` from `-> Int` is invalid. The example above adds the tail
expression `i` after the assignment to provide the value—this example shows only the correct form.

Every obligation carries the guard `i < n`: well-foundedness `n - i >= 0`—the guard yields
`n - i > 0` → Proved; decrease `(n - i') < (n - i)`, and substituting `i' = i + 1` yields `1 > 0` →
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

Each function carries the unary form `Terminates(nat)`, and its parameter has a lower-bound
refinement—without one, well-foundedness `nat(n) >= 0` cannot be proved. After SCC collection, the
two functions are recognized as sharing the same measure, and the cross-function edge obligation
`nat(n - 1) < nat(n)` holds under the guard `n != 0`; both functions are verified in a single closed
loop.

Without SCC recognition, each function can still verify the same obligation independently—it merely
repeats the verification once. This confirms SCC's role as an optimization.

### Diagnostics

**Both well-foundedness and strict decrease must be `Proved`; failure to prove either is likewise an
error, with the attached direction distinguishing the kind of failure.**

This is consistent with host RFC-027 §6.8 (decrease and well-foundedness each submit a certificate
verified by `Kernel::check`) and §12.2 (`Unproven` must not be silently accepted). The suggested
direction for each of the four failure classes is:

| Failure                           | Result            | Suggested direction for investigation                                                                                                                                            |
| --------------------------------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Well-foundedness cannot be proved | Compilation error | Does the measure satisfy a lower bound over its possible values (for example, does an `Int` measure need `>= 0`)? Add a lower-bound refinement to the parameter or loop variable |
| Strict decrease disproved         | E4022             | Do the recursive arguments actually move in the measure's decreasing direction? Attach a counterexample                                                                          |
| Strict decrease cannot be proved  | Compilation error | As above, but without a counterexample; is the path guard strong enough?                                                                                                         |
| No measure and exploration failed | E4021             | Suggest binding a name to the computation and providing a measure in the type position (RFC-027 §6.9)                                                                            |

Counterexamples are rendered according to RFC-013's diagnostic-message specification. With nonlinear
path guards, the Sat counterexample may be unintuitive—record this as a known limitation and iterate
with RFC-013.

### Error Codes

These align with the E4xxx proof-failure family (E4018 refinement predicate violation, E4020 proof
function required):

| Proposed code | Name                         | Trigger                                                                                                          |
| ------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| E4021         | Termination cannot be proved | Exploration failed and the type position contains no explicit measure (prompt to provide a `Terminates` measure) |
| E4022         | Measure does not hold        | The measure obligation is disproved (with a kernel-confirmed counterexample)                                     |

Final numbering is subject to the actual state of the RFC-013 registry at implementation time
(code-range validity is enforced by the build.rs gate).

The diagnostic code used when obligations remain unproven after an explicit measure is supplied
(reusing E4021 "Termination cannot be proved", or using the general `Unproven` code) will be decided
according to the RFC-013 registry during the implementation round; this document establishes only
two things: it must be an error, and the diagnostic must include a suggested direction for
investigation.

### Existing Defects in the Diagnostic Layer

In the current implementation, in-scope termination failures are reported as **E8001 "internal
compiler error"** (`Unproven` is formatted as an ICE). Termination checking is not an ICE; occupying
that code both misleads users and masks genuine failures. This RFC corrects that as well: in-scope
termination failures use E4021/E4022, and the ICE code is returned to actual internal errors.

### Compiler Changes

| Component                           | Change                                                                                                                                                                                                                                                           |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `typecheck/layers/termination.rs`   | Unify the interfaces (the exploration path and the explicit-measure path share obligation generation and adjudication); integrate Z3 (production injects `default_solver()` in `checker.rs`, while wasm does not inject it; unit tests may inject a stub solver) |
| Function call graph + SCC (**new**) | There is no cross-function call graph in the repository—`TypeDepGraph` is a variable-level type-dependency graph and cannot be reused. Add a function-level call graph and SCC collection to support measure sharing for mutual recursion                        |
| Obligation generation               | Add: well-foundedness and strict-decrease obligations, path-guard injection, and lexicographic expansion                                                                                                                                                         |
| Proof pipeline (RFC-009a / #292)    | Reuse the `ConstExpr → SMTLib` chain and mappings for operators such as `Mod`; no backend changes                                                                                                                                                                |
| `util/diagnostic/codes/e4xxx.rs`    | Register E4021/E4022 (via the RFC-013 registry, with the build.rs gate taking effect)                                                                                                                                                                            |
| locales ×6                          | Six-language templates for the two new codes                                                                                                                                                                                                                     |
| Diagnostic layer                    | Move in-scope termination failures out of E8001 and onto the proof-failure family                                                                                                                                                                                |

### Backward Compatibility

- Programs previously rejected because of termination checking but **without a refinement
  annotation**: under the new criterion, they do not enter verification mode and compile directly—an
  intentional relaxation that only loosens, never tightens, the rules.
- Programs previously rejected because of termination checking and with a refinement annotation:
  they can pass after a measure is added.
- Programs that specify an explicit measure but whose well-foundedness or decrease cannot be proved
  (for example, `gcd: (a: Int, b: Int) -> Terminates(b)` without lower-bound parameter refinements):
  they now produce compilation errors, and diagnostics tell the user to add lower-bound refinements.
  This is an intentional tightening—"do not reject residual obligations" amounts to accepting an
  unproven termination assertion. The behavior change is recorded in the host revision list and is
  subject to user decision before implementation.
- Positive structural-recursion cases and existing termination tests: expected output remains
  unchanged.

## Trade-offs

### Benefits

- **No new syntax**: the measure is written in the type position, reusing the refinement-predicate
  application mechanism; there is no `decreases`-style syntax position.
- **Alignment with proof-domain behavior**: the termination domain gains a fallback channel
  consistent with the correctness domain, but the placement differs—an unprovable proposition in the
  correctness domain is written as a proof function in the **body**, whereas a measure that
  exploration cannot find in the termination domain is declared in the **type position**. Both use
  the same mechanism (both are refinement-type applications).
- **Infrastructure reuse**: obligations consist of linear arithmetic and path guards and use the
  pipeline already connected by #292, with no new backend.
- **Loops become denotable**: the binding name serves as the anchor, loops and functions are
  isomorphic in obligation generation, and no special case is needed for loops.

### Drawbacks and Risks

- **The prerequisite infrastructure is no smaller than the "wiring"**: a function-level call graph
  and SCC collection must be built, and Z3 is not yet integrated into the production pipeline. The
  SCC portion may be deferred because it is an optimization, but the call graph comes from the same
  source; deferring both means mutual recursion must provide each function's own measure. This still
  passes, but verification is repeated.
- **Explicit measures impose an authoring burden on a low-frequency path**: the two-piece
  combination (measure function + type-position declaration) is more verbose than an inline
  annotation. This is accepted—the fallback is a low-frequency path, and in exchange the measure is
  reusable and unit-testable. **Noise from the well-foundedness obligation**: whenever the measure
  returns `Int`, `>= 0` must be proved each time. Mitigation: if a parameter refinement already
  provides a lower bound, it is derived automatically; if it cannot be proved, an error identifies
  the missing lower bound, and adding the parameter refinement resolves it. There is no escape hatch
  for "do not reject residual obligations"—that would amount to accepting an unproven termination
  assertion (RFC-027 §6.8, §12.2).
- **Counterexample quality**: Sat counterexamples under nonlinear guards may be unintuitive. This is
  a known limitation.
- **`Terminates` is the only predicate for which the compiler writes the body**: this departs from
  the purity of "all predicate bodies are writable by users." The reason is that its assertion (a
  measure decrease at every call site or back edge) is embedded in the computational structure, and
  user-written predicates cannot refer to function or loop bodies. The built-in surface converges on
  one name, with no new mechanism.

## Alternatives

- **Inline annotation syntax `with decreases (b)`**: an early proposal in this issue, now withdrawn.
  The decision in RFC-027 is that "termination checking leaves no **annotation syntax** escape
  hatch." Inline annotation turns unsupported termination patterns into a syntax position rather
  than a type position, contrary to the worldview that "everything is a YaoXiang function and
  everything is verified by the type checker."
- **Standalone proof function (`gcd_proof` returns `Terminates(f, m)`, discovered by scanning return
  types)**: an early design, now discarded. It introduces four kinds of complexity: a "discovery
  mechanism," a "naming convention," "choosing the first of multiple candidates," and "how names in
  a proof function's body are resolved." All four arise because the proof was placed outside the
  type. Moving it into the type position eliminates all four.
- **Allow only the measure into the type (`Terminates(m)`) and remove the binary form**: this is
  shorter, but it loses the position for explicitly stating which function type owns the measure
  (when the measure is defined elsewhere, or the same measure serves multiple computations). The two
  forms are two arities of the same predicate, and retaining them costs almost nothing.
- **No fallback; require users to rewrite into an analyzable iterative pattern**: this is the status
  quo. gcd, merge partitioning, and mutual recursion cannot be rewritten without undermining
  readability—which is precisely the condition that triggers the re-discussion clause.

## Non-Goals

- No new syntax, keywords, or annotation positions.
- No generalized extension of automatic measure synthesis (the four strategies retain RFC-027's
  established plan; anything beyond that scope uses an explicit measure). General measure inference
  belongs to the undecidable side of "discovery": only template boundaries can be defined, and
  completeness cannot be promised.
- No joint solving with RFC-009a borrowed propositions (each is adjudicated independently, with a
  shared backend).
- No totality checking at the dependent-type level.
- No requirement that measures return a natural-number type (there is no attempt to pursue Lean's
  `WellFoundedRelation` type-class mechanism)—the measure's return type is unrestricted, and
  well-foundedness is an independent obligation handled by refinement inference or SMT.

## Stages and Acceptance

- [x] Obligation generation: well-foundedness / strict decrease, path-guard injection
- [x] Explicit-measure wiring: unary-form anchor resolution (return type position / binding
      position) + extraction of the measure from the type position
- [x] SMT adjudication wiring (reuse the #292 pipeline; inject Z3 into the production pipeline—the
      previous injection point was never called)
- [ ] Function-level call graph + SCC collection (measure-sharing optimization). Release condition:
      a need arises for "the same measure to serve multiple computations" or for mutual recursion
      without repeated verification
- [ ] Lexicographic expansion (when a measure returns a tuple). Release condition: a real use case
      appears for a tuple-returning measure
- [x] E4021/E4022 registration + six-language locales (three-way consistency: codes ↔ locales ↔
      RFC-013 code table)
- [x] Diagnostic-layer fix: move in-scope termination failures out of E8001 and onto the
      proof-failure family. E4021 already exists; E4022 goes through the user-facing domain via
      `DisproofKind::MeasureNotDecreasing`, with a test case pinning it against degradation to an
      ICE
- [ ] E2E positive case: gcd (parameters have lower-bound refinements; both well-foundedness and
      decrease are `Proved`), with no regression for structural recursion The existing case
      `explicit_termination_measure.yx` has no lower-bound refinement and must be rewritten under
      the hard obligation; subject to user decision before implementation
- [ ] E2E negative case: explicit measure whose well-foundedness or decrease cannot be proved →
      compilation error with a suggested direction for investigation
- [ ] Loop-measure path obligations: a decreasing assignment inside a conditional branch is counted
      only on paths that traverse it (RFC-027 "6.1 Design Principles"); an explicit measure on
      `while true` likewise generates two obligations
- [x] E2E negative case: measure does not hold → E4022 (with counterexample); no measure → E4021
- [x] E2E positive case (loop, type-side): the type check for the binding form `Terminates(n - i)`
      succeeds (D5 resolved)
- [ ] E2E pending implementation: `is_even`–`is_odd` mutual recursion (awaiting SCC)
- [ ] Binary form `Terminates(FnType, m)` (on hold). Release condition: see §Anchor
- [x] Criterion regression: recursion and loops without refinement annotations are no longer
      rejected by termination checking; obligations are still triggered when refinement annotations
      are present
- [x] Acceptance demonstration: write a declaration whose measure does not hold → compilation fails
      with a readable counterexample (`measure_not_decreasing_err.yx`); after correcting it,
      compilation passes (`measure_decreasing.yx`)

## Related Work

- #318 (the issue that initiated this RFC), #251 (parent milestone P1)
- RFC-027 (host: §7 refinement-type criterion, §6.1–6.5 four measure-exploration strategies, §6.9
  explicit measure, §"Open Questions" re-discussion clause)
- RFC-009a / #292 (shared SMT pipeline and path-condition collection—prerequisite infrastructure)
- RFC-013 (error-code registry and proof-failure semantic family)
