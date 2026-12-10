---
title:
  'Verification Core Design Outline: Π/Σ, Path-Sensitive Hoare, Certificate Kernel, and Program
  Equivalence'
description:
  'Acceptance-oriented compiler: Π/Σ core, state model, certificate kernel, program-equivalence
  specifications, and implementation roadmap'
---

# Verification Core Design Outline

> This is a design outline, not the body of an RFC or a task ledger. Semantic decisions are governed
> by RFC revisions; task contracts are governed by issues / AgentTeams.
>
> Authority chain: RFC (basis) → SPEC / design documents. This document proposes revisions to
> RFC-027, RFC-011, RFC-010, and RFC-039, and carries the new surfaces in sub-RFCs 027c/011c; it
> provides an implementation roadmap. See Section 9 for the revision list and Section 10 for the
> implementation roadmap.

## 0. Summary

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates a program into
path-sensitive state transitions, automatically generates proof obligations, and hands those
obligations to a producer outside the TCB—symbolic execution, SMT, and proof search—to find
certificates, which a small kernel, `Kernel::check`, replays step by step. Specifications are
relations between states: `pre/post`, `impl ≡ ref`, and `invariant`. Ownership, IO, units, and group
actions are all domain libraries over the same set of state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination/erasure.
The verification layer (path-sensitive Hoare, certificate kernel, program equivalence) is built on
this core. It is not a Lean clone: its differentiation lies in program logic and acceptance
engineering, not in the core calculus, but the core calculus is a necessary prerequisite. It
addresses five concrete problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications/proof
   terms;
1. The trust root for proofs is SMT’s `unsat`, not certificates;
2. Types lose information in four places: numeric width, implicit conversion, path joins, and
   unknown types;
3. There is only single-program refinement, not equivalence between programs;
4. There is no structured acceptance diagnostics and repair loop.

Success criteria: a business theorem `impl ≡ ref` is proved by a kernel-checked certificate under
the given specifications and axioms; an SMT/proof-search conclusion does not constitute `Proved`;
type leaks have red-state test cases and classifications; diagnostics can guide external repairs.

## 1. Problems

### 1.1 Acceptance Gap for Automatically Generated Code

The cost of code generation is decreasing, while the cost of acceptance is increasing. Testing is
probabilistic: it can establish only that “this set of inputs did not trigger an error,” not that
“all inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but
cannot rule out business semantics, units, numeric boundaries, or information lost after path joins.

The typical defects in automatically generated code are not problems with “syntax/method names,” but
four kinds of information-loss points:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and an
  operator’s result type varies with the operand position;
- Path insensitivity: refinements within branches are lost after a join, leaving only the declared
  type after `if`;
- Unknown/dynamic: IR result types fall back to `TypeRef("?")`, and FFI returns opaque handles;
- Proof trust: SMT’s `unsat` is treated directly as `Proved`, with no certificate or kernel.

These are not abstract complaints that “the types are not strong enough,” but concrete
inconsistencies identifiable in the repository.

### 1.2 Four Information-Loss Points in the Existing Pipeline

#### 1.2.1 Numeric Width and Implicit Widening

- `arithmetic_result_ty` returns the **left operand’s** type directly for `Int(_) + Int(_)`; it does
  the same for `Float(_) + Float(_)`.
- The operator interface’s builtin scalar matching compares by “variant” and is width-insensitive;
  `Int(32)` and `Int(64)` are treated as the same during dispatch.
- `unify` in `TypeConstraintSolver` in turn requires `n1 == n2` for `Int(n1)` and `Int(n2)`.
- The consequence of three inconsistent criteria is that `Int32 + Int64` is accepted with a result
  type that may be `Int32`; `Int64 + Int32` may be `Int64`; and `a + b` and `b + a` may have
  different types. Mixed `Int + Float` always returns `Float(64)`, and `Float32` is lost. Assignment
  sites also permit implicit widening from `Int → Float`.

This is direct evidence that “two kinds of int are not one kind” and that “`+-` changed.” It is not
a matter of style; the type domain is wider than the business domain.

#### 1.2.2 Refinements Lost at Path Joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within a branch are removed by depth at `exit_scope`; the state after a join has no representation
for “disjunction.” Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path
```

Path sensitivity exists only within an individual branch and does not cross a join. This is a common
source of generated code that “looks correct but fails at boundaries.”

#### 1.2.3 Unknown-Type Fallback

When the result type of a call cannot be determined, `expr_result_types` in `TypeCheckResult` falls
back to the explicit unknown `TypeRef("?")` on the IR side. This is not the source language’s `Any`,
but it is the compiler’s internal “any hole”: after the IR/backend receives an unknown type, it can
only handle it conservatively or dynamically.

FFI’s `ExternRef`/`LibraryRef` are opaque handles with no current contract/ownership/lifetime proof.
If the reflection draft (RFC-033) is adopted, it will open another dynamic surface.

#### 1.2.4 Proof Trust

- The failure algebra has only `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `try_implication` in `layers/predicate.rs` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time into `Bool` (`proof_execution.rs`), rather than being
  proof terms replayed by the kernel.
- RFC-027’s contract is “producer submits proof/certificate → kernel replays → verdict.”

#### 1.2.5 Specification–Implementation Inversion

Specifications already use GAT (§6.2), conditional types (§8.1), type families (§8.2), and dependent
record Σ (§8.3), but foundational usability is not aligned:

- Record patterns cannot be found in any production implementation under `src/`
  (`Pattern::Record`/record pattern have zero matches); record destructuring in
  specifications/examples cannot be promised as an available feature.
- Generic constraints (`T: Add`) have corpora/tests, but coverage is incomplete
  (cross-module/record-field/nested constraints, etc.; the historical scope boundaries of
  #511/#519).
- As a result, the type-system specification promises more features than users can actually use.
  This is a credibility problem, not a minor case of “documentation running ahead.”

The Π/Σ core must absorb GAT/conditional types/type families/Σ, but it must proceed bottom-up: first
make generic constraints/record patterns usable, then add GAT/conditional types/type
families/complete Π/Σ. 011c must no longer contain “spec-only” features; every feature must have an
implementation/acceptance plan (see the comparison matrix in §10.2c).

### 1.3 Coverage and Gaps in Existing RFCs

| RFC                                                                                                             | Already covered                                                                                  | Gaps required by this design                                                                                                       |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdicts, certificate/kernel design, SMT outside the TCB by default, Σ, termination | Kernel not implemented; three-argument `check` does not receive Γ; no inter-program equivalence; proof-function trust is undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ        | No complete Π/Σ/inductive families/proof terms; no numeric/path/unknown precision policy                                           |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                             | Surface for numeric nominal types/units/quotient types                                                                             |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                             | Placement of verification stages/certificate obligations/L2 specification elaboration                                              |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                                 | Resource logic/IO protocols/environment axioms                                                                                     |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                          | Adversarial test shape for certificates/kernels                                                                                    |

Conclusion: the existing RFCs are sufficient to carry the skeleton of a “proof pipeline,” but not
the complete design of “path-sensitive Hoare + program equivalence + type precision.” The approach
must be **primarily modification, secondarily addition**: rewrite RFC-027 for the kernel/Γ/SMT
downgrade/proof-function trust; rewrite RFC-011/010/SPEC for numeric/path/unknown precision; rewrite
RFC-039 for stages/obligations; carry L2 relational specifications in sub-RFC-027c; and carry the
complete Π/Σ core in sub-RFC-011c (see §9.9).

### 1.4 Design Goals and Non-Goals

**Goals**

0. A complete Π/Σ core: dependent functions/dependent pairs/inductive families/proof
   terms/universes/defeq/elaboration/termination/erasure; it is the language foundation for the
   verification layer.
1. The kernel is the sole source of `Proved`; SMT/proof search produces only candidate certificates
   or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins preserve
   disjunction information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence is
   writable and checkable.
4. Type precision is sufficient to support those specifications: no leaks across numeric, nominal,
   path, or unknown dimensions.
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification–implementation consistency: every spec feature in the type system has an
   implementation/acceptance plan; there are no spec-only features.

**Non-Goals (This Stage)**

- Complete IO/concurrency/ownership Hoare logic (pure functions, sequential execution, and a single
  resource first);
- Native backend/translation validation (system-level design comes separately);
- Group/quotient/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works);
- Lean’s mathematical library/tactic ecosystem/full mathlib; this is not a general theorem prover;
- Mathematical formalization not required for program verification.
- No LLM/external generator framework is introduced; code/specifications/proofs generated by LLMs or
  tools are merely external inputs.

The Π/Σ core is a necessary investment, not a goal of “making the system stronger”; the goal is
program acceptance.

## 2. Core Model

### 2.0 Dependent Type Core (Π/Σ): Language Foundation

The verification layer is not built in a vacuum: it requires a language core capable of expressing
“propositions/proofs dependent on values.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Contents                                                                                    | Relationship to Existing Code                                                       |
| ---------------------- | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| Π types                | `(x: A) -> B(x)`; dependent functions; application; βη                                      | `DepFn` is a dormant seed; `Fn` does not support return-type dependence             |
| Σ types                | `(x: A, B(x))`; dependent pairs; projections; Σ records                                     | Reuse `record_model`/Σ records; extend `Struct`                                     |
| Inductive families     | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursive children/pattern matching             | `Enum`/`Struct` are ADT subsets; inductive families/recursive children are required |
| Universes              | `Type_n` (internal levels); cumulativity; proof irrelevance                                 | `UniverseLevel` is a seed; complete checking is required                            |
| Definitional equality  | βδι, η, recursive-child computation; normalization/convertibility                           | `defeq`/`normalize` are seeds; full type-level support is required                  |
| Proof terms            | Proposition = type; proof = inhabitant; erasure                                             | RFC-027’s `Certificate` is transitional; the target is a proof term                 |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, error messages      | Existing HM inference must be migrated or coexist                                   |
| Termination/positivity | Structural recursion/well-founded recursion; inductive-family positivity; universe checking | A termination layer already exists; it must be moved into the kernel                |
| Erasure                | Proofs/compile-time items do not enter the runtime layout                                   | Σ witness erasure already exists; full kernel support is required                   |

