---
title:
  'Verification Core Design Outline: Π/Σ, Path-Sensitive Hoare, Certificate Kernel, and Program
  Equivalence'
description:
  'Acceptance compiler: Π/Σ core, state model, certificate kernel, program-equivalence
  specifications, and implementation roadmap'
---

# Verification Core Design Outline

> This is a design outline, not the text of an RFC or a task ledger. Semantic decisions are governed
> by revised RFCs; task contracts are governed by issues / AgentTeams.
>
> Authority chain: RFC (sets the foundation) → SPEC / design documents. This document proposes
> revisions to RFC-027, RFC-011, RFC-010, and RFC-039, with new surfaces carried by sub-RFCs
> 027c/011c, and presents an implementation roadmap. See Section 9 for the revision list and Section
> 10 for the implementation roadmap.

## 0. Summary

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates programs into
path-sensitive state transitions, automatically generates proof obligations, and hands those
obligations to producers outside the TCB (symbolic execution, SMT, proof search) to find
certificates, which a small `Kernel::check` then replays step by step. Specifications are relations
among states: `pre/post`, `impl ≡ ref`, and `invariant`. Ownership, IO, units, and group actions are
domain libraries over the same set of state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination, and
erasure. The verification layer (path-sensitive Hoare logic, the certificate kernel, and program
equivalence) is built on this core. It is not a Lean clone: its differentiators are program logic
and acceptance engineering, not the core calculus, although the core calculus is a necessary
prerequisite. It addresses five concrete problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications or proof
   terms;
1. The trust root of proofs is SMT’s `unsat`, rather than certificates;
2. The type system loses information in four places: numeric width, implicit conversions, path
   joins, and unknown types;
3. There is only single-program refinement, with no equivalence between programs;
4. There is no structured acceptance-diagnostic and repair loop.

Success criteria: a business theorem of the form `impl ≡ ref` is proved, under a given specification
and axioms, by a certificate checked by the kernel; SMT or proof-search conclusions do not
constitute `Proved`; type-system holes have red-state test cases and classifications; and
diagnostics can guide external repairs.

## 1. Problems

### 1.1 The acceptance gap in automatically generated code

The cost of code generation is decreasing, while the cost of acceptance is increasing. Testing is
probabilistic: it can show only that “this set of inputs did not trigger an error,” not that “all
inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but cannot
rule out business semantics, units, numeric boundaries, or information loss after path joins.

The typical defects in automatically generated code are not problems with “syntax/method names,” but
four kinds of information-loss points:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and an
  operator’s result type varies with operand position;
- Path insensitivity: refinements within branches are lost after a join, leaving only the declared
  type after an `if`;
- Unknown/dynamic behavior: an IR result type falls back to `TypeRef("?")`, and FFI returns opaque
  handles;
- Proof trust: SMT’s `unsat` is treated directly as `Proved`, with no certificate and no kernel.

These are not abstract complaints that “the types are not strong enough,” but concrete
inconsistencies that can be identified in the repository.

### 1.2 The four information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` directly returns the **left operand’s** type for `Int(_) + Int(_)`; it does
  the same for `Float(_) + Float(_)`.
- The builtin scalar matching in the operator interface compares by “variant” and is
  width-insensitive; `Int(32)` and `Int(64)` are treated as the same kind at dispatch.
- The `unify` operation in `TypeConstraintSolver` in turn requires `n1 == n2` for `Int(n1)` and
  `Int(n2)`.
- The consequence of these three inconsistent criteria is that `Int32 + Int64` is accepted and its
  result type may be `Int32`; `Int64 + Int32` may be `Int64`; and `a + b` may have a different type
  from `b + a`. Mixed `Int + Float` always returns `Float(64)`, losing `Float32`. Assignment sites
  also permit implicit widening from `Int → Float`.

This is direct evidence that “two kinds of int are not one kind” and that “`+-` changes.” It is not
a style issue; the type domain is broader than the business domain.

#### 1.2.2 Refinements are lost at path joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within branches are removed by depth at `exit_scope`; the post-join state has no representation for
“disjunction.” Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path
```

Path sensitivity exists only within an individual branch and does not survive a join. This is a
common source of automatically generated code that “looks correct but gets the boundary wrong.”

#### 1.2.3 Unknown-type fallback

When `TypeCheckResult` cannot determine a call’s result type, the IR side explicitly falls back to
the unknown type `TypeRef("?")`. This is not the source language’s `Any`, but it is the compiler’s
internal “any hole”: once the IR or backend receives an unknown type, it can only handle it
conservatively or dynamically.

FFI’s `ExternRef`/`LibraryRef` are opaque handles, with no current contract, ownership, or lifetime
proof. If reflection (RFC-033 draft) is adopted, it will open another dynamic surface.

#### 1.2.4 Proof trust

- The failure algebra has only `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `try_implication` in `layers/predicate.rs` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time as `Bool` (`proof_execution.rs`), rather than being
  proof terms replayed by the kernel.
- RFC-027’s contract is “producer submits proof/certificate → kernel replays it → verdict is
  returned.”

#### 1.2.5 Specifications and implementations are inverted

Specifications already exist for GATs (§6.2), conditional types (§8.1), type families (§8.2), and
dependent record Σ (§8.3); however, foundational usability has not been aligned:

- Record patterns have no production implementation in `src/` (`Pattern::Record`/record pattern has
  zero hits); record destructuring in specifications/examples cannot be promised as an available
  feature.
- Generic constraints (`T: Add`) have corpora/tests, but coverage is incomplete (cross-module
  constraints, record fields, nested constraints, etc.; #511/#519 document historical boundaries).
- The result is that the specifications promise more type-system features than users can actually
  use. This is a credibility problem, not something as mild as “the documentation is ahead of the
  implementation.”

The Π/Σ core must absorb GATs, conditional types, type families, and Σ, but it must proceed
bottom-up: first make generic constraints and record patterns usable, then add GATs, conditionals,
type families, and complete Π/Σ. 011c must no longer specify “spec-only” features; every feature
must have an implementation/acceptance plan (see the comparison matrix in §10.2c).

### 1.3 Coverage and gaps in existing RFCs

| RFC                                                                                                             | Covered                                                                                         | Gaps required by this design                                                                                    |
| --------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdict, certificate/kernel design, SMT outside the TCB by default, Σ, termination | Kernel not implemented; `check` does not accept Γ; no inter-program equivalence; proof-function trust undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier reading `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ        | No complete Π/Σ/inductive families/proof terms; no numeric/path/unknown-precision policy                        |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                            | Surface for expressing numeric nominal types, units, and quotient types                                         |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, phase contracts, obligation ledger                                            | Placement of verification phase/certificate obligations/L2 specification elaboration                            |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                                | Resource logic/IO protocols/environment axioms                                                                  |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                         | Adversarial test forms for certificates/the kernel                                                              |

Conclusion: the existing RFCs are sufficient to carry the skeleton of a “proof pipeline,” but not a
complete design combining “path-sensitive Hoare logic + program equivalence + type precision.” The
approach should be **primarily modification, with additions as a supplement**: rewrite RFC-027’s
kernel/Γ/SMT-degradation/proof-function trust; rewrite RFC-011/010/SPEC for numeric, path, and
unknown precision; rewrite RFC-039 for phases and obligations; carry L2 relational specifications in
sub-RFC 027c; and carry the complete Π/Σ core in sub-RFC 011c (see §9.9).

### 1.4 Design goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/pairs/inductive families/proof
   terms/universes/defeq/elaboration/termination/erasure; it is the language foundation for the
   verification layer.
1. The kernel is the only exit point for `Proved`; SMT/proof search produces only candidate
   certificates or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins preserve
   disjunction information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence is
   writable and checkable.
4. Type precision is sufficient to support those specifications: numeric, nominal, path, and unknown
   information are all preserved.
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification/implementation consistency: every spec feature of the type system has an
   implementation/acceptance plan; there are no spec-only features.

**Non-goals (this stage)**

- Complete Hoare logic for IO/concurrency/ownership (start with pure, sequential, single-resource
  programs);
- Native backend/translation validation (to be designed separately at the system level);
- Group/quotient-type/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works);
- Lean’s mathematical library/tactic ecosystem/full mathlib; this is not a general theorem prover;
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by LLMs
  or tools are merely external inputs.

The Π/Σ core is a necessary investment, but “stronger” is not the goal; the goal is program
acceptance.

## 2. Core Model

### 2.0 Dependent Type Core (Π/Σ): Language Foundation

The verification layer is not built in the air: it needs a language core capable of expressing
“propositions/proofs dependent on values.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Contents                                                                               | Relationship to existing code                                                      |
| ---------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| Π type                 | `(x: A) -> B(x)`; dependent functions; application; βη                                 | `DepFn` is a dormant seed; `Fn` cannot return a dependent type                     |
| Σ type                 | `(x: A, B(x))`; dependent pairs; projections; Σ records                                | Reuse `record_model`/Σ records; extend `Struct`                                    |
| Inductive family       | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursive functions/pattern matching       | `Enum`/`Struct` are ADT subsets; inductive families/recursive functions are needed |
| Universe               | `Type_n` (internal level); cumulativity; proof irrelevance                             | `UniverseLevel` is a seed; complete checking is needed                             |
| Definitional equality  | βδι, η, recursive-function computation; normalization/convertibility                   | `defeq`/`normalize` are seeds; complete type-level support is needed               |
| Proof term             | Proposition=type; proof=inhabitant; erasure                                            | RFC-027’s `Certificate` is transitional; target=proof term                         |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, error messages | Existing HM inference must migrate/coexist                                         |
| Termination/positivity | Structural recursion/well-foundedness; inductive-family positivity; universe checking  | Termination layer exists; kernelization is needed                                  |
| Erasure                | Proof/compile-time items do not enter the runtime layout                               | Σ witness erasure exists; complete kernel support is needed                        |

**Why complete Π/Σ is necessary**:

- L2 specifications must express value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which
  the restricted subset cannot express;
- propositions=types and proofs=terms are required for the kernel to check proof terms rather than
  merely trust steps or a solver;
- resources/protocols/units/group actions need dependent types to carry them (such as file-handle
  state, currency units, and vector lengths); these are things the Π/Σ core must be able to express.
  Concrete domain-library rules belong in L4; the core does not implement domain theory.
- The unified term world (RFC-027 §4) requires types/propositions/proofs/programs/resources to share
  one term language.

**Costs**:

- Replacing/extending HM inference, monomorphization, and the `MonoType` representation; activating
  `DepFn` and reusing Σ records;
- Elaboration, defeq, termination, universes, and inductive families are research-grade engineering;
  performance and error messages require long-term work;
- Existing corpora/tests must be migrated and classified; this is not “adding a feature,” but
  replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core provides the **language/proof terms**; the verification layer provides **program
  logic** (State/Hoare/specifications/certificates);
- Kernel = dependent type checker; `LogicSignature` = axiom/library interface; SMT/proof search
  produces proof terms/lemmas;
- Path-sensitive Hoare logic can be encoded as a logic in dependent types (propositions=types), or
  represented as an independent judgment plus proof terms; either way, the kernel checks it.

### 2.1 Four Concepts

| Concept     | Semantics                                                           | Representation                                                         |
| ----------- | ------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| State       | Path condition + refinement + resource assertion at a program point | `Γ`, `Ω`, `Ρ`                                                          |
| Transition  | `{P} stmt {Q}`; composition of sequence/branch/loop/call/IO         | Hoare rules                                                            |
| Spec        | Relation between initial/final states, or between two programs      | `pre/post`, two-sided equality, invariants (Type families/refinements) |
| Certificate | Proof term/derivation sequence (a proof term under Π/Σ)             | Type checking by `Kernel::check`                                       |

Two engines: **Producer** (symbolic execution/SMT/proof search, outside the TCB) and **Kernel** (the
sole trust component). One loop: **diagnostics → repair → re-acceptance**.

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

- `Γ` contains facts already established on the current control-flow path. Its sources are branch
  guards, `assert`, `match` patterns, and injections within evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` extends State to resources/IO; it may remain empty before Phase 6.
- State is a semantic object; an implementation need not materialize one object per line. A symbolic
  executor maintains `(Γ, symbolic state)`, and State is the reading used on top of it.

**Join**: the exit state of a branch `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = 按变量合并：保留两分支共同约束；不同约束以析取保存
Ρ_out = 资源断言必须两边一致；不一致即报错（资源不能“有时有、有时无”）
```

**Path split**: when disjunctive expressiveness is insufficient—for example, when exact integer
intervals are required—the state is split by branch/guard, and the same goal is proved separately
for each resulting state. Path splitting is an exactness fallback, not the default; disjunctive
joins are used by default to control state size.

**Evidence barrier**: function bodies, closure bodies, and `spawn` bodies are barriers; facts from
outside a body do not enter it, and facts from inside it die upon exit. The current
`FlowSensitiveGamma` already has a barrier concept; this design elevates it to an explicit State
rule.

**Kill set**: assigning to a `mut` variable kills all Γ facts referring to that variable; this is
conservative but sound. Path sensitivity does not mean “remembering every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of every statement is a state transition:

| Statement                    | Rule (summary)                                                                                           |
| ---------------------------- | -------------------------------------------------------------------------------------------------------- |
| Assignment `x = e`           | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts that depend on `x`                                 |
| Sequence `s1; s2`            | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                            |
| Branch `if c {s1} else {s2}` | Prove each branch separately; use the join from §2.2 at the exit                                         |
| Loop `while c {s}`           | Requires invariant `I`: `I ∧ c ⇒ wp(s, I)`, `I ∧ ¬c ⇒ Q`; prove termination separately (variant/measure) |
| Call `f(a)`                  | Use `f`’s `pre/post` contract; actual arguments satisfy `pre`, and the return value satisfies `post`     |
| IO `read(f)`                 | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (Phase 6)                    |
| `unsafe`/FFI                 | Boundary contract + runtime validation; verification code must not silently cross it (Phase 6)           |

**Forward vs. backward**: by default, use **strongest postconditions (SP)** for path-sensitive
inference because they directly produce State; when the target specification is a postcondition, use
**weakest preconditions (WP)** to generate obligations. The two are equivalent, and the choice
depends on which side is easier to automate; no second semantics is introduced.

**Obligation generation**: every transition point generates a verification condition (VC). A VC is a
proposition handed to a producer to find a certificate. If the producer cannot produce one, the
result is `Unproven`; silent acceptance is forbidden. Loop invariants, call contracts, and resource
protocols are VC inputs. When they are missing, people/tools must supply them; the compiler must not
guess.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimal specification surface (current RFC-027 syntax: propositions are types, proofs are
functions, and pre/postconditions use refined types) is:

```
# Proposition/proof (RFC-027 §4.3)
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# Precondition: parameter refinement (RFC-027 §10)
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# Postcondition: return value dependent on refinement (RFC-027 §10)
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

The proposition body of `CheckoutOptEquiv` contains business-function calls, so it belongs to a 027c
relational proposition. Current RFC-027 only covers data refinements such as `Positive`/`Sorted`.
The decision is **not to add keywords**: specifications use `Type` families/refinements/proof
functions; under Π/Σ, propositions=types and proofs=terms.

**Scopes**:

| Form                    | Meaning                                                                               | Automation                                                   |
| ----------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| Universal               | Prove `impl ≡ ref` for all inputs                                                     | Requires induction/invariants; hardest                       |
| Bounded/business domain | Validate within a domain (e.g., shopping cart ≤ N items), with a coverage certificate | Symbolic execution/enumeration; often sufficient in practice |
| Property                | Prove only invariants (inventory is nonnegative, total = sum of line items)           | Cheapest; possible in L1                                     |

**Equivalence kinds**:

- **Observational equivalence**: identical inputs produce identical outputs (pure functions);
- **Trace equivalence**: identical sequences of external interactions (IO/protocols);
- **Refinement**: the implementation’s permitted behavior set ⊆ the specification’s permitted
  behavior set;
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: a compiler can accept correctness only “relative to a specification”; it
cannot verify that the specification matches the intended meaning. People confirm specifications.
External tools may draft them, but cannot replace confirmation. This step cannot be eliminated.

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
  context: Γ,                 // Assumptions used by the certificate; they must be reconciled with the real Γ
  conclusion: Proposition,
  subst: Substitution,
}
```

**Γ as an input is mandatory**: RFC-027 §4 currently defines the three-argument
`check(signature, certificate, proposition)`, which does not check whether `context` is the real Γ.
With the producer outside the TCB, a certificate could carry `[P]` and then prove `P` with a single
`Assumption` step. This design defines the input of `Kernel::check` as
`(signature, certificate, proposition, Γ)`. An `Assumption` step must match the real Γ. This is a
semantic revision to RFC-027.

Under Π/Σ, the step structure above is replaced by proof terms; the step form remains for external
lemma/axiom libraries (§4.9).

**Certificate lifecycle**: in Phase 1, certificates are discarded after the kernel checks them—the
check itself is the purpose. In Phase 4, they are cached and reused across modules/incrementally
(invalidated by `signature_hash`). Phase 1 must not create a dead “certificate storage” field.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, and proof search; produces candidate certificates, hints,
  and counterexamples; **outside the TCB by default**: conclusions require certificate/model
  verification, not because implementation quality is necessarily poor.
- **Kernel**: deterministic replay; does not search, guess, or fill in certificates; the only exit
  point for `Proved`.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs must likewise be accepted or
  rejected by the kernel; diagnostics must guide repair.

### 2.7 An End-to-End Example

Business function: shopping-cart total, including discounts. Types/functions use the current syntax
from RFC-011, RFC-010, and RFC-027:

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # Reference implementation: sum items one by one - discount
total_opt: (cart: Cart) -> Money = { ... }   # Optimized implementation: formula/cache

# RFC-027 §4.3: propositions are types; proofs are functions
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> Note: The proposition body of `TotalOptEquiv` contains business-function calls, so it belongs to a
> 027c relational proposition. RFC-027’s current predicate pipeline only covers data refinements
> such as `Positive`/`Sorted`, not arbitrary function calls. The decision is **not to add
> keywords**: when a named specification is needed, use a `Type` family + proof function, without
> introducing `theorem`/`≡`.

Acceptance path:

1. Type/unit checking for `total_ref`/`total_opt`: `Money` uses the same currency; `+` does not mix
   widths;
2. Path-sensitive obligations: `cart` is nonempty/discount is in range/amounts are nonnegative;
3. Equivalence proof: structural induction over `Cart` (or bounded verification over the business
   domain); each branch’s State is combined with a join;
4. The kernel checks the proof term/certificate; SMT provides only hints;
5. Repair: if a branch’s totals differ, diagnostics provide a counterexample/obligation, and
   external code or the specification is repaired.

This example covers all four surfaces: type precision, path sensitivity, equivalence, and the
acceptance loop; it is a candidate vertical slice for Phase 4.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current syntax of RFC-011/010/027 (records, type families,
refinements, proof functions). Propositions involving business-function calls or cross-function
relations belong to 027c; units/dimensions belong to the P7 domain libraries. The examples use
comments to mark these points and do not present unimplemented syntax as current syntax. These
examples are acceptance slices, not core definitions; numeric/unit/physics libraries are in P7,
while the core provides only dependent types and proof terms.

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

Acceptance points: a single-step error bound; extension to a drift bound over N steps using
induction/invariants; SMT/interval arithmetic provide only hints, while the kernel checks the
certificate.

#### 2.8.2 Physics: Projectile Motion and Horizontal Momentum Conservation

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

Acceptance points: with no horizontal external force, `vel.x` remains exactly unchanged; `g` affects
only `vel.y`; the P7 domain library handles unit conversion; cross-function equalities belong to
027c.

#### 2.8.3 High-Precision Numerics: Kahan Summation and Error Bound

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
implementation; Kahan’s bound depends on input conditions (the example only shows the shape).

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
`dt > 0` is guaranteed by refinement; the proportional/derivative terms do not change the integral
bound; time jitter/overflow requires a separate resource/numeric contract.

| Domain                  | Type/function | Proposition                      | Automation                                   |
| ----------------------- | ------------- | -------------------------------- | -------------------------------------------- |
| Numerical simulation    | Oscillator    | Single-step energy error bound   | Interval/error analysis; inductive extension |
| Physics                 | Projectile    | Horizontal momentum conservation | Symbolic simplification; exact equality      |
| High-precision numerics | Kahan         | Relative error bound             | Error analysis; reference implementation     |
| High-precision control  | PID           | Integral bound                   | Interval/linear arithmetic                   |

## 3. Type-System Changes

### 3.1 Integration of Path-Sensitive State

The existing foundations are:

- `MonoType::Refined { base, constraint }` expresses refinements;
- `FlowSensitiveGamma` expresses path conditions;
- `record_model` / Σ express dependencies between record fields;
- `layers/ownership` expresses Move/Dup/borrows.

The required integration is:

1. **A unified reading of State**: `check_predicate`’s four levels (direct eval / Γ / SMT / proof
   function) are elevated to “decide a proposition over State”; `Γ`, `Ω`, and `Ρ` are three
   projections of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; branch exits preserve disjunctions; when merging
   `Ω`, retain common constraints and store differing constraints as a disjunction.
3. **Loop invariants**: a loop’s `I` is supplied by a person/tool (a small number, not one per
   line), or inferred from a template; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` participate in State transitions; call sites do not repeatedly
   inline the callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction sites/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending decision)**:

| Option                      | Rule                                                                                           | Advantages                                                    | Costs                                                      |
| --------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | ---------------------------------------------------------- |
| A Strict nominal            | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` required                        | Consistent with “two kinds of int are not one”; simple proofs | Existing mixed-width code becomes an error (Class D)       |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type with an overflow contract | Less disruption; still provable                               | Requires a lattice/axioms; result-type rules must be fixed |
| C Preserve status quo       | Left operand determines type + width-insensitive                                               | No changes                                                    | Exactly the bug in §1.2.1                                  |

**Recommendation**: use A for verification code; use B as an explicit `widen` library. The reason is
not “change footprint,” but correctness: the type of `a + b` must not depend on operand order;
losing width produces silent mistyping.

**Operator types**: each operator’s domain/codomain/overflow/failure behavior should be written into
axioms rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: these belong to an L4 domain library, not the kernel. The type layer provides
tags/dimension parameters, and the axiom layer provides group/monoid laws. Two currencies/two units
are not one kind.

### 3.3 Isolation of unknown / any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole.
  Verification code that encounters an unknown type must report `Unproven`/an error and must not
  silently continue.
- FFI’s `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  mode; runtime checks are performed at the boundary.
- If reflection (RFC-033 draft) is adopted, it must define a separate dynamic boundary; verification
  code disables it by default.
- Principle: **unknowns may occur only at boundaries and must not pass through verification code**.

### 3.4 Resource/IO Types (Phase 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprint.
- Linear/affine: a `q=1` resource cannot be copied; `ref` is a shared resource; `q=0` is
  compile-time erasure.
- Protocols: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extension: frame rules for resource assertions; disjoint resources may run in parallel
  during composition.
- Environment axioms: filesystem/network/DB semantics are explicit axiom libraries; proofs are
  relative to axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Phase 4)

- New semantic surface: two-sided relations/proof obligations; the surface uses existing `Type`
  families/refinements/proof functions, with no new keywords.
- Reference implementation: `ref` is an executable function; a theorem asserts `impl ≡ ref`.
- Scope: universal/bounded/property; bounded validation includes a coverage certificate.
- Semantics: State-based relational Hoare logic/trace equivalence; observational equivalence for
  pure functions, trace equivalence for IO.
- Under the Π/Σ core, propositions=types and proofs=terms; two-sided equalities may be identity
  types/inductive families; a proof function’s return type is the proposition.
- This is a new language surface, and the decision is to carry it in sub-RFC 027c (see §9.7).

### 3.6 Boundary Between the Type System and Proof System

- `defeq`/`normalize` are **trusted direct-decision rules** (a trusted normalizer), not producers;
- SMT is an **outside-TCB producer** (not trusted by default; it may be promoted after validation);
  `unsat` is only a hint;
- `Bool` proof functions are used only for migration compatibility (interpreter execution is a known
  trust assumption); under Π/Σ, write a proof term whose return type is a proposition and have the
  kernel check it;
- Axiom libraries are a **trust surface**: registered, hashed, and auditable; the more axioms there
  are, the smaller the kernel must remain;
- Do not hide environment axioms inside the compiler; do not write “the compiler thinks it is
  correct” into the rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as a valid derivation step.” Fields are trimmed according to
“implement only when there is a consumer”; empty shells are not created.

| Field     | Purpose                                             | Phase 1                                   | Later                                         |
| --------- | --------------------------------------------------- | ----------------------------------------- | --------------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Builtin Bool/Int/Type                     | Extensions for resources/units/quotient types |
| rules     | Rules that the kernel can replay                    | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules            |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom/environment-contract libraries          |
| libraries | Manifest + hash for axiom/proof libraries           | Empty                                     | User/project libraries                        |
| hash      | Covers sorts/rules/axioms/libraries                 | Mandatory                                 | Cross-module/cache key                        |

**Boundary of `sorts`**: `Bool`/`Int` provide only categories for terms/propositions; arithmetic
theories and widening rules belong in `libraries`/`axioms`, not the core.

**Not doing**: Phase 1 does not implement a complete manifest for `LibraryRef` or consume the
`space` classification of `sorts`. Fields without consumers are not implemented and are recorded for
later phases; this is more honest than creating an empty shell and forgetting it.

**Replaceable signatures**: the same kernel replays under arithmetic, resource, and constructive
signatures. Certificates carry `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translation terms/bridge axioms/reproofing); no implicit transfer is
allowed.