**Why completeness is required**:

- L2 specifications need value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which the
  restricted subset cannot express;
- Proposition = type and proof = term are required for the kernel to check proof terms rather than
  merely trusting solver steps;
- Resources/protocols/units/group actions require dependent types to carry them (such as file-handle
  state, currency units, or vector lengths); these are things the Π/Σ core must be able to express,
  while the concrete domain-library rules belong in L4 and the core does not implement domain
  theory.
- The unified term world (RFC-027 §4) requires types/propositions/proofs/programs/resources to share
  one term system.

**Costs**:

- Replacing/extending HM inference, monomorphization, and the `MonoType` representation; activating
  `DepFn` and reusing Σ records;
- Elaboration/defeq/termination/universes/inductive families are research-grade engineering;
  performance and error messages are long-term work;
- Existing corpora/tests require migration and classification; this is not “adding one feature,” but
  replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core provides the **language/proof terms**; the verification layer provides the **program
  logic** (State/Hoare/specifications/certificates);
- Kernel = dependent type checker; `LogicSignature` = axiom/library interface; SMT/proof search
  produces proof terms/lemmas;
- Path-sensitive Hoare can be encoded as a logic in dependent types (proposition = type), or as an
  independent judgment + proof term; either way, the kernel checks it.

### 2.1 Four Concepts

| Concept     | Semantics                                                           | Carrier                                                                    |
| ----------- | ------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| State       | Path condition + refinement + resource assertion at a program point | `Γ`, `Ω`, `Ρ`                                                              |
| Transition  | `{P} stmt {Q}`; composition of sequencing/branching/loops/calls/IO  | Hoare rules                                                                |
| Spec        | Relation between initial/final states, or between two programs      | `pre/post`, equations at both ends, invariants (Type families/refinements) |
| Certificate | Proof term/derivation sequence (a proof term under Π/Σ)             | `Kernel::check` type checking                                              |

Two engines: **Producer** (symbolic execution/SMT/proof search, outside the TCB) and **Kernel** (the
sole trust root). One loop: **diagnostics → repair → re-acceptance**.

```
程序 ──elaborate──▶ 义务 + 候选证书
                        │
              producer（TCB 外）
                        │
                        ▼
              Kernel::check(signature, proof_term, proposition, Γ)
                        │
          ┌─────────────┼─────────────┐
          ▼             ▼             ▼
       Proved(checked) Disproved(model) Unproven(reason)
          │             │             │
       编译通过       编译错误       补证据/修复
```

### 2.2 State: Path Condition + Refinement + Resource Assertion

The semantic definition of State is:

```
State = (Γ, Ω, Ρ)
Γ : 路径条件（布尔命题的合取）
Ω : 精化映射（变量/字段/项 → 约束）
Ρ : 资源断言（所有权/句柄/协议状态）
```

- `Γ` contains facts known to hold on the current control-flow path; they originate from branch
  guards, `assert`, `match` patterns, and injections within evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` is the resource/IO-layer extension; it may remain empty before Stage 6.
- State is a semantic object; an implementation need not materialize one object per line. A symbolic
  executor maintains `(Γ, symbolic state)`, and State is a way of reading that representation.

**Join**: the exit state of `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = 按变量合并：保留两分支共同约束；不同约束以析取保存
Ρ_out = 资源断言必须两边一致；不一致即报错（资源不能“有时有、有时无”）
```

**Path splitting**: when disjunctive expressiveness is insufficient—for example, when exact integer
intervals are required—the state is split by branch/guard, and the same goal is proved separately.
Path splitting is a precision fallback, not the default; disjunctive joins are used by default to
control state size.

**Evidence boundary (barrier)**: function bodies/closure bodies/`spawn` bodies are boundaries; facts
outside do not enter the body, and facts inside die when leaving it. The current
`FlowSensitiveGamma` already has the barrier concept; this design promotes it to an explicit State
rule.

**Kill set**: assigning to a `mut` variable kills all Γ facts that reference that variable; this is
conservative but sound. Path sensitivity does not mean “remembering every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of each statement is a state transition:

| Statement                       | Rule (summary)                                                                                                  |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Assignment `x = e`              | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts depending on `x`                                          |
| Sequencing `s1; s2`             | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                   |
| Branching `if c {s1} else {s2}` | Prove each branch separately; join at the exit using §2.2                                                       |
| Loop `while c {s}`              | Requires an invariant `I`: `I ∧ c ⇒ wp(s, I)`, `I ∧ ¬c ⇒ Q`; termination is proved separately (variant/measure) |
| Call `f(a)`                     | Use `f`’s `pre/post` contract; actual arguments satisfy `pre`, and the return value satisfies `post`            |
| IO `read(f)`                    | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (Stage 6)                           |
| `unsafe`/FFI                    | Boundary contract + runtime validation; validation code must not silently cross it (Stage 6)                    |

**Forward vs. backward**: by default, path-sensitive inference uses the **strongest postcondition
(SP)** because it directly produces State. When the target specification is a postcondition, use the
**weakest precondition (WP)** to generate obligations. The two are equivalent; the choice depends on
which side is easier to automate, and no second semantics is introduced.

**Obligation generation**: every transition point generates a verification condition (VC); a VC is a
proposition handed to a producer to seek a certificate. If the producer cannot produce one, the
result is `Unproven`; it must not be silently accepted. Loop invariants/call contracts/resource
protocols are inputs to VCs; when absent, they must be supplied by a person/tool rather than guessed
by the compiler.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimal specification surface (current RFC-027 syntax: propositions are types, proofs are
functions; pre/post use refined types) is:

```
# Proposition/proof (RFC-027 §4.3)
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# Precondition: argument refinement (RFC-027 §10)
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# Postcondition: return value depends on refinement (RFC-027 §10)
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

The proposition body of `CheckoutOptEquiv` contains business-function calls and therefore belongs to
the 027c relational-proposition surface; the current RFC-027 covers only data refinements such as
`Positive`/`Sorted`. The decision is **not to add new keywords**: specifications use `Type`
families/refinements/proof functions; under Π/Σ, propositions = types and proofs = terms.

**Scope**:

| Form                    | Meaning                                                                      | Automation                                                           |
| ----------------------- | ---------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| Universal               | Prove `impl ≡ ref` for all inputs                                            | Requires induction/invariants; hardest                               |
| Bounded/business domain | Validate within a domain (e.g., cart ≤ N items), with a coverage certificate | Can use symbolic execution/enumeration; often sufficient in practice |
| Property                | Prove only an invariant (inventory nonnegative, total = sum of line items)   | Cheapest; feasible at L1                                             |

**Equivalence kinds**:

- **Observational equivalence**: the same input produces the same output (pure functions);
- **Trace equivalence**: the same sequence of external interactions (IO/protocols);
- **Refinement**: the implementation’s permitted behavior set ⊆ the specification’s permitted
  behavior set;
- **Translation validation**: source ≡ IR ≡ machine code (system level/backend).

**Critical boundary**: the compiler can accept only correctness “relative to a specification,” not
whether “the specification matches the intent.” Specifications are confirmed by people; external
parties may draft them, but cannot replace confirmation. This step cannot be eliminated.

### 2.5 Certificate: Proof Term/Derivation, Γ

A certificate is the compile-time representation of a “proof term.” Its minimal structure is:

```
Certificate {
  signature_hash: ContentHash,
  proposition: Proposition,
  steps: [ProofStep],
  evidence_refs: [EvidenceRef],
}

ProofStep {
  rule: RuleId,
  premises: [StepId | AxiomId | GammaId | EvidenceId],
  context: Γ,                 // Assumptions used by the certificate; must be reconciled with the real Γ
  conclusion: Proposition,
  subst: Substitution,
}
```

**Receiving Γ is a hard requirement**: the current three-argument
`check(signature, certificate, proposition)` in RFC-027 §4 does not check whether `context` is the
real Γ. With the producer outside the TCB, a certificate could carry `[P]` and then prove `P` in one
`Assumption` step. This design defines the input to `Kernel::check` as
`(signature, certificate, proposition, Γ)`; an `Assumption` step must match the real Γ. This is a
semantic revision to RFC-027.

Under Π/Σ, the step structure above is replaced by proof terms; the step form is retained for
external lemma/axiom libraries (§4.9).

**Certificate lifecycle**: in Stage 1, the certificate is discarded after being checked by the
kernel—the checking itself is the purpose. In Stage 4, cross-module caching/incremental reuse is
added (invalidated by `signature_hash`). Do not create a dead “certificate storage” field in
Stage 1.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, proof search; produces candidate
  certificates/hints/counterexamples; **outside the TCB by default**: conclusions require
  certificate/model verification, and this does not imply that the implementation is poor.
- **Kernel**: deterministic replay; does not search, guess, or fill in certificates; the sole source
  of `Proved`.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs must likewise be
  rejected/accepted by the kernel, and diagnostics must be able to guide repairs.