### 4.2 Certificate and ProofStep

The minimal certificate is:

```
Certificate {
  signature_hash: ContentHash,
  proposition: Proposition,
  steps: [ProofStep],
  evidence_refs: [EvidenceRef],   // Empty in Phase 1
}

ProofStep {
  rule: RuleId,
  premises: [StepId | AxiomId | GammaId | EvidenceId],
  context: Γ,
  conclusion: Proposition,
  subst: Substitution,
}
```

Phase 1 rules:

| Rule       | Semantics                                      | Kernel check                                                                         |
| ---------- | ---------------------------------------------- | ------------------------------------------------------------------------------------ |
| Eval       | Proposition normalizes to true under Γ         | Rerun normalization; do not use the producer’s Boolean value                         |
| Assumption | Proposition is a member of Γ                   | Reconcile it item by item with the real Γ; do not accept forged certificate contexts |
| ModelCheck | Counterexample model falsifies the proposition | Substitute the model and evaluate; only a false result counts as Disproved           |
| DefEq      | Type equality A ≡ B                            | Invoke the trusted normalizer; failure means Unproven                                |
| AndIntro   | Derive P ∧ Q from P, Q                         | Check the structure of premises and conclusion                                       |

`EvidenceRef` is not implemented in Phase 1 (evidence=proof functions/axiom libraries/library
proofs). Proof functions use a separate path in Phase 1 (§4.6) and do not masquerade as kernel
evidence.

### 4.3 Kernel::check

Input:

```
check(signature, certificate, proposition, Γ) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `certificate` is a proof term; the `ProofStep` form remains for external
lemmas/axiom libraries (§4.9).

Checking order (every failure returns `Unproven`, with no panic or ICE):

1. `certificate.signature_hash == signature.hash`; reject immediately on mismatch.
2. `certificate.proposition == proposition`; reject on mismatch.
3. `steps.len()` does not exceed the hard replay-step limit; return `Unproven{BudgetExceeded}` on
   overflow.
4. Replay each step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the real Γ/evidence;
   - `subst` and `conclusion` are identical after applying the substitution;
   - an `Assumption` step’s proposition is in the real Γ;
   - `Eval`/`DefEq` are rerun by the kernel’s normalizer and do not read the producer’s conclusion;
   - `ModelCheck` is evaluated by the kernel after model substitution and does not read the
     producer’s “sat”;
5. The final step has `conclusion == certificate.proposition`.
6. Return `Proved(checked)`; `checked` may be discarded in Phase 1 and cached in Phase 4.

`check` is a pure function: the same signature, certificate, proposition, and Γ produce the same
result; it does not read the clock or files and does not call solvers. Budgets constrain only
producer search; kernel replay has an independent step limit.

### 4.4 Counterexample Verification

`SMTResult::Sat { model }` is not sufficient to establish `Disproved`. The process is:

1. The producer provides `sat + model`;
2. The kernel substitutes the model’s assignments into the proposition;
3. Normalizing evaluation yields:
   - `false` ⇒ generate `Disproved(model)` (a counterexample may be attached);
   - `true`/evaluation failure/unbound symbol ⇒ `Unproven` (do not fabricate a counterexample).

This eliminates the category of “translation distortion falsely rejects a valid program” (the lesson
of historical issue 561). Counterexample verification is a direct kernel decision rule and does not
depend on a producer’s model explanation.

### 4.5 SMT Degradation

- `unsat` is only a `ProducerHint` (for example, an SMT-LIB script or unsat core), not `Proved`.
- Before a proof-producing adapter is available, arithmetic fragments use the kernel’s
  direct-decision rules (structural equivalence, constant folding, βδι reduction) and entries from
  registered proof libraries. SMT’s `unsat` must not independently trigger `Proved`.
- `sat` is verified through §4.4; failure to verify results in `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; it must not be downgraded to an internal error.

**Behavior change**: programs that currently pass using bare `unsat` become `Unproven` (E4023). This
is a Class D behavior change requiring user adjudication, regeneration of baselines in the same
commit, and item-by-item corpus classification. This is the cost of trust, not a defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted and return `Bool`; they are not
proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is retained only for
**migration compatibility**:

- Old/migrating code: `Bool` proof functions are registered as known trust assumptions (the
  interpreter/IR/code generator is in the trust surface), and this is stated explicitly in
  RFCs/documentation;
- New code: proof functions return propositions rather than `Bool`, and the kernel checks the proof
  term; the interpreter is not in the trust base;
- Migration interface: `Bool` functions may be bridged to proof terms at the boundary using
  `decide`/reflection, but the bridge must also be audited;
- Do not create a silent path where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in a library’s `libraries` manifest with a content hash; certificates
  reference `(LibraryId, AxiomId)`;
- Builtin libraries (Int linear arithmetic, units, protocols) are ordinary `LibraryRef`s and must
  not hardcode trust roots;
- Environment axioms (filesystem/network/DB) are explicit “contracts with the world”; proofs are
  relative to contracts, with runtime monitoring/contract tests as a fallback;
- More axioms mean a larger trust surface; keep the kernel small, split axiom libraries by domain,
  and make them auditable and replaceable.

### 4.8 Trust-Base Inventory

The Phase 1 trust base is:

| Item                              | Trust status                   | Description                                                                                                                  |
| --------------------------------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                           |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel’s direct-decision rules                                                                                   |
| Construction of Γ/State           | Trusted                        | Comes from type checking; boundary injections require auditing                                                               |
| Proof-function interpreter        | **Known trust assumption**     | Removed in Phase 2                                                                                                           |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; may be promoted after its implementation, translation, and assumptions are validated/audited |
| Backend/runtime                   | Outside proof scope            | Requires translation validation at the system level (a separate design)                                                      |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass such as
`SMTResult::Unsat => Ok(())` fails the audit. Proof-function trust assumptions are explicitly
registered in documentation/code comments.

**Trust is relative**: being `outside the TCB` does not mean “unreliable.” A producer can be
promoted to trusted if its implementation, the translation from program obligations to its logic,
and all of its assumptions are validated/audited and incorporated into the TCB. The default is not
to promote it because the cost of validating Z3 + translation +
quantification/floating-point/array/nonlinear assumptions is far greater than checking certificates;
this is a TCB-size tradeoff, not a denial of SMT’s strength. Code authors/generators, specification
authors, and producers make three different claims: code vs. specification, specification vs.
intent, and producer vs. certificate. The kernel is responsible only for the last category. Code
authors/generators are the primary source of bugs, specification authors are a source of intent
drift, and producers are a source of automation errors; these are blocked respectively by
validation, human confirmation, and kernel-checked certificates. Saying that a producer is
`outside the TCB` does not mean that symbolic reasoning is intrinsically untrustworthy—if its
implementation, translation, and assumptions are validated, it can enter the TCB. The default is a
cost tradeoff.

### 4.9 Kernel Shape Under Π/Σ

Complete Π/Σ changes the kernel’s shape: it is no longer merely a “step replayer,” but a **dependent
type checker**.

- Propositions=types; proofs=terms; `Kernel::check(Γ, term, type, signature)` type-checks (parameter
  order follows RFC-011c §5.8).
- `LogicSignature` remains the **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, environment contracts; not the entire type theory.
- `Certificate`/`ProofStep` are **transitional forms** for replaying steps from external lemma/axiom
  libraries; proofs internal to Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic is encoded using dependent types, or represented as an
  independent judgment plus proof terms; either way, the kernel checks it.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; turn `Refined` into a predicate/refinement
  layer; reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

Decision: **do not add keywords**. Specifications use only existing constructs; the three rules, two
general conventions, and review gates are in §5.1a.

### 5.1a Intuition and Rule Budget

**Intuition = rule compression + predictable composition + explainable errors.** It is not about
“sounding like natural language” or “writing less,” but about being able to predict unseen
combinations after learning a small number of rules.

The basic specification surface has only three rules and two general conventions:

| Category     | Contents                                                                                                                                                                                           | Form                                                                                                 |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family whose body is a type expression; records and propositions are both type expressions, and `Type` unifies them | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function returning a proposition type                                                                                                                                                 | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition=parameter type; postcondition=return type                                                                                                                                             | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Capitalized types, lowercase functions (mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                               | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept, one form; retain only the canonical form. Mark synonyms/aliases as `legacy`; delete them in the implementation when unnecessary instead of retaining indefinite compatibility         | The concrete list is defined by the P0.7 matrix in §10.2c                                            |

“Necessary” includes only published contracts/ABIs, existing-corpus migration, and external
toolchains; everything else is deleted directly. Deletions are recorded as Class D/breaking changes,
with baselines regenerated in the same commit.

Apart from these, there is no specification-specific syntax: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see D12 in §9.8). Loop invariants
use refinement variables; proofs are functions, not a separate proof language.

**Advanced-rule isolation** (business-specification authors do not need to remember these):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading; the compiler infers it, and the basic specification does
  not require it to be written manually.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule is added? Which old rule is removed? Adding without removing is rejected.
2. Is this merely local desugaring of an existing rule? Introducing new semantics means it is not a
   syntax optimization.