### 2.7 An Example Used Throughout

Business function: shopping-cart total, including discounts. The types/functions use the current
syntax from RFC-011, RFC-010, and RFC-027:

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # Reference implementation: sum item by item - discount
total_opt: (cart: Cart) -> Money = { ... }   # Optimized implementation: formula/cache

# RFC-027 §4.3: propositions are types, proofs are functions
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> Note: the proposition body of `TotalOptEquiv` contains business-function calls and therefore
> belongs to the 027c relational-proposition surface; the current RFC-027 predicate pipeline covers
> only `Positive`/`Sorted` data refinements, not arbitrary function calls. The decision is **not to
> add new keywords**: when a named specification is needed, use a `Type` family + proof function,
> without introducing `theorem`/`≡`.

Acceptance path:

1. Type/unit checking for `total_ref`/`total_opt`: same currency for `Money`; `+` does not mix
   widths;
2. Path-sensitive obligations: cart nonempty/discount range/amount nonnegative;
3. Equivalence proof: structural induction over `Cart` (or bounded validation over the business
   domain); each branch’s State is combined by join;
4. The proof term/certificate is checked by the kernel; SMT provides only hints;
5. Repair: if a branch’s totals differ, diagnostics provide a counterexample/obligation, and
   external code or the specification is repaired.

This example covers type precision, path sensitivity, equivalence, and the acceptance loop
simultaneously; it is a candidate for the Stage 4 vertical slice.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current syntax of RFC-011/010/027 (records, type families,
refinements, proof functions). Propositions involving business-function calls/cross-function
relations belong to 027c; units/dimensions belong to the P7 domain libraries; examples use comments
to mark these rather than presenting unimplemented syntax as current syntax. These examples are
acceptance slices, not core definitions; numeric/unit/physics libraries are in P7, while the core
provides only dependent types and proof terms.

#### 2.8.1 Numerical Simulation: Damped Harmonic Oscillator

```
Vec2: Type = { x: Float, y: Float }
Oscillator: Type = { pos: Vec2, vel: Vec2, omega: Float, gamma: Float }

Energy: (s: Oscillator) -> Float = {
    kinetic = 0.5 * (s.vel.x * s.vel.x + s.vel.y * s.vel.y)
    potential = 0.5 * s.omega * s.omega * (s.pos.x * s.pos.x + s.pos.y * s.pos.y)
    return kinetic + potential
}

# Reference: analytic/small-step; numerical: semi-implicit Euler (only the interface is shown here)
step_ref: (s: Oscillator, dt: Float) -> Oscillator = { ... }
step_num: (s: Oscillator, dt: Float) -> Oscillator = { ... }

# Single-step energy error bound (027c relational proposition)
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

Acceptance points: single-step error bound; N-step extension to a drift bound via
induction/invariants; SMT/interval arithmetic provides only hints, while the certificate is checked
by the kernel.

#### 2.8.2 Physics: Projectile Motion and Horizontal-Momentum Conservation

```
Vec2: Type = { x: Float, y: Float }
Projectile: Type = { pos: Vec2, vel: Vec2, g: Float }
PositiveFloat: (x: Float) -> Type = { x > 0.0 }

# Units: pos: m; vel: m/s; g: m/s^2 (P7 unit domain library; Float + comments are used here)
step: (p: Projectile, dt: PositiveFloat(dt)) -> Projectile = {
    return Projectile(
        pos = Vec2(x = p.pos.x + p.vel.x * dt, y = p.pos.y + p.vel.y * dt),
        vel = Vec2(x = p.vel.x, y = p.vel.y - p.g * dt),
        g = p.g
    )
}

HorizontalMomentum: (p: Projectile) -> Float = p.vel.x
MomentumConserved: (p: Projectile, dt: PositiveFloat(dt)) -> Type = {
    HorizontalMomentum(step(p, dt)) == HorizontalMomentum(p)
}
momentum_conserved: (p: Projectile, dt: PositiveFloat(dt)) -> MomentumConserved(p, dt) = { ... }
```

Acceptance points: `vel.x` remains exactly unchanged without horizontal external forces; `g` in the
vertical direction affects only `vel.y`; unit conversion is handled by the P7 domain library;
cross-function equalities belong to 027c.

#### 2.8.3 High-Precision Numerics: Kahan Summation and Error Bounds

```
KahanState: Type = { total: Float, c: Float }

kahan_add: (s: KahanState, x: Float) -> KahanState = { ... }
sum_naive: (N: Int, xs: Array(Float, N)) -> Float = { ... }
sum_kahan: (N: Int, xs: Array(Float, N)) -> Float = { ... }

# Reference/high-precision oracle; not a runtime implementation
sum_ref: (N: Int, xs: Array(Float, N)) -> Float = { ... }

KahanError: (N: Int, xs: Array(Float, N)) -> Type = {
    fabs(sum_kahan(N, xs) - sum_ref(N, xs)) <= 0.000000000001 * fabs(sum_ref(N, xs))
}
kahan_error: (N: Int, xs: Array(Float, N)) -> KahanError(N, xs) = { ... }
```

Acceptance points: the error bound is relative; empty arrays/zero sums require separate handling;
`sum_ref` is a reference implementation/high-precision oracle and must not be treated as a runtime
implementation; Kahan’s bound depends on input conditions (the example shows only the shape).

#### 2.8.4 High-Precision Control: PID Anti-Windup

```
PositiveFloat: (x: Float) -> Type = { x > 0.0 }

Pid: Type = {
    kp: Float,
    ki: Float,
    kd: Float,
    integral: Float,
    prev_error: Float,
    limit: Float
}

clamp: (x: Float, lo: Float, hi: Float) -> Float = {
    if x < lo { return lo }
    if x > hi { return hi }
    return x
}

step: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> Pid = {
    integral = clamp(c.integral + c.ki * error * dt, -c.limit, c.limit)
    derivative = (error - c.prev_error) / dt
    return Pid(
        kp = c.kp, ki = c.ki, kd = c.kd,
        integral = integral, prev_error = error,
        limit = c.limit
    )
}

next_integral: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> Float = {
    s = step(c, error, dt)
    return s.integral
}

IntegralBounded: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> Type = {
    fabs(next_integral(c, error, dt)) <= c.limit
}
integral_bounded: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> IntegralBounded(c, error, dt) = { ... }
```

Acceptance points: `limit > 0` is a precondition; the integral is clamped to `[-limit, limit]`;
`dt > 0` is guaranteed by the refinement; the proportional/derivative terms do not change the
integral bound; timing jitter/overflow requires a separate resource/numerical contract.

| Domain                  | Type/function | Proposition                      | Automation                                   |
| ----------------------- | ------------- | -------------------------------- | -------------------------------------------- |
| Numerical simulation    | Oscillator    | Single-step energy error bound   | Interval/error analysis; inductive extension |
| Physics                 | Projectile    | Horizontal-momentum conservation | Symbolic simplification; exact equality      |
| High-precision numerics | Kahan         | Relative error bound             | Error analysis; reference implementation     |
| High-precision control  | PID           | Integral bound                   | Interval/linear arithmetic                   |

## 3. Type-System Changes

### 3.1 Integration of Path-Sensitive State

Existing foundations:

- `MonoType::Refined { base, constraint }` expresses refinements;
- `FlowSensitiveGamma` expresses path conditions;
- `record_model` / Σ expresses record-field dependencies;
- `layers/ownership` expresses Move/Dup/borrowing.

Required integration:

1. **A unified view of State**: elevate the four levels of `check_predicate` (direct eval / Γ / SMT
   / proof function) to “decide a proposition over State”; `Γ`, `Ω`, and `Ρ` are three projections
   of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; preserve disjunction at branch exits; when merging
   `Ω`, retain common constraints and store differing constraints as a disjunction.
3. **Loop invariants**: a loop’s `I` is supplied by a person/tool (a small number, not one per
   line), or inferred from a template; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` become State transitions; call sites do not repeatedly inline the
   callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction points/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending decision)**:

| Option                      | Rule                                                                                           | Advantages                                                             | Costs                                                      |
| --------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ---------------------------------------------------------- |
| A Strict nominal            | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` is required                     | Consistent with “two kinds of int are not one kind”; proofs are simple | Existing mixed-width code becomes an error (Class D)       |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type with an overflow contract | Less disruption; still provable                                        | Requires a lattice/axioms; result-type rules must be fixed |
| C Status quo                | Left operand determines the type + width-insensitive                                           | Zero changes                                                           | Exactly the bug in §1.2.1                                  |

**Recommendation**: use A for validation code; use B as an explicit `widen` library. The reason is
not “change surface area,” but correctness: the type of `a + b` must not depend on operand order;
losing width produces silent mistyping.

**Operator types**: each operator’s domain/codomain/overflow/failure behavior should be written into
axioms rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: these belong to an L4 domain library and do not enter the kernel. The type
layer provides tags/dimension parameters, while the axiom layer provides group/monoid laws. Two
currencies/two units are not one kind.

### 3.3 Isolation of unknown / any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole. When
  validation code encounters an unknown type, it should report `Unproven`/an error rather than
  continuing silently.
- FFI’s `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  mode; perform runtime validation at the boundary.
- If the reflection draft (RFC-033) is adopted, define a separate dynamic boundary; validation code
  disables it by default.
- Principle: **unknown types may occur only at boundaries and must not cross validation code**.

### 3.4 Resource/IO Types (Stage 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprint.
- Linear/affine: a resource with `q=1` cannot be copied; `ref` is a shared resource; `q=0` is
  compile-time erasure.