3. Can the same form express three cross-domain examples (business/physics/control)?
4. After learning one page of rules + three examples, can a new user write a fourth domain? After an
   AI is given 3–5 in-context examples, what is its syntax/semantics pass rate?
5. Can an error message state the violated general rule + minimal counterexample + repair in one
   sentence?

**Known costs**:

- Every named specification takes two lines: proposition type + proof function; tool sugar
  (snippet/formatter) may hide the boilerplate but does not change the syntax.
- The body of `Type = { ... }` is a record or proposition depending on its contents
  (fields/expressions); these are two forms of type expression, not two rules. The canonical format
  improves readability.
- Refined parameters repeat a value name (`PositiveFloat(dt)`); this is the general rule
  “refinement=type family applied to a value,” not a special case. Library aliases/diagnostics can
  reduce the burden.

**Metrics**: time to write a specification for the first time, accuracy in predicting the fourth
domain, number of help queries, error rate; AI syntax/semantics pass rate, tokens, and repair
rounds. “Looks good” is not an acceptance criterion.

### 5.2 Equivalence Kinds and Scope

| Kind                      | Specification                              | Automation                         |
| ------------------------- | ------------------------------------------ | ---------------------------------- |
| Observational equivalence | Pure functions: same input, same output    | Symbolic execution/SMT/induction   |
| Trace equivalence         | Identical/refined IO interaction sequences | Session logic/coinduction; Phase 6 |
| Refinement                | impl behavior ⊆ spec behavior              | Relational Hoare logic; Phase 4    |
| Translation validation    | source ≡ IR ≡ machine                      | Compiler backend; system level     |

Choose one of three scopes: universal / bounded (business domain) / property. Phase 4 begins with
**pure functions + bounded/structural induction**; universal equivalence is added after the
induction templates mature.

### 5.3 Business Templates

| Business              | Specification                                               | Type-system leverage                                 |
| --------------------- | ----------------------------------------------------------- | ---------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`     | Permutation-group action/quotient types; Money units |
| Discount/pricing      | `discount` is monotonic and nonnegative; total is unchanged | Refinement/intervals; units                          |
| Inventory             | Inventory ≥ 0; deductions do not exceed the amount          | Refinement/bounds; DB transaction protocols          |
| Reconciliation        | Sum of line items = summary; order-independent              | Permutation invariants; Σ records                    |
| Permissions/protocols | Operation sequences comply with the protocol                | Resource/protocol types (Phase 6)                    |

### 5.4 Specification Cost

- Top-level specifications cannot be omitted: use a reference implementation, pre/postconditions, or
  properties; external tools may draft them, but people confirm them;
- Do not annotate every line of code; add only a small amount at **loop invariants/call
  contracts/resource protocols**;
- The number of specification lines, automatic-proof ratio, and validation time are product metrics;
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logic formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specification surface can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

The system-level “no error” requirement needs a trustworthy backend. Translation validation moves
the backend out of the trust base by validating each compilation rather than proving the entire
LLVM. This is the second use of L2 and a prerequisite for system-level design.

## 6. IO and Resources (Phase 6)

### 6.1 Resource Types

IO is not “flattening interactions into values.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` does more than “return String”; it declares resource state, the next protocol
step, and the payload’s domain. A value is only a projection of one protocol step.

### 6.2 Resource Hoare Logic

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources may be composed
```

- Linear/affine: `File` is `q=1`; it cannot be copied; `ref` is a shared resource;
- Protocols: `use-after-close`, `double-close`, and `read-after-close` are type errors;
- Σ/records: dependencies/witness erasure for resource fields follow RFC-027 §14.

### 6.3 Environment Axioms and Monitoring

- Filesystem/network/DB semantics do not belong in the kernel; they are registered as axioms in
  `libraries`;
- The proof conclusion is “if the environment obeys the contract, then the program trace satisfies
  the specification”;
- Environment assumptions that cannot be proved are backed by runtime monitoring/contract tests;
  proofs and monitoring complement each other;
- Axioms must not be hidden inside the compiler; every environment contract is hashed, replaceable,
  and auditable.

### 6.4 Concurrency

- `spawn`/`ref` require session types/dependent rely-guarantee (rely-guarantee)/separation-logic
  extensions;
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; these come
  last in Phase 6;
- Start with sequential, single-resource, finite-state programs; then add multi-resource frame
  rules; finally add concurrency.

§7 has been deleted (no LLM/external-generator framework is introduced); its number is retained to
avoid reference drift across documents.

## 8. Compiler Architecture and Phases

### 8.1 New Phases

RFC-039’s phase table is exhaustively enumerable. This design requires:

| Phase                   | Purpose                                                                         | Ownership           |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates in the kernel; produce Proved/Disproved/Unproven            | L2 semantics        |
| ProofExecution          | Execute proof functions (Phase 1); merge into the kernel in Phase 2             | L1/L2 orchestration |

Whether to add a `Stage` variant depends on the topology and obligation ledger of
`Stage::ALL`/`ProgramKind::stages()`. Manual wiring is forbidden (RFC-039 §phase contracts). Phase 1
may place certificate checking after TypeCheck and before ProofExecution; Phase 2 enumerates it as a
formal stage.

### 8.2 Obligation Ledger

- Determine by inventorying `TypeCheckResult` fields whether certificates/obligations are
  cross-phase products or in-tree facts;
- New fields must simultaneously update `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table, or `check-obligations.py` will fail;
- Phase 1 does not put certificates into `TypeCheckResult` (there is no cross-phase consumer);
  certificate checking is completed within the sema tree to avoid bloating the obligation ledger;
- Phase 4 registers caching/cross-module export as an obligation.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps;
- Allow “Why did this branch fail?” to navigate to the relevant location;
- Do not display tactic state;
- Diagnostics share their source with E4018/E4023 rather than creating a separate system.
  Diagnostics/obligations/proof state are compiler UX, not an LLM/external-generator framework. CI
  accepts them by sha; failures cannot be merged.

### 8.4 Caching and Incremental Processing

- Certificates are cached by `signature_hash` + proposition + Γ hash;
- This is done in Phase 4; Phase 1 only guarantees kernel checking and does not cache;
- Cache invalidation must be loud; “roughly compatible” is forbidden.

## 9. RFC Revision Package

### 9.1 Principle: Primarily Modification, with Additions as a Supplement