- Protocol: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extension: frame rule for resource assertions; disjoint resources can be composed in
  parallel.
- Environment axioms: the semantics of the file system/network/DB are an explicit axiom library;
  proofs are relative to the axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Stage 4)

- New semantic surface: relations between two endpoints/proof obligations; the surface uses existing
  `Type` families/refinements/proof functions, with no new keywords.
- Reference implementation: `ref` is an executable function; the theorem asserts `impl ≡ ref`.
- Scope: universal/bounded/property; bounded validation includes a coverage certificate.
- Semantics: relational Hoare/trace equivalence based on State; pure functions use observational
  equivalence, and IO uses trace equivalence.
- Under the Π/Σ core, proposition = type and proof = term; endpoint equations may be identity
  types/inductive families; the return type of a proof function is the proposition.
- This is a new language surface and, by decision, is carried in sub-RFC-027c (see §9.7).

### 3.6 Boundary Between the Type System and Proof System

- `defeq`/`normalize` are **trusted direct-decision rules** (a trusted normalizer), not producers;
- SMT is an **outside-the-TCB producer** (not trusted by default; it may be promoted after
  verification); `unsat` is only a hint;
- `Bool` proof functions are retained only for migration compatibility (interpreter execution is a
  known trust assumption); under Π/Σ, write a proof term returning a proposition for the kernel to
  check;
- Axiom libraries are a **trust surface**: registered, hashed, and auditable; the more axioms there
  are, the smaller the kernel must remain;
- Do not hide environment axioms in the compiler; do not write “the compiler thinks it is correct”
  into a rule.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as a valid step of derivation.” Fields are pruned according to
“implement only what has a consumer,” without creating empty shells.

| Field     | Purpose                                             | Stage 1                                   | Later                                  |
| --------- | --------------------------------------------------- | ----------------------------------------- | -------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Builtin Bool/Int/Type                     | Resource/unit/quotient-type extensions |
| rules     | Rules the kernel can replay                         | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules     |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom library/environment contracts    |
| libraries | Axiom/proof library manifest + hash                 | Empty                                     | User/project libraries                 |
| hash      | Covers sorts/rules/axioms/libraries                 | Required                                  | Cross-module/cache key                 |

**Boundary of `sorts`**: `Bool`/`Int` provide only categories of terms/propositions; arithmetic
theories and widening rules belong in `libraries`/`axioms`, not in the core.

**Not done**: Stage 1 does not implement a complete manifest for `LibraryRef` or consume the `space`
classification of `sorts`. Fields without consumers are not implemented and are recorded for later
stages; this is more honest than creating an empty shell and forgetting it.

**Replaceable signatures**: the same kernel replays under arithmetic/resource/constructivist
signatures; certificates carry `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translation terms/bridging axioms/re-proving); no implicit transfer is
performed.

### 4.2 Certificate and ProofStep

The minimal certificate is:

```
Certificate {
  signature_hash: ContentHash,
  proposition: Proposition,
  steps: [ProofStep],
  evidence_refs: [EvidenceRef],   // Empty in Stage 1
}

ProofStep {
  rule: RuleId,
  premises: [StepId | AxiomId | GammaId | EvidenceId],
  context: Γ,
  conclusion: Proposition,
  subst: Substitution,
}
```

Stage 1 rules:

| Rule       | Semantics                                        | Kernel checking                                                                                      |
| ---------- | ------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Eval       | The proposition normalizes to true under Γ       | Rerun normalization; do not use the producer’s Boolean value                                         |
| Assumption | The proposition is a member of Γ                 | Reconcile it item by item with the real Γ; do not accept a forged context carried by the certificate |
| ModelCheck | A counterexample model falsifies the proposition | Substitute the model and evaluate; only a false evaluation counts as Disproved                       |
| DefEq      | Type equality A ≡ B                              | Invoke the trusted normalizer; failure means Unproven                                                |
| AndIntro   | Derive P ∧ Q from P and Q                        | Check the structure of premises and conclusion                                                       |

`EvidenceRef` is not implemented in Stage 1 (evidence = proof functions/axiom libraries/library
proofs). Proof functions follow an independent path in Stage 1 (§4.6) and must not masquerade as
kernel evidence.

### 4.3 Kernel::check

Inputs:

```
check(signature, certificate, proposition, Γ) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `certificate` is a proof term; the `ProofStep` form is retained for external
lemmas/axiom libraries (§4.9).

Checking order (every failure returns `Unproven`, with no panic or ICE):

1. `certificate.signature_hash == signature.hash`; reject immediately on mismatch.
2. `certificate.proposition == proposition`; reject on mismatch.
3. `steps.len()` does not exceed the hard replay-step limit; otherwise `Unproven{BudgetExceeded}`.
4. Replay each step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the real Γ/evidence;
   - the result after applying `subst` is identical to `conclusion`;
   - the proposition of an `Assumption` step is in the real Γ;
   - `Eval`/`DefEq` rerun normalization in the kernel and do not read the producer’s conclusion;
   - `ModelCheck` evaluates the substituted model in the kernel and does not read the producer’s
     “sat”;
5. The final `conclusion == certificate.proposition`.
6. Return `Proved(checked)`; `checked` may be discarded in Stage 1 and cached in Stage 4.

`check` is a pure function: the same signature, certificate, proposition, and Γ return the same
result; it does not read the clock, read files, or call solvers. Budgets constrain only the
producer’s search; kernel replay has an independent step limit.

### 4.4 Counterexample Verification

`SMTResult::Sat { model }` is not sufficient to establish `Disproved`. The process is:

1. The producer supplies `sat + model`;
2. The kernel substitutes the model’s assignments into the proposition;
3. It normalizes and evaluates:
   - `false` ⇒ generate `Disproved(model)` (a counterexample may be attached);
   - `true`/evaluation failure/unbound symbols ⇒ `Unproven` (a counterexample must not be
     fabricated).

This eliminates the category of “translation distortion causing valid programs to be falsely
rejected,” a lesson from historical issue 561. Counterexample verification is a direct-decision
kernel rule and does not depend on the producer’s model explanation.

### 4.5 SMT Downgrade

- `unsat` is only a `ProducerHint` (for example, an SMT-LIB script or unsat core), not `Proved`.
- Before proof-producing adapters are available, arithmetic fragments use the kernel’s
  direct-decision rules (structural equivalence, constant folding, βδι reduction) and entries from
  registered proof libraries; SMT’s `unsat` must not independently trigger `Proved`.