- Where a change can be made in place within an existing RFC, amend that RFC;
- Add an RFC only for a “new language surface/new semantic object”;
- Prefer a **sub-RFC** (027c/011c) for additions rather than opening a new top-level RFC;
- RFC revisions must provide their basis, counterexamples, and status; they must not use SPEC as
  their authority (RFCs are upstream of SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Degradation, Proof Functions

| Clause                               | Current state                                                 | Revision                                                                                                                                                |
| ------------------------------------ | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check` input             | Three arguments (signature, certificate, proposition)         | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` may reference only Γ variables                                                   |
| §4.2 `ProofStep.context`             | Certificate carries its own Γ, not reconciled with the real Γ | Remove the field; `GammaVar` must match the entry Γ; certificates provide no assumptions                                                                |
| §4.1 `CheckVerdict`                  | Risk of coexistence with the current `ProofResult`            | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; a single failure-side algebra                                            |
| §8.1 Prohibition of `Unsat ⇒ Proved` | Already specified                                             | Preserve it; acceptance criteria are in §8.7                                                                                                            |
| §8.3 proof-producing adapter         | Design                                                        | Implement in Phase 2; in Phase 1, `unsat` is only a `ProducerHint`, and a missing certificate reports Unproven (Option B approved)                      |
| §4.3 Proof functions                 | One kind of proof term                                        | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is migration-only compatibility and an explicitly registered trust assumption |
| §8.4 Budget/replay                   | Design                                                        | The kernel’s hard replay-step limit is independent of the producer budget; exceeding it reports Unproven                                                |
| §4.1 `SortSpace`                     | Binary Proof/Data                                             | Three-valued Data/Proof/TypeLevel + space template; report an error if unresolved                                                                       |
| §13/§14 Erasure/Σ                    | Certificates/q=0/witness; per-family space                    | proof term/TypeLevel erasure; space template + TypeLevel field                                                                                          |

**Itemized list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved Option B, and the main RFC-027 text has been updated according to the
list; implementation proceeds under P4.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Clause               | Current state                                                          | Revision                                                                                                                                                                                              |
| -------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numeric width        | `Int(w)` exists, but arithmetic/dispatch are width-insensitive         | The core recognizes only the `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules come from the numeric-library signature/axioms; verification code uses explicit widening by default |
| Implicit conversion  | Assignment sites allow Int→Float; mixed arithmetic widens to Float(64) | Verification code forbids implicit conversion; use explicit `widen`/`to_float`; narrowing must be checked                                                                                             |
| Operator types       | Whitelist fast path + interface table                                  | Operator domain/codomain/overflow are written into axioms; the type checker uses axioms rather than hardcoding a widening table                                                                       |
| Path join            | `FlowSensitiveGamma` has no join                                       | RFC-027 §12 adds join/disjunctive refinement; or defines the criteria for path splitting                                                                                                              |
| Unknown types        | `TypeRef("?")` fallback                                                | Verification code reports an error/Unproven for unknown types; boundaries (FFI/reflection) define contracts                                                                                           |
| Units/quotient types | None                                                                   | They are an L4 domain library, not part of the RFC-011 core; the type layer provides tags/dimension parameters                                                                                        |

**Note**: choosing between numeric policies A and B (strict nominal vs. an explicit widening
lattice) is a Class D decision requiring user adjudication. First perform a type-leak audit to
produce red-state data.

### 9.4 RFC-039: Phases, Obligations, Architecture

| Clause                 | Current state                         | Revision                                                                                                                                            |
| ---------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Phase table            | 12 phases; no certificate checking    | Add candidates for `VerificationElaboration`/`CertificateCheck`; or explicitly locate certificate checking within TypeCheck                         |
| Obligation ledger      | Inventory of `TypeCheckResult` fields | If certificates/obligations cross phases, register them in `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep Phase 1 in-tree where possible |
| LSP capability routing | Existing semantic index               | Add a read surface for obligations/counterexamples/failed certificate steps; validate registration/consumption with tests                           |
| ProgramKind/Stage::ALL | Exhaustive enumeration                | New phases must add variants and update topology/skip reasons; manual wiring is forbidden                                                           |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Clause          | Current state                          | Revision                                                                            |
| --------------- | -------------------------------------- | ----------------------------------------------------------------------------------- |
| Ownership model | Move/Dup/borrow tokens, SMT back-edges | Add resource logic/protocol types (Phase 6); ownership becomes a resource predicate |
| IO/FFI          | No resource protocols                  | Handles/protocols/environment axioms; `unsafe` boundary contracts                   |
| Concurrency     | High-level spawn/ref semantics         | Session types/dependent rely-guarantee; done last in Phase 6                        |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add adversarial certificate/kernel tests, mutation tests, and test forms for coverage
  certificates to the test specification;
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses the `UnprovenReason::BeyondKernel` message and does not add a
  code-table entry;
- If a new code is added, `locales/zh.json`/`locales/en.json` and the generator must be updated
  together; this is not done in this design phase.

### 9.7 Sub-RFC 027c: L2 Relational Specifications

**Why it is needed**: L2 requires new **semantic objects** (inter-program relations/proof
obligations), but does **not** require new keywords. The surface uses existing `Type`
families/refinements/proof functions and does not belong in RFC-027’s “compile-time predicates” main
text. The sub-RFC preserves 027’s contract stability.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords);
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation);
- Universal vs. bounded vs. property;
- Interfaces with State/Hoare/the certificate kernel;
- Relationship to translation validation/backends (interfaces only; no backend implementation).

**Decision**: the user selected Option B (modification + sub-RFC 027c). **Alternative A** (adding a
chapter to RFC-027) was discussed and not adopted.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                        | Options                                                             | Recommendation                                                                        | User adjudication required    |
| --- | ----------------------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ----------------------------- |
| D1  | Whether `Kernel::check` accepts Γ               | Accept/Do not accept                                                | Accept                                                                                | Yes (RFC semantic revision)   |
| D2  | Numeric-width policy (P1/numeric library)       | A strict nominal/B explicit lattice/C status quo                    | A (verification code) + B library; the core provides only type constructors           | Yes (P1; does not block A-01) |
| D3  | Path join                                       | Disjunctive join/path split                                         | Disjunctive join by default; path split as fallback                                   | Yes (design choice)           |
| D4  | Phase 1 proof-function trust                    | Bool execution/Must be a proof term                                 | Migration-period Bool compatibility + explicit registration; proof terms for new code | Yes (trust assumption)        |
| D5  | L2 carrier                                      | 027c/Merge into 027                                                 | **Decided: B (027c)**                                                                 | Decided                       |
| D6  | Top-level specification form                    | Two-sided equality/parameter+return refinement/Both                 | Two-sided equality + postcondition refinement first                                   | Yes (semantic choice)         |
| D7  | SMT degradation                                 | Degrade immediately/Wait for adapter                                | Measure first, then degrade                                                           | Yes (Class D)                 |
| D8  | Whether certificates cross phases/are cached    | Phase 1 in-tree/Directly cross phases                               | Phase 1 in-tree; Phase 4 caching                                                      | No (engineering)              |
| D9  | Π/Σ core carrier                                | 011c/040/Merge into 011                                             | **Decided: A (011c)**                                                                 | Decided                       |
| D10 | Order of Π/Σ core and verification layer        | Core first/Parallel prototype/Migrate later                         | **Decided: parallel (A/B/C)**                                                         | Decided                       |
| D11 | SMT trust strategy                              | Small kernel+certificates/Validated solver+translation/Hybrid       | A small kernel+certificates by default; B/C later                                     | Yes (TCB tradeoff)            |
| D12 | Whether the specification surface adds keywords | Add theorem/requires/ensures/Prop/by / Use only existing constructs | **Decided: do not add keywords** (Type families/refinements/proof functions)          | Decided                       |

**Boundary of D2**: the Π/Σ core treats only `Int(w)`/`Float(w)` as distinct type constructors and
provides reducible `Nat`/`Int` and `add`/`mul` terms to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules are provided by the numeric library’s
`LibraryRef`/axioms; the core does not implement an arithmetic decision procedure. D2 belongs to P1
type precision and does not block A-01.

### 9.9 Sub-RFC 011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011’s existing “generics/value
dependence” main text. Merging it would make 011 less readable and harder to review.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activate `DepFn`; reuse Σ records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                      | Assessment                                                                                              |
| ------ | ----------------------------- | ------------------------------------------------------------------------------------------------------- |
| A      | Revise RFC-011 + sub-RFC 011c | Recommended; same model as 027c; 011 retains generics/value-dependence, while 011c carries the Π/Σ core |
| B      | New top-level RFC-040         | Clean, but a new top-level RFC; overlaps with RFC-011’s authority                                       |
| C      | Merge everything into RFC-011 | Overloads 011; makes review difficult                                                                   |

**Decision**: A (011c). As with 027c, 011 retains the generics/value-dependence main text, while
011c carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: each item is one declarative sentence; check it off when complete; numbers are used for
commits/issues; design rationale is in §1–§9 and phase details are in §10.1–§10.10.
Completion=deliverable + corresponding tests/documentation + passing gates; acceptance details are
not repeated here. Progress: 15/63 (P0-00 through P0-03, A-01 through A-10, M1, and M2 are
complete).

#### P0 Contracts and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The tradeoff boundaries for D1–D12 are in §9.8.

#### A Π/Σ Core (P0.5/P0.6)

- [x] A-01 Define the core Term/Type/Context/Proof representations.
- [x] A-02 Implement Π/Σ/universes/cumulativity checking.
- [x] A-03 Implement defeq (βδι/η/recursive functions).
- [x] A-04 Implement bidirectional elaboration/metavariables/implicit arguments.
- [x] A-05 Connect the `DepFn`/`MonoType`/HM migration interface.
- [x] A-06 Build Π/Σ core tests and corpora.
- [x] A-07 Implement inductive families/recursive functions/pattern matching.
- [x] A-08 Implement proof terms/`space`/erasure.
- [x] A-09 Kernelize termination/positivity/universe checking.
- [x] A-10 Run adversarial/mutation tests.

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [ ] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [ ] B-02 Implement record patterns and exhaustiveness checking.
- [ ] B-03 Bring GATs/conditional types/type families/Σ under 011c.
- [ ] B-04 Delete unnecessary legacy aliases.
- [ ] B-05 Establish the canonical format and example corpus.

#### Milestone M3

- [ ] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [ ] C-01 Prototype obligation generation/kernel skeleton on the existing subset.
- [ ] C-02 Validate specifications using the three rules in the prototype.
- [ ] C-03 Build red-state type-leak test cases.
- [ ] C-04 Prototype the diagnostics/proof-state interface.

#### P1 Type Precision

- [ ] P1-01 Fix numeric width and operator result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path-join disjunctions.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type cases and make them fail before passing.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interface.
- [ ] P2-02 Connect proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Connect LogicSignature axioms/libraries.
- [ ] P2-04 Connect Γ/Assumption/ModelCheck.
- [ ] P2-05 Degrade SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forgery/tampering/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.

#### P3 Path State

- [ ] P3-01 Connect State’s three projections.
- [ ] P3-02 Add branch joins/disjunctions.
- [ ] P3-03 Connect loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classified corpus tests.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface.
- [ ] P4-02 Write reference/optimized implementations.
- [ ] P4-03 Implement pure-function/bounded/structural-induction checking.
- [ ] P4-04 Pass one business-equivalence theorem.
- [ ] P4-05 Measure specification length/automatic proofs/validation time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice runs on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare logic/frame rules.
- [ ] P6-03 Build environment axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource→multi-resource→concurrency tests.
- [ ] P6-05 Build rejection cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a system-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build the canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof state.
- [ ] X-03 Build example corpora and toolchain examples.
- [ ] X-04 Connect CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review each phase against the rule budget.

### 10.1 Phase Summary

| Phase                                           | Tasks                                                                                                                                          | Dependencies  | Acceptance                                                                                                                                        | Risk                   |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| P0 Contracts and measurement                    | Finalize this document; red-state type-leak audit cases; RFC-027c/011c revision drafts                                                         | —             | Decision table D1–D12 has conclusions; audit has a failure list/classification                                                                    | Decision delays        |
| P0.5 Π/Σ core skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interface                                                            | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus migration classified                                                      | Largest work unit      |
| P0.6 Inductive families/proof terms/termination | Inductive families/recursive functions/proof terms/termination/positivity/erasure                                                              | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                                | Research-grade         |
| P1 Type precision (on the Π/Σ core)             | Numeric width/implicit conversion/path join/unknown; red→green; baselines                                                                      | P0.5, D2/D3   | Red-state cases turn green; valid programs have zero regressions (or item-by-item Class D adjudication); numeric width follows the library policy | Destructive            |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom libraries; SMT degradation; adversarial tests | P0.5/P0.6, P1 | Proof terms type-check; forged/unregistered axioms are rejected; no bypass to Proved                                                              | Larger trust surface   |
| P3 Path state                                   | State/join; branch disjunctions; loop-invariant interface; connection to P1/P2                                                                 | P1, P2        | Refinements survive joins; loop invariants are checkable; corpus has zero drift or classification                                                 | State explosion        |
| P4 L2 slice                                     | Type families/refinements/proof functions; ref/opt; pure functions+bounded/structural induction; certificate kernel; metrics                   | P2, P3        | One business-equivalence theorem passes; specification length/automatic-proof rate/validation time are measured                                   | Specification cost     |
| P6 IO/resources                                 | Resource types/protocols/frames/environment axioms; sequential single-resource→multi-resource→concurrency                                      | P2, P3        | Type errors such as use-after-close; environment contracts are auditable                                                                          | Concurrency is hardest |
| P7 Domain libraries                             | Business (Money/permutations)/systems (resources)/simulation (tensors/units/conservation)                                                      | P4, P6        | One vertical slice per domain; metrics                                                                                                            | Scope creep            |

### 10.1a Parallel Tracks (Decided)

D10 selects parallel execution. There are three tracks:

| Track                                                         | Contents                                                                                               | Start/End | Merge point                                    |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | --------- | ---------------------------------------------- |
| A Π/Σ core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                         | P0 →      | M2 core MVP                                    |
| B Specification–implementation reconciliation/basic usability | Make generic constraints/record patterns usable; bring GATs/conditionals/type families/Σ under control | P0 →      | M1 boundaries; M3 basic usability              |
| C Verification-layer prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype on the existing subset             | P0 →      | Connect to the kernel after M2/M3; M4 L2 slice |

Merge points:

- M1: The tradeoff boundaries for D1–D12 are in §9.8; D2 belongs to the P1 numeric-library strategy;
- M2: The Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and Track C migrates to the core;
- M3: Basic usability (generic constraints/record patterns) passes; Tracks A/B are aligned;
- M4: The kernel + L2 slice runs on the core.

Tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring a
“spec-only feature” into a merge.

P5 has been deleted (no LLM/external-generator framework is introduced); the P6/P7 numbers are
retained.

### 10.2 P0: Contracts and Measurement

Deliverables:

- This document (design outline) finalized;
- RFC-027 revision list (Γ input, SMT acceptance criteria, proof-function trust);
- RFC-011/010/SPEC revision drafts (numeric/path/unknown);
- RFC-011c draft (Π/Σ core);
- RFC-039 phase/obligation revision draft;
- Conclusions for decision table D1–D12.

Not doing: production-code changes; only temporary patches/measurements in a scratch batch tree.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ type representation and checking; activate `DepFn`; `MonoType`/HM migration interface;
2. Universes/cumulativity/`space`/proof irrelevance;
3. Definitional equality (βδι/η/recursive functions); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit arguments/error messages;
5. Tests: dependent functions/pairs, universes, defeq; classification of existing-corpus migration.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; existing corpora are not broken (or every item is adjudicated).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursive functions/pattern matching (Vec/Eq/Fin/List);
2. Proof terms/`space`/proof irrelevance/erasure;
3. Kernelize termination/positivity/universe checking;
4. Interface with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursive functions work end to end; proof terms are checked;
termination/positivity/erasure criteria; adversarial tests.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every type-system spec feature × specification section × implementation
   location × test × target phase;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps;
3. Record patterns: parser/checker/exhaustiveness; go from zero to usable;
4. GATs/conditional types/type families/Σ: bring under 011c; explicitly defer/delete anything that
   cannot be brought under it;
5. Rules: 011c must not add spec-only features; every feature must have an implementation/acceptance
   plan.
6. Canonical/legacy/deletion: choose a canonical form for every synonym/alias; delete unnecessary
   legacy forms; record deletions as Class D.

Acceptance: the matrix is complete; generic constraints/record patterns pass end to end;
GATs/conditionals/type families/Σ have a destination; there are no spec-only features.

### 10.3 P1: Type Precision (on the Π/Σ Core)

Perform this on the Π/Σ core’s defeq/elaboration; do not assume the old HM/MonoType representation.

Tasks:

1. Numeric width: `Int32+Int64` in both orders, `Int32*Int32`, `Mod`, `Float32+Float64`,
   `Int+Float`; fail before passing;
2. Implicit conversions: Int→Float at assignment sites; explicit `widen`/`narrow`;
3. Path join: after `y = if x > 0 { x } else { -x }`, establish `y >= 0`; disjunctive join or path
   split;
4. Unknown: report an error/Unproven for `TypeRef("?")` in verification code; FFI contracts;
5. Nominal types: reject or explicitly convert mixed `UserId`/`OrderId`, `Int`/`Count`.