- `sat` is verified through §4.4; failure to verify it yields `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; it must not be downgraded to an internal error.

**Behavior change**: programs that currently pass by relying on bare `unsat` will become `Unproven`
(E4023). This is a Class D behavior change requiring user approval, baseline regeneration in the
same commit, and item-by-item corpus classification. This is the cost of “trustworthiness,” not a
defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted and return `Bool`; they are not
proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is retained only as
**migration compatibility**:

- Legacy code/migration period: `Bool` proof functions are registered as known trust assumptions
  (interpreter/IR/code generation are in the trust surface), explicitly stated in
  RFCs/documentation;
- New code: proof functions return propositions rather than `Bool`, and the kernel checks the proof
  term; the interpreter is outside the trust base;
- Migration interface: `Bool` functions may be bridged to proof terms at the boundary using
  `decide`/reflection, but the bridge itself must be audited;
- No silent path where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in the `libraries` manifest with a content hash; certificates reference
  `(LibraryId, AxiomId)`;
- Builtin libraries (Int linear arithmetic, units, protocols) are ordinary `LibraryRef`s and must
  not hardcode trust roots;
- Environment axioms (file system/network/DB) are explicit “contracts with the world”; proofs are
  relative to the contracts; runtime monitoring/contract tests provide a fallback;
- More axioms mean a larger trust surface; keep the kernel small and split axiom libraries by domain
  so they are auditable and replaceable.

### 4.8 Trust-Base Inventory

Stage 1 trust base:

| Item                              | Trust status                   | Explanation                                                                                                                    |
| --------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------ |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                             |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel’s direct-decision rules                                                                                     |
| Construction of Γ/State           | Trusted                        | Comes from type checking; injections at boundaries require auditing                                                            |
| Proof-function interpreter        | **Known trust assumption**     | Removed in Stage 2                                                                                                             |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; it may be promoted after its implementation, translation, assumptions, and audits are verified |
| Backend/runtime                   | Outside the proof scope        | System-level work requires translation validation (a separate design)                                                          |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass of the form
`SMTResult::Unsat => Ok(())` is a failure; proof-function trust assumptions must be explicitly
recorded in documentation/code comments.

**Trust is relative**: “outside the TCB” does not mean “unreliable.” A producer can be promoted to
trusted if its implementation, the translation from program obligations to its logic, and its
assumptions are verified/audited and included in the TCB. The default is not to promote it because
verifying Z3 + the translation + quantification/floating-point/array/nonlinear assumptions costs far
more than checking certificates. This is a tradeoff in TCB size, not a rejection of SMT’s strength.
Code authors/generators, specification authors, and producers make three different claims: code vs.
specification, specification vs. intent, and producer vs. certificate. The kernel is responsible
only for the last category. Code authors/generators are the primary source of bugs, specification
authors are the source of intent deviations, and producers are the source of automation errors;
these are respectively blocked by verification, human confirmation, and kernel-checked certificates.
Saying a producer is `outside the TCB` does not mean symbolic reasoning itself is untrustworthy—if
its implementation, translation, and assumptions are verified, it can enter the TCB; the default
exclusion is a cost tradeoff.

### 4.9 Kernel Form Under Π/Σ

Complete Π/Σ changes the form of the kernel: it is no longer merely a “step replayer,” but a
**dependent type checker**.

- Proposition = type; proof = term; `Kernel::check(Γ, term, type, signature)` performs type checking
  (parameter order follows RFC-011c §5.8).
- `LogicSignature` is retained as an **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, environment contracts; not the entire type theory.
- `Certificate`/`ProofStep` are **transitional forms**: used for step replay of external
  lemmas/axiom libraries; proofs internal to Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic: encode propositions and proofs using dependent types, or use
  an independent judgment + proof term; either form is checked by the kernel.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; turn `Refined` into a predicate/refinement
  layer; reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

Decision: **do not add new keywords**. Specifications use only existing constructs; the three rules,
two general conventions, and review gate are in §5.1a.

### 5.1a Intuition and Rule Budget

**Intuition = rule compression + predictable composition + explainable errors.** This does not mean
“like natural language” or “write less”; it means that after learning a few rules, users can predict
previously unseen combinations.

The basic specification surface has only three rules and two general conventions:

| Category     | Contents                                                                                                                                                                                                                  | Syntax                                                                                               |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family; the body is a type expression; records and propositions are both type expressions, with `Type` unifying them                       | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function returning a proposition type                                                                                                                                                                        | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = parameter type; postcondition = return type                                                                                                                                                                | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Capitalized types, lowercase functions (the mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                                                  | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One way to write each concept; retain only the canonical form. Synonyms/aliases are marked `legacy`; anything unnecessary is deleted directly from the implementation rather than retained indefinitely for compatibility | The concrete list is defined by the P0.7 matrix in §10.2c                                            |

“ Necessary” includes only published contracts/ABIs, existing corpus migrations, and external
toolchains; everything else is deleted directly. Deletions are recorded as Class D/breaking changes,
and baselines are regenerated in the same commit.

There is otherwise no specification-specific syntax: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see D12 in §9.8); loop invariants
use refined variables; proofs are functions, not a separate proof language.

**Advanced rules are isolated** (business-specification authors need not remember them):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading; the compiler infers it, and the basic specification does
  not require it to be written by hand.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule was added? Which old rule was removed? Adding without removing = rejection.
2. Is it merely a local desugaring of existing rules? Introducing new semantics = not a syntax
   optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After a new user learns one page of rules + three examples, can they write a fourth domain? After
   being given 3–5 in-context examples, what is the syntax/semantics pass rate for AI?
5. Can an error message state the violated general rule + minimal counterexample + fix in one
   sentence?

**Known costs**:

- Every named specification takes two lines: proposition type + proof function; tooling sugar
  (snippet/formatter) may hide the boilerplate, but does not change the syntax.
- The body of `Type = { ... }` is a record or proposition depending on its contents; these are two
  forms of type expression, not two rules; a canonical format improves readability.
- Refined parameters repeat the value name (`PositiveFloat(dt)`); this is the general rule
  “refinement = type family applied to a value,” not a special case; library aliases/diagnostics can
  reduce the burden.

**Metrics**: time to first specification, accuracy in predicting the fourth domain, number of help
queries, error rate; AI syntax/semantics pass rate, tokens, and repair rounds. “Looks good” is not
acceptance.

### 5.2 Equivalence Kinds and Scope

| Kind                      | Specification                              | Automation                         |
| ------------------------- | ------------------------------------------ | ---------------------------------- |
| Observational equivalence | Same input, same output for pure functions | Symbolic execution/SMT/induction   |
| Trace equivalence         | Same/refined IO interaction sequences      | Session logic/coinduction; Stage 6 |
| Refinement                | impl behavior ⊆ spec behavior              | Relational Hoare; Stage 4          |
| Translation validation    | source ≡ IR ≡ machine                      | Compiler backend; system-level     |

Choose one of three scopes: universal / bounded (business domain) / property. Stage 4 begins with
**pure functions + bounded/structural induction**; universal equivalence is extended after induction
templates mature.

### 5.3 Business Templates

| Business              | Specification                                              | Type-Level Leverage                                   |
| --------------------- | ---------------------------------------------------------- | ----------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`    | Permutation group actions/quotient types; Money units |
| Discount/pricing      | `discount` is monotone and nonnegative; total is invariant | Refinements/intervals; units                          |
| Inventory             | Inventory ≥ 0; deductions do not exceed the amount         | Refinements/boundaries; DB transaction protocols      |
| Reconciliation        | Line-item sum = aggregate; order-independent               | Permutation invariants; Σ records                     |
| Permissions/protocols | Operation sequences conform to the protocol                | Resource/protocol types (Stage 6)                     |

### 5.4 Specification Cost

- Top-level specifications are indispensable: a reference implementation, pre/post, or properties;
  external parties may draft them, but people confirm them;
- Do not annotate every line of code; add only a small number of annotations at **loop
  invariants/call contracts/resource protocols**;
- Specification line count, automatic-proof ratio, and verification time are product metrics;
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logical formula.

### 5.5 Relationship to Translation Validation

The same L2 relational-specification surface can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement needs a trustworthy backend; translation validation moves the
backend out of the trust base (verifying compiler by compiler rather than proving all of LLVM). This
is the second use of L2 and a prerequisite for system-level design.

## 6. IO and Resources (Stage 6)

### 6.1 Resource Types

IO is not “flattening interactions into values.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` does more than “return String”: it declares the resource state, the next protocol
step, and the payload’s domain. A value is only a projection of one protocol step.

### 6.2 Resource Hoare

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // Frame: disjoint resources can be composed
```

- Linear/affine: `File` is `q=1`; it cannot be copied; `ref` is a shared resource;
- Protocol: `use-after-close`, `double-close`, and `read-after-close` are type errors;
- Σ/records: dependency/witness erasure for resource fields follows RFC-027 §14.

### 6.3 Environment Axioms and Monitoring

- File-system/network/DB semantics are outside the kernel and are registered as `libraries` axioms;
- The proof conclusion is “if the environment obeys the contract, the program trace satisfies the
  specification”;
- Environment assumptions that cannot be proved use runtime monitoring/contract tests as a fallback;
  proof and monitoring complement each other;
- Axioms must not be hidden in the compiler; every environment contract has a hash and is
  replaceable and auditable.

### 6.4 Concurrency

- `spawn`/`ref` require session types/dependent guarantees (rely-guarantee)/separation-logic
  extensions;
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; these come
  last in Stage 6;
- Begin with sequential execution, a single resource, and finite state; then add multi-resource
  frame rules; finally add concurrency.

§7 has been removed (no LLM/external generator framework is introduced); the numbering is retained
to avoid reference drift across documents.

## 8. Compiler Architecture and Stages

### 8.1 New Stages

RFC-039’s stage table is exhaustively enumerable. This design requires:

| Stage                   | Purpose                                                                         | Ownership           |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates in the kernel; produce Proved/Disproved/Unproven            | L2 semantics        |
| ProofExecution          | Execute proof functions (Stage 1); merge into the kernel in Stage 2             | L1/L2 orchestration |

Whether to add a `Stage` variant depends on the topology of `Stage::ALL`/`ProgramKind::stages()` and
the obligation ledger; manual wiring is forbidden (RFC-039 §stage contracts). Stage 1 may place
certificate checking after TypeCheck and before ProofExecution; Stage 2 enumerates it as a stage.

### 8.2 Obligation Ledger

- Audit the `TypeCheckResult` fields to determine whether certificates/obligations are cross-stage
  products or in-tree facts;
- Any new field must be synchronized with `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table; otherwise `check-obligations.py` fails;
- Stage 1 does not place certificates in `TypeCheckResult` (there are no cross-stage consumers);
  certificate checking is performed within the sema tree to avoid inflating the obligation ledger;
- Stage 4 caching/cross-module export is registered as an obligation then.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps;
- “Why does this branch not pass?” is navigable;
- Do not display tactic state;
- Diagnostics have the same source as E4018/E4023 rather than a separate system;
  diagnostics/obligations/proof status are compiler UX, not an LLM/external generator framework. CI
  accepts by sha; failures cannot be merged.

### 8.4 Caching and Incrementality

- Certificates are cached by `signature_hash` + proposition + Γ hash;
- This is done in Stage 4; Stage 1 only guarantees kernel checking and does not cache;
- Cache invalidation must be conspicuous; “approximately compatible” is forbidden.

## 9. RFC Revision Package

### 9.1 Principle: Primarily Modification, Secondarily Addition

- If a change can be made in place in an existing RFC, modify that RFC;
- Add an RFC only for a “new language surface/new semantic object”;
- Prefer **sub-RFCs** (027c/011c) for additions rather than opening a new top-level RFC;
- RFC revisions must provide rationale, counterexamples, and status; they must not use SPEC as their
  basis (RFC is upstream of SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Downgrade, Proof Functions

| Clause                         | Current state                                                                | Revision                                                                                                                                                   |
| ------------------------------ | ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check` input       | Three arguments (signature, certificate, proposition)                        | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` references only Γ variables                                                         |
| §4.2 `ProofStep.context`       | The certificate carries its own Γ, with no reconciliation against the real Γ | Delete the field; `GammaVar` must match an entry-point Γ; certificates do not provide assumptions                                                          |
| §4.1 `CheckVerdict`            | Risk of coexisting with the current `ProofResult`                            | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; a single failure-side algebra                                               |
| §8.1 Prohibit `Unsat ⇒ Proved` | Already written                                                              | Preserve; acceptance is in §8.7                                                                                                                            |
| §8.3 Proof-producing adapter   | Design                                                                       | Implement in Stage 2; in Stage 1, `unsat` is only a `ProducerHint`, and a missing certificate reports Unproven (B approved)                                |
| §4.3 Proof functions           | A kind of proof item                                                         | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is migration compatibility only, with the trust assumption explicitly registered |
| §8.4 Budget/replay             | Design                                                                       | The kernel replay-step hard limit is independent of the producer budget; exceeding it reports Unproven                                                     |
| §4.1 `SortSpace`               | Binary Proof/Data                                                            | Ternary Data/Proof/TypeLevel + space templates; report an error when unresolved                                                                            |
| §13/§14 Erasure/Σ              | Certificate/q=0/witness; per-family space                                    | Proof term/TypeLevel erasure; space templates + TypeLevel fields                                                                                           |

**Itemized list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: Option B approved by the user; the body of RFC-027 has been updated according to the
list; code proceeds under P4.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Clause               | Current state                                                          | Revision                                                                                                                                                                                                  |
| -------------------- | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numeric width        | `Int(w)` exists, but arithmetic/dispatch is width-insensitive          | The core recognizes only `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules are provided by the numeric-library signature/axioms; validation code requires explicit widening by default |
| Implicit conversion  | Assignment sites allow Int→Float; mixed arithmetic widens to Float(64) | Validation code forbids implicit conversion; explicit `widen`/`to_float`; narrowing must be checked                                                                                                       |
| Operator types       | Allowlist fast path + interface table                                  | Operator domain/codomain/overflow are written into axioms; the type checker uses axioms rather than hardcoding a widening table                                                                           |
| Path join            | `FlowSensitiveGamma` has no join                                       | RFC-027 §12 adds join/disjunctive refinement; or the criteria for path split                                                                                                                              |
| Unknown types        | `TypeRef("?")` fallback                                                | Unknown types in validation code produce an error/Unproven; boundaries (FFI/reflection) define contracts                                                                                                  |
| Units/quotient types | None                                                                   | L4 domain libraries, outside the RFC-011 core; the type layer provides tags/dimension parameters                                                                                                          |

**Note**: the A/B choice for numeric policy (strict nominal vs. an explicit widening lattice) is a
Class D decision requiring user approval; conduct a type-leak audit first to produce red-state data.

### 9.4 RFC-039: Stages, Obligations, Architecture