Acceptance: every red-state case fails before passing; valid programs have zero regressions
(item-by-item Class D adjudication); corpus/IR baselines are regenerated in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. Kernel=dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` as the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environment contracts);
3. Retain `Certificate`/`ProofStep` as a transition form for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/budget overruns; removal of the kernel must cause failures.

Acceptance: proof terms type-check; forged/unregistered axioms are rejected; there is no bypass to
`Proved`; SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 are updated; Class D behavior
changes are adjudicated.

### 10.5 P3: Path State

Tasks:

1. Unified reading of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunctions; kill/barrier rules;
3. Loop-invariant interface (supplied by people/tools; the compiler does not guess);
4. Connection with Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements survive joins; loop invariants are checkable; unknowns are not treated as
known facts.

### 10.6 P4: L2 Slice

Tasks:

1. Minimal specification surface (Type families/refinements/proof functions; no new keywords);
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure functions/bounded verification/structural induction;
4. Proof-term/certificate kernel checking;
5. Metrics: specification length/automatic-proof ratio/validation time.

Acceptance: one business-equivalence theorem passes; failures produce counterexample/obligation
diagnostics; there is no silent acceptance.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare logic/frame rules;
3. Environment axiom libraries/runtime monitoring;
4. Sequential single-resource→multi-resource→concurrency.

Acceptance: type/proof checking rejects use-after-close/double-close/protocol-order violations;
environment contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- Systems: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Each domain gets only one vertical slice; “the complete domain library” is not phase acceptance.

### 10.10 Do Not Do This Now

- Lean’s mathematical library/tactic ecosystem/full mathlib (this is not a general theorem prover);
- Complete IO/concurrency Hoare logic (Phase 6);
- Core implementations of groups/quotient types/units/physics/simulation (touch these only when
  building a domain-library slice);
- Native backend/translation validation (a separate system-level design);
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by LLMs
  or tools are merely external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel soundness

| Test                                                           | Expected                              |
| -------------------------------------------------------------- | ------------------------------------- |
| Tamper with a certificate step’s conclusion                    | Unproven                              |
| Proof term has the wrong type                                  | Unproven                              |
| Unregistered axiom/library entry                               | Unproven                              |
| Replace `signature_hash`                                       | Unproven                              |
| Unregistered rule                                              | Unproven                              |
| Certificate carries a fake Γ / Assumption is not in the real Γ | Unproven                              |
| SAT model does not falsify the proposition                     | Unproven (must not be Disproved)      |
| Exceeds the replay-step limit                                  | Unproven                              |
| Valid certificate                                              | Proved, and `checked` is reproducible |

Adversarial tests must include “fail before pass” evidence; removing the kernel must cause failures
(mutation testing).

### 11.2 Type Precision

- Numeric: both operand orders, width, mixed types, `Mod`, `Float32/Float64`;
- Path: disjunctions/refinements after joins;
- Unknown: rejected by verification code;
- Nominal: mixed types are rejected or explicitly converted.

### 11.3 End to End

- A business-equivalence theorem (P4) passes;
- Specification length/automatic-proof ratio/validation time/false-positive rate are measured;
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

- P1/P2 behavior changes (rejecting widths, turning SMT-only results into Unproven) are Class D:
  require user adjudication + baseline regeneration in the same commit + manual diff review;
- Corpus/IR snapshots must not be changed merely because they “went red”; classify them first;
- Do not delete tests to make them green; test retirement goes through the three gates
  (clauses/medical history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Description                                                                             | Mitigation                                                                                      |
| -------------------------------------- | --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence cannot be automated for arbitrary programs                        | Restrict to fragments/bounded/property checking; report Unproven rather than guessing           |
| Specification bottleneck               | Formalizing business intent is costly; a wrong specification yields a wrong proof       | External drafting + human confirmation; reference implementations lower the barrier             |
| Trust chain                            | The kernel is trusted, but interpreters/backends/environments are outside the proof     | Register explicitly in Phase 1; use proof terms in Phase 2; system-level translation validation |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade | Split into P0.5/P0.6; start with Π/Σ/defeq/elaboration; defer inductive families/proof terms    |
| Performance                            | Certificate generation/replay/caching may slow compilation                              | Budgets/incremental processing/caching; start with small fragments                              |
| External proof-generation errors       | External proofs are outside the TCB by default                                          | The kernel rejects them; diagnostics support repair; no silent acceptance                       |
| Incorrect axioms                       | Incorrect axioms make proofs meaningless                                                | manifest/hash/audit; small kernel; split axioms by domain                                       |
| Scope creep                            | Business/systems/simulation/groups/units all seem desirable                             | One core, multiple libraries; one vertical slice per phase                                      |
| Specification–implementation inversion | Specifications run ahead, making foundational features unavailable                      | §10.2c comparison matrix; basic-usability parallel track; 011c adds no spec-only features       |
| RFC process                            | Review cost of RFC revisions/additions                                                  | Start with 027c/011c; prioritize modification                                                   |

### 12.2 Open Questions

1. Should the top-level specification begin with `impl ≡ ref` or pre/postconditions? (D6)
2. What form and trust level should a bounded-verification “coverage certificate” have?
3. How should the size of disjunctions at path joins be controlled (pruning/abstraction)?
4. How can typed proof items for proof functions remain compatible with existing `Bool` proof
   functions?
5. Who maintains environment axioms for resources/IO, and how are they versioned?
6. When and through what interface do groups/quotient types/units enter L4?
7. What backend interface and system-level roadmap should translation validation have?
8. What is the contract for certificate caching/cross-module export (Phase 4)?
9. Should the Π/Σ core be carried by 011c or 040? (D9)
10. What is the phase order of the Π/Σ core and verification layer: core first/parallel
    prototype/migrate later? (D10)
11. What is the SMT trust strategy: small kernel+certificates / validated solver+translation in the
    TCB / hybrid? (D11)

### 12.3 Unverified

- The existing behaviors cited in this document (width merging, path joins, `TypeRef("?")`, trusting
  bare SMT results, and proof-function execution) all come from repository searches/reading. The P0
  audit must reproduce them on a frozen revision and must not treat this document as the result of
  empirical testing.
- RFC clause line/section numbers follow the current `dev` main text; recheck them before revising.
- Performance/coverage numbers have not been measured before P4 and must not be hard-coded as
  targets.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                         |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | Path condition + refinement + resource assertion at a program point                                                                                             |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                     |
| Spec               | pre/post, two-sided equality, invariant (expressed with Type families/refinements)                                                                              |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                         |
| Producer           | Component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not mean the implementation is unreliable |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                         |
| CheckedCertificate | Certificate verified by the kernel                                                                                                                              |
| VC                 | Verification condition                                                                                                                                          |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                    |
| Γ/Ω/Ρ              | Path condition/refinement map/resource assertion                                                                                                                |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                        |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                   |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                             |
| Proof term         | Inhabitant of a proposition; Curry-Howard                                                                                                                       |
| elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                         |
| defeq              | Definitional equality after βδι/η/recursive-function reduction                                                                                                  |
| Universe           | `Type_n` (internal level); prevents Girard’s paradox; propositions and data share a universe, distinguished by the `space` reading                              |
| Erasure            | Proof/compile-time items do not enter the runtime                                                                                                               |

Code, specifications, and proofs written by LLMs/tools/people are external inputs, not compiler
components; the compiler only provides acceptance and diagnostics.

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

Acceptance points: same currency; nonnegative; discount range; equivalence before and after
optimization; proof-term/certificate kernel checking.

> Decision: do not add keywords. Specifications use `Type` families + proof functions; the current
> syntax follows RFC-027 §4.3.

### 13.3 Document Map

| Document                                                                                                        | Purpose                                |
| --------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Proof pipeline/kernel/Σ/termination    |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings/value dependence/Σ |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax/universes          |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four layers/phases/obligations         |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Ownership/borrow proofs                |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Testing/gates                          |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | Type-system specification              |
| [01-architecture](../architecture/01-architecture.md)                                                           | Layers/phases/obligations              |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-fix routing          |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                   |
| [coding-rules](../coding-rules.md)                                                                              | Code rules                             |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                    |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinement), `layers/equivalence.rs` (equality), `judgement.rs` (judgment points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (phases), `src/driver/obligations.rs`
(obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category           | Files/Directory                                                                       | Changes                                                                           |
| ------------------ | ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Π/Σ core           | Type representation/checker/elaboration                                               | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration |
| Kernel             | `src/frontend/core/sema/kernel/`                                                      | Add signature/certificate/check/rules/tests/README                                |
| Proof types        | `src/frontend/core/sema/proof/`                                                       | CheckVerdict; certificate/proposition types; Γ input                              |
| Refinement layer   | `src/frontend/core/sema/layers/predicate.rs`                                          | Integrate kernel; degrade SMT; ModelCheck                                         |
| Path state         | `assumptions.rs`, `checker/refinement.rs`                                             | join; State reading; loop invariants                                              |
| Basic usability    | parser/checker/pattern matching                                                       | Generic constraints end to end; record patterns; exhaustiveness                   |
| Numeric precision  | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs` | Nominal width; explicit widening; operator axioms                                 |
| Unknown types      | `types.rs`, `checker/interface.rs`, IR/lower                                          | Tighten `TypeRef("?")`; FFI contracts                                             |
| L2                 | Syntax/frontend/checker                                                               | Type families/refinements/proof functions; vertical slice                         |
| Diagnostics        | `codes/e4xxx.rs`, `locales/*`                                                         | Reuse E4018/E4023; add new codes if necessary                                     |
| Phases/obligations | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                           | Register new phases/obligations                                                   |
| Tests              | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                           | Adversarial/mutation/end-to-end tests                                             |
| Baselines          | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                  | Regenerate Class D changes in the same commit                                     |
| Documentation      | RFC-027/011/010/039, SPEC, this design                                                | Revise/add 027c/011c                                                              |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work units remain outside its scope:

- Complete Hoare logic for IO/concurrency/ownership;
- Native backend/translation validation/system level;
- Group/quotient-type/unit/physics/simulation domain libraries;
- Lean’s mathematical library/tactic ecosystem (this is not a general theorem prover).

---

## 14. Conclusion

The core of this design can be stated in one sentence: **programs are state transitions, types are
path-sensitive state predicates, specifications are relations, certificates are checked by a small
kernel, SMT/proof search remains outside the TCB by default, conclusions require certificates, and
validated producers may be promoted.** It uses complete Π/Σ as its language foundation and combines
types/proofs/program logic/ownership/automation into an auditable acceptance compiler. It is not a
Lean clone; its differentiators are program logic and acceptance engineering.

Priority: **the Π/Σ core first, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** In engineering terms, use parallel Tracks: A Π/Σ
core, B specification–implementation reconciliation/basic usability, and C verification-layer
prototype. Land the M1 boundaries first to avoid “specification promises > implementation
availability.” No phase uses “a stronger design” as its selling point. Acceptance requires that
“certificates pass kernel checking, diagnostics support repair, and type information is not lost.”

This is a design outline; Section 9 lists the RFC revisions, and Section 10 defines the
implementation path. The next step is the Π/Σ core (starting with A-01 in §10.0 and RFC-011c).