| Clause                 | Current state                      | Revision                                                                                                                                    |
| ---------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage table            | 12 stages; no certificate checking | Add candidates `VerificationElaboration`/`CertificateCheck`; or explicitly locate certificate checking within TypeCheck                     |
| Obligation ledger      | `TypeCheckResult` field audit      | If certificates/obligations cross stages, register `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep Stage 1 in-tree where possible |
| LSP capability routing | Existing semantic index            | Add a read surface for obligations/counterexamples/failed certificate steps; use registration-consumption tests                             |
| ProgramKind/Stage::ALL | Exhaustive enumeration             | New stages must add variants and update topology/skip reasons; manual wiring is forbidden                                                   |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Clause          | Current state                          | Revision                                                                            |
| --------------- | -------------------------------------- | ----------------------------------------------------------------------------------- |
| Ownership model | Move/Dup/borrow tokens, SMT back-edges | Add resource logic/protocol types (Stage 6); ownership becomes a resource predicate |
| IO/FFI          | No resource protocols                  | Handles/protocols/environment axioms; `unsafe` boundary contracts                   |
| Concurrency     | spawn/ref high-level semantics         | Session types/dependent guarantees; last in Stage 6                                 |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add adversarial tests for certificates/kernels, mutation testing, and the test shape for
  coverage certificates to the test specification;
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses the `UnprovenReason::BeyondKernel` message and does not add a
  code-table entry;
- If a new code is needed: synchronize `locales/zh.json`/`locales/en.json` and the generator; this
  is outside the scope of this design.

### 9.7 Sub-RFC-027c: L2 Relational Specifications

**Why it is needed**: L2 needs new **semantic objects** (inter-program relations/proof obligations),
but **does not need new keywords**; the surface uses existing `Type` families/refinements/proof
functions and must not be inserted into RFC-027’s “compile-time predicates” body; the sub-RFC keeps
RFC-027’s contract stable.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords);
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation);
- Universal vs. bounded vs. property;
- Interfaces with State/Hoare/the certificate kernel;
- Relationship to translation validation/backends (interfaces only; no backend implementation).

**Decision**: the user selected B (modification + sub-RFC-027c). **Alternative A** (adding a chapter
to RFC-027) was discussed and rejected.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                        | Options                                                             | Recommendation                                                                         | User decision required?       |
| --- | ----------------------------------------------- | ------------------------------------------------------------------- | -------------------------------------------------------------------------------------- | ----------------------------- |
| D1  | Should `Kernel::check` receive Γ?               | Receive/not receive                                                 | Receive                                                                                | Yes (RFC semantic revision)   |
| D2  | Numeric-width policy (P1/numeric library)       | A strict nominal/B explicit lattice/C status quo                    | A (validation code) + B library; the core provides only type constructors              | Yes (P1; does not block A-01) |
| D3  | Path join                                       | Disjunctive join/path split                                         | Disjunctive join by default, path split as fallback                                    | Yes (design choice)           |
| D4  | Proof-function trust in Stage 1                 | Bool execution/must be a proof term                                 | Migration-period Bool compatibility + explicit registration; new code uses proof terms | Yes (trust assumption)        |
| D5  | L2 carrier                                      | 027c/merge into 027                                                 | **Decided: B (027c)**                                                                  | Decided                       |
| D6  | Top-level specification form                    | Endpoint equations/argument + return refinements/both               | Endpoint equations + postcondition refinements first                                   | Yes (semantic choice)         |
| D7  | SMT downgrade                                   | Immediate downgrade/wait for adapter                                | Measure first, then downgrade                                                          | Yes (Class D)                 |
| D8  | Cross-stage certificates/caching                | Stage 1 in-tree/directly cross-stage                                | In-tree in Stage 1, cached in Stage 4                                                  | No (engineering)              |
| D9  | Π/Σ core carrier                                | 011c/040/merge into 011                                             | **Decided: A (011c)**                                                                  | Decided                       |
| D10 | Order of Π/Σ and the verification layer         | Core first/parallel prototype/later migration                       | **Decided: parallel (A/B/C)**                                                          | Decided                       |
| D11 | SMT trust strategy                              | Small kernel + certificates/verified solver + translation/hybrid    | A small kernel + certificates by default; B/C later                                    | Yes (TCB tradeoff)            |
| D12 | Whether the specification surface adds keywords | Add theorem/requires/ensures/Prop/by / use only existing constructs | **Decided: do not add keywords** (Type families/refinements/proof functions)           | Decided                       |

**Boundary of D2**: the Π/Σ core treats only `Int(w)`/`Float(w)` as distinct type constructors and
provides reducible `Nat`/`Int` and `add`/`mul` terms to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules are provided by the numeric library’s
`LibraryRef`/axioms; the core does not implement an arithmetic decision procedure. D2 belongs to P1
type precision and does not block A-01.

### 9.9 Sub-RFC-011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011’s existing “generics/value
dependence” body; merging it would make 011 difficult to read and review.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activation of `DepFn`; reuse of Σ
  records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                          | Assessment                                                                                                                   |
| ------ | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| A      | Revise RFC-011 + add sub-RFC-011c | Recommended; follows the same logic as 027c; 011 retains the generics/value-dependence body, while 011c carries the Π/Σ core |
| B      | Add a new top-level RFC-040       | Clean but introduces a new top-level RFC and overlaps with 011’s authority                                                   |
| C      | Merge everything into RFC-011     | Overloads 011 and makes review difficult                                                                                     |

**Decision**: A (011c). As with 027c, 011 retains the generics/value-dependence body, while 011c
carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: each item is one declarative sentence; mark it complete when done; numbers are used for
commits/issues; design rationale is in §1–§9 and stage details are in §10.1–§10.10. Completion =
deliverables + corresponding tests/documentation + passing gates; acceptance details are not
repeated here. Progress: 22/63 (P0-00 through P0-03, A-01 through A-10, B-01 through B-05, M1, M2,
and M3 are complete).

#### P0 Contract and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The scope of the D1–D12 tradeoffs is in §9.8.

#### A Π/Σ Core (P0.5/P0.6)

- [x] A-01 Define the core Term/Type/Context/Proof representations.
- [x] A-02 Implement Π/Σ/universes/cumulativity checking.
- [x] A-03 Implement defeq (βδι/η/recursive children).
- [x] A-04 Implement bidirectional elaboration/metavariables/implicit arguments.
- [x] A-05 Connect the `DepFn`/`MonoType`/HM migration interfaces.
- [x] A-06 Build the Π/Σ core tests and corpus.
- [x] A-07 Implement inductive families/recursive children/pattern matching.
- [x] A-08 Implement proof terms/`space`/erasure.
- [x] A-09 Move termination/positivity/universe checking into the kernel.
- [x] A-10 Run adversarial/mutation tests.

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [x] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [x] B-02 Implement record patterns and exhaustiveness.
- [x] B-03 Incorporate GAT/conditional types/type families/Σ into 011c.
- [x] B-04 Delete unnecessary legacy aliases.
  - The remaining C5/C7/C8/C11 are semantic migrations rather than aliases; tracking is in #632;
    functionality takes priority, with migration by stage.
- [x] B-05 Establish a canonical format and example corpus.

#### Milestone M3

- [x] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [ ] C-01 Run an obligation-generation/kernel-skeleton prototype on the existing subset.
- [ ] C-02 Validate specifications using the three rules in the prototype.
- [ ] C-03 Build red-state type-leak test cases.
- [ ] C-04 Build a prototype diagnostics/proof-status interface.

#### P1 Type Precision

- [ ] P1-01 Fix numeric widths and operator result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path-join/disjunction support.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type test cases and make them red before green.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interface.
- [ ] P2-02 Connect proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Connect LogicSignature axioms/libraries.
- [ ] P2-04 Connect Γ/Assumption/ModelCheck.
- [ ] P2-05 Downgrade SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forgery/tampering/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.

#### P3 Path State

- [ ] P3-01 Connect the three State projections.
- [ ] P3-02 Add branch joins/disjunctions.
- [ ] P3-03 Connect loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classification checks on the corpus.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface.
- [ ] P4-02 Write the reference/optimized implementations.
- [ ] P4-03 Check pure functions/bounded cases/structural induction.
- [ ] P4-04 Pass one business-equivalence theorem.
- [ ] P4-05 Measure specification line count/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice runs on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare/frame rules.
- [ ] P6-03 Build environment axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource → multi-resource → concurrency tests.
- [ ] P6-05 Build rejection cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a systems-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build a canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof status.
- [ ] X-03 Build the example corpus and toolchain examples.
- [ ] X-04 Connect CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review the rule budget after every stage.

### 10.1 Stage Summary

| Stage                                           | Tasks                                                                                                                                        | Dependencies  | Acceptance                                                                                                                                  | Risks                  |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| P0 Contract and Measurement                     | Finalize this document; type-leak audit red-state cases; RFC-027c/011c revision drafts                                                       | —             | Decision table D1–D12 has conclusions; audit has a failure list/classification                                                              | Decision delays        |
| P0.5 Π/Σ Core Skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interfaces                                                         | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus migration classification                                            | Largest work unit      |
| P0.6 Inductive Families/Proof Terms/Termination | Inductive families/recursive children/proof terms/termination/positivity/erasure                                                             | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                          | Research-grade         |
| P1 Type Precision (on the Π/Σ core)             | Numeric width/implicit conversion/path join/unknown; red → green; baselines                                                                  | P0.5, D2/D3   | Red-state cases turn green; valid programs have zero regressions (or item-by-item Class D decisions); numeric width uses the library policy | Destructive            |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom libraries; SMT downgrade; adversarial tests | P0.5/P0.6, P1 | Proof terms type-check; forgeries/unregistered axioms are rejected; no bypass to Proved                                                     | Larger trust surface   |
| P3 Path State                                   | State/join; branch disjunctions; loop-invariant interface; connection to P1/P2                                                               | P1, P2        | Refinements survive after `if`; loop invariants are checkable; corpus has zero drift or classifications                                     | State explosion        |
| P4 L2 Slice                                     | Type families/refinements/proof functions; ref/opt; pure functions + bounded/structural induction; certificate kernel; metrics               | P2, P3        | One business-equivalence theorem passes; specification line count/automatic-proof rate/verification time are measured                       | Specification cost     |
| P6 IO/Resources                                 | Resource types/protocols/frames/environment axioms; sequential single-resource → multi-resource → concurrency                                | P2, P3        | Type errors such as use-after-close; environment contracts are auditable                                                                    | Concurrency is hardest |
| P7 Domain Libraries                             | Business (Money/permutations)/systems (resources)/simulation (tensors/units/conservation)                                                    | P4, P6        | One vertical slice per domain; metrics                                                                                                      | Scope creep            |

### 10.1a Parallel Tracks (Decided)

D10 selects parallel execution. Three tracks:

| Track                                                         | Contents                                                                                           | Start/End | Merge point                               |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- | --------- | ----------------------------------------- |
| A Π/Σ Core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                     | P0 →      | M2 core MVP                               |
| B Specification–Implementation Reconciliation/Basic Usability | Make generic constraints/record patterns usable; incorporate GAT/conditional types/type families/Σ | P0 →      | M1 boundaries; M3 basic usability         |
| C Verification-Layer Prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype on the existing subset         | P0 →      | Move to the core after M2/M3; M4 L2 slice |

Merge points:

- M1: the scope of the D1–D12 tradeoffs is in §9.8; D2 belongs to the P1 numeric-library strategy;
- M2: the Π/Σ core MVP (Π/Σ/defeq/elaboration) is available, and track C moves to the core;
- M3: basic usability (generic constraints/record patterns) passes; A/B are aligned;
- M4: the kernel + L2 slice runs on the core.

The tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring
“spec-only features” into a merge.

P5 has been removed (no LLM/external generator framework is introduced); the P6/P7 numbering is
retained.

### 10.2 P0: Contract and Measurement

Deliverables:

- This document (design outline) finalized;
- RFC-027 revision list (Γ input, SMT landing criteria, proof-function trust);
- RFC-011/010/SPEC revision drafts (numeric/path/unknown);
- RFC-011c draft (Π/Σ core);
- RFC-039 stage/obligation revision draft;
- Conclusions for decision table D1–D12.

Not included: production-code changes; only temporary patches/measurements in scratch batch trees.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ type representation and checking; activate `DepFn`; `MonoType`/HM migration interfaces;
2. Universes/cumulativity/`space`/proof irrelevance;
3. Definitional equality (βδι/η/recursive children); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit arguments/error messages;
5. Tests: dependent functions/pairs, universes, defeq; classify existing-corpus migrations.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; no existing-corpus breakage (or item-by-item decisions).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursive children/pattern matching (Vec/Eq/Fin/List);
2. Proof terms/`space`/proof irrelevance/erasure;
3. Move termination/positivity/universe checking into the kernel;
4. Interfaces with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursive children work end to end; proof terms are checked;
termination/positivity/erasure criteria; adversarial tests.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every feature in the type-system spec × specification section × implementation
   location × test × target stage;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps;
3. Record patterns: parser/checker/exhaustiveness; make them work from zero;
4. GAT/conditional types/type families/Σ: incorporate them into 011c; explicitly defer/delete
   anything that cannot be incorporated;
5. Rules: 011c must not add spec-only features; every feature must have an implementation/acceptance
   plan.
6. Canonical/legacy/deletion: choose the canonical form for every synonym/alias; delete unnecessary
   legacy forms directly; record deletions as Class D.

Acceptance: the matrix is complete; generic constraints/record patterns work end to end;
GAT/conditional types/type families/Σ have a destination; there are no spec-only features.

### 10.3 P1: Type Precision (on the Π/Σ Core)

Work on the Π/Σ core’s defeq/elaboration; no longer assume the old HM/MonoType representation.

Tasks:

1. Numeric width: `Int32+Int64` in both orders, `Int32*Int32`, `Mod`, `Float32+Float64`, and
   `Int+Float`; make them red before green;
2. Implicit conversion: Int→Float at assignment sites; explicit `widen`/`narrow`;
3. Path join: `y = if x > 0 { x } else { -x }` followed by `y >= 0`; disjunctive join or path split;
4. Unknown: `TypeRef("?")` produces an error/Unproven in validation code; FFI contracts;
5. Nominal: mixing `UserId`/`OrderId`, `Int`/`Count`.

Acceptance: every red-state case is red before green; valid programs have zero regressions
(item-by-item Class D decisions); corpus/IR baselines are regenerated in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. Kernel = dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` as the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environment contracts);
3. Retain `Certificate`/`ProofStep` as a transition for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/forged Γ/bad
   models/exceeded budgets; removing the kernel must cause failures.

Acceptance: proof terms type-check; forgeries/unregistered axioms are rejected; no bypass to
`Proved`; SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 updated; Class D behavior
changes receive approval.

### 10.5 P3: Path State

Tasks:

1. A unified view of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunctions; kill/barrier rules;
3. Loop-invariant interface (supplied by people/tools; the compiler does not guess);
4. Connections to Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements survive after a join; loop invariants are checkable; unknown is not treated
as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimal specification surface (Type families/refinements/proof functions; no new keywords);
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure functions/bounded cases/structural induction;
4. Proof-term/certificate kernel checking;
5. Metrics: specification line count/automatic-proof ratio/verification time.

Acceptance: one business-equivalence theorem passes; failures produce counterexample/obligation
diagnostics; nothing is silently accepted.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare/frame rules;
3. Environment axiom libraries/runtime monitoring;
4. Sequential single-resource → multi-resource → concurrency.

Acceptance: types/proofs reject use-after-close/double-close/protocol-order violations; environment
contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- Systems: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Each domain gets only one vertical slice; “full domain library” is not stage acceptance.

### 10.10 Do Not Do This Now

- Lean’s mathematical library/tactic ecosystem/full mathlib (do not build a general theorem prover);
- Complete IO/concurrency Hoare (Stage 6);
- Core implementations for groups/quotient types/units/physics/simulation (only touch these while
  building domain-library slices);
- Native backend/translation validation (a separate system-level effort);
- Mathematical formalization not required for program verification.
- No LLM/external generator framework is introduced; code/specifications/proofs generated by LLMs or
  tools are merely external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel Soundness

| Test                                                             | Expected                              |
| ---------------------------------------------------------------- | ------------------------------------- |
| Tamper with a certificate step’s conclusion                      | Unproven                              |
| Proof term’s type does not match                                 | Unproven                              |
| Unregistered axiom/library entry                                 | Unproven                              |
| Replace signature_hash                                           | Unproven                              |
| Unregistered rule                                                | Unproven                              |
| Certificate carries a forged Γ / Assumption is not in the real Γ | Unproven                              |
| Sat model does not satisfy the negated proposition               | Unproven (must not be Disproved)      |
| Exceed the replay-step limit                                     | Unproven                              |
| Valid certificate                                                | Proved, and `checked` is reproducible |

Adversarial tests must include “red before green” evidence; removing the kernel must cause failure
(mutation testing).

### 11.2 Type Precision

- Numeric: both operand orders, widths, mixed types, `Mod`, `Float32/Float64`;
- Path: disjunctions/refinements after a join;
- Unknown: rejected by validation code;
- Nominal: mixed types are rejected/require explicit conversion.

### 11.3 End to End

- A business-equivalence theorem (P4) passes;
- Specification line count/automatic-proof ratio/verification time/false-positive rate are measured;
- Failure diagnostics are actionable.

### 11.4 Gates

When changing code:

```
cargo fmt
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast
python scripts/ci/check-test-channel.py
python scripts/ci/check-obligations.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-truth.py
python scripts/ci/check-docs-refs.py
```

When changing documentation:

```
cd docs
pnpm docs:build
pnpm lint:md
pnpm format:md:check
```

When changing an RFC, also run:

```
python scripts/rfc/check_tracking.py
```

### 11.5 Baselines and Behavior Changes

- P1/P2 behavior changes (width rejection, SMT-only becoming Unproven) are Class D: user approval +
  baseline regeneration in the same commit + manual review of the diff;
- Corpus/IR snapshots must not be changed merely because they “turned red”; classify first, then
  change them;
- Do not delete tests to make them green; test retirement requires the three gates
  (contract/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Explanation                                                                                 | Mitigation                                                                                        |
| -------------------------------------- | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence for arbitrary programs cannot be automatic                            | Restrict fragments/bounded cases/properties; report Unproven rather than deciding randomly        |
| Specification bottleneck               | Formalizing business intent is costly; an incorrect specification yields an incorrect proof | External drafting + human confirmation; reference implementations lower the threshold             |
| Trust chain                            | The kernel is trusted, but interpreters/backends/environments are outside the proof         | Register explicitly in Stage 1; use proof terms in Stage 2; system-level translation validation   |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade     | Stage P0.5/P0.6; begin with Π/Σ/defeq/elaboration; defer inductive families/proof terms           |
| Performance                            | Certificate generation/replay/caching may slow compilation                                  | Budgets/incrementality/caching; begin with small fragments                                        |
| Incorrect external proof generation    | External proofs are outside the TCB by default                                              | Kernel rejection; diagnostic repairs; no silent acceptance                                        |
| Incorrect axioms                       | Incorrect axioms make proofs meaningless                                                    | manifest/hash/audit; small kernel; split axioms by domain                                         |
| Scope creep                            | Business/systems/simulation/groups/units are all desired                                    | One core, multiple libraries; one vertical slice per stage                                        |
| Specification–implementation inversion | Specifications run ahead, while basic features are unavailable                              | Comparison matrix in §10.2c; parallel basic-usability track; 011c must not add spec-only features |
| RFC process                            | Reviewing/revising/adding RFCs is costly                                                    | Start with 027c/011c; prioritize modifications                                                    |

### 12.2 Open Questions

1. Should the top-level specification begin with `impl ≡ ref` or pre/post? (D6)
2. What form and level of trust should a bounded-validation “coverage certificate” have?
3. How is the size of disjunctions at path joins controlled (pruning/abstraction)?
4. How do typed proof items coexist with the current `Bool` proof functions?
5. Who maintains the resource/IO environment axioms, and how are they versioned?
6. When and through what interface do groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module export (Stage 4)?
9. Is the Π/Σ core carried by 011c or 040? (D9)
10. What is the stage order of the Π/Σ core and verification layer: core first/parallel
    prototype/later migration? (D10)
11. What is the SMT trust strategy: small kernel + certificates / verified solver + translation into
    the TCB / hybrid? (D11)

### 12.3 Unverified Claims

- The existing behaviors cited in this document (width merging, path joins, `TypeRef("?")`, trusting
  bare SMT results, proof-function execution) all come from repository searches/readings; P0’s audit
  must reproduce them on a frozen revision and must not treat this document as an empirical
  conclusion.
- The line/section numbers of RFC clauses are based on the current `dev` body; recheck them before
  revising.
- Performance/coverage figures have not been measured before P4 and must not be hard-coded as
  targets.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                        |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | Path condition + refinement + resource assertion at a program point                                                                                            |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                    |
| Spec               | pre/post, endpoint equations, invariants (expressed with Type families/refinements)                                                                            |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                        |
| Producer           | A component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply an unreliable implementation |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                        |
| CheckedCertificate | A certificate verified by the kernel                                                                                                                           |
| VC                 | Verification condition                                                                                                                                         |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                   |
| Γ/Ω/Ρ              | Path condition/refinement map/resource assertion                                                                                                               |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                       |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                  |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                            |
| Proof term         | Inhabitant of a proposition; Curry-Howard                                                                                                                      |
| elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                        |
| defeq              | Definitional equality after βδι/η/recursive-child reduction                                                                                                    |
| Universe           | Type_n (internal levels); prevents Girard’s paradox; propositions and data share universes, distinguished by the `space` reading                               |
| Erasure            | Proofs/compile-time items do not enter the runtime                                                                                                             |

Code/specifications/proofs written by LLMs/tools/people are external inputs, not compiler
components; the compiler provides only acceptance and diagnostics.

### 13.2 Example: Shopping-Cart Total

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }
total_opt: (cart: Cart) -> Money = { ... }

TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

Acceptance points: same currency; nonnegative; discount range; equivalence before/after
optimization; proof-term/certificate kernel checking.

> It has been decided not to add new keywords: specifications use `Type` families + proof functions;
> the current syntax is defined by RFC-027 §4.3.

### 13.3 Document Map

| Document                                                                                                        | Purpose                                |
| --------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Proof pipeline/kernel/Σ/termination    |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings/value dependence/Σ |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax/universes          |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four layers/stages/obligations         |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Ownership/borrowing proofs             |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Testing/gates                          |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | Type-system specification              |
| [01-architecture](../architecture/01-architecture.md)                                                           | Layers/stages/obligations              |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-correction routing   |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                   |
| [coding-rules](../coding-rules.md)                                                                              | Code rules                             |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                    |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinements), `layers/equivalence.rs` (equality), `judgement.rs` (decision points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (stages), `src/driver/obligations.rs`
(obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category           | Files/Directories                                                                     | Changes                                                                           |
| ------------------ | ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Π/Σ core           | Type representation/checker/elaboration                                               | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration |
| Kernel             | `src/frontend/core/sema/kernel/`                                                      | Add: signature/certificate/check/rules/tests/README                               |
| Proof types        | `src/frontend/core/sema/proof/`                                                       | CheckVerdict; certificate/proposition types; Γ input                              |
| Refinement layer   | `src/frontend/core/sema/layers/predicate.rs`                                          | Integrate the kernel; downgrade SMT; ModelCheck                                   |
| Path state         | `assumptions.rs`, `checker/refinement.rs`                                             | Join; State view; loop invariants                                                 |
| Basic usability    | parser/checker/pattern matching                                                       | Generic constraints end to end; record patterns; exhaustiveness                   |
| Numeric precision  | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs` | Nominal widths; explicit widening; operator axioms                                |
| Unknown types      | `types.rs`, `checker/interface.rs`, IR/lower                                          | Tighten `TypeRef("?")`; FFI contracts                                             |
| L2                 | Syntax/frontend/checker                                                               | Type families/refinements/proof functions; vertical slice                         |
| Diagnostics        | `codes/e4xxx.rs`, `locales/*`                                                         | Reuse E4018/E4023; add if necessary                                               |
| Stages/obligations | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                           | Register new stages/obligations                                                   |
| Tests              | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                           | Adversarial/mutation/end-to-end                                                   |
| Baselines          | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                  | Regenerate Class D changes in the same commit                                     |
| Documentation      | RFC-027/011/010/039, SPEC, this design                                                | Revise/add 027c/011c                                                              |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work units remain outside its scope:

- Complete IO/concurrency/ownership Hoare logic;
- Native backend/translation validation/system level;
- Group/quotient/unit/physics/simulation domain libraries;
- Lean’s mathematical library/tactic ecosystem (do not build a general theorem prover).

---

## 14. Conclusion

The core of this design can be expressed in one sentence: **Programs are state transitions, types
are path-sensitive state predicates, specifications are relations, certificates are checked by a
small kernel, SMT/proof search is outside the TCB by default, conclusions require certificates, and
verified producers can be promoted.** Using complete Π/Σ as its language foundation, it combines
types/proofs/program logic/ownership/automation into an auditable acceptance compiler. It is not a
Lean clone; its differentiation lies in program logic and acceptance engineering.

Priority: **Π/Σ core first, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** In engineering terms, follow the parallel
tracks: A Π/Σ core, B specification–implementation reconciliation/basic usability, and C
verification-layer prototype; land the M1 boundaries first to avoid “specification promises >
implementation availability.” No stage should use “a stronger design” as its selling point;
acceptance is based on “certificates pass through the kernel, diagnostics enable repair, and types
do not leak.”

This document is a design outline; RFC revisions use Section 9 as the checklist, and implementation
uses Section 10 as the roadmap. The next step is the Π/Σ core (starting with A-01 in §10.0 and
RFC-011c).
