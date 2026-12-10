---
title:
  'Core Verification Design Outline: Π/Σ, Path-Sensitive Hoare Logic, Certificate Kernel, and
  Program Equivalence'
description:
  'Acceptance-oriented compiler: Π/Σ core, state model, certificate kernel, program-equivalence
  specifications, and implementation roadmap'
---

# Core Verification Design Outline

> This document is a design outline, not the body of an RFC or a task ledger. Semantic decisions are
> governed by RFC revisions; task contracts are governed by issues and AgentTeams.
>
> Authority chain: RFC (sets the basis) → SPEC / design documents. This document proposes revisions
> to RFC-027, RFC-011, RFC-010, and RFC-039, with sub-RFCs 027c/011c carrying the new surface, and
> presents an implementation roadmap. See Section 9 for the revision list and Section 10 for the
> implementation roadmap.

## 0. Summary

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates a program into
path-sensitive state transitions, automatically generates proof obligations, and hands those
obligations to producers outside the TCB—symbolic execution, SMT, and proof search—to find
certificates, which the small `Kernel::check` kernel then replays step by step. Specifications are
relations among states: `pre/post`, `impl ≡ ref`, and `invariant`. Ownership, IO, units, and group
actions are domain libraries over the same state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination, and
erasure. The verification layer—path-sensitive Hoare logic, the certificate kernel, and program
equivalence—is built on this core. It is not a Lean clone: its differentiators are program logic and
acceptance engineering, not the core calculus, although that calculus is a necessary prerequisite.
It addresses five concrete problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications or proof
   terms;
1. The trust root for proofs is SMT’s `unsat`, rather than certificates;
2. Types lose information in four places: numeric width, implicit conversions, path joins, and
   unknown types;
3. There is only single-program refinement, with no equivalence between programs;
4. There is no structured acceptance diagnostics and repair loop.

Success criterion: a business theorem of the form `impl ≡ ref` is proved, under the given
specifications and axioms, by a certificate checked by the kernel; an SMT or proof-search conclusion
does not constitute `Proved`; type vulnerabilities have red-state use cases and classifications; and
diagnostics can guide external repairs.

## 1. Problems

### 1.1 The acceptance gap in automatic code generation

The cost of code generation is falling, while the cost of acceptance is rising. Testing is
probabilistic: it can show only that “this set of inputs did not trigger an error,” not that “all
inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but cannot
rule out business semantics, units, numeric boundaries, or information loss after path joins.

The typical defects in automatically generated code are not issues of “syntax/method names,” but
four kinds of information-loss points:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and an
  operator’s result type varies with the operand position;
- Path insensitivity: refinements within branches are lost after the join, leaving only the declared
  type after the `if`;
- Unknown/dynamic values: IR result types fall back to `TypeRef("?")`, and FFI returns opaque
  handles;
- Proof trust: SMT’s `unsat` is treated directly as `Proved`, with no certificate or kernel.

These are not abstract complaints that “the types are not strong enough”; they are concrete
inconsistencies in decision criteria that can be identified in the repository.

### 1.2 The four information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` returns the **left operand’s** type directly for `Int(_) + Int(_)`; it
  likewise returns the left operand’s type for `Float(_) + Float(_)`.
- The built-in scalar matching in the operator interface compares by “variant” and is insensitive to
  width; `Int(32)` and `Int(64)` are treated as the same kind at dispatch.
- The `unify` function in `TypeConstraintSolver` in turn requires `n1 == n2` for `Int(n1)` and
  `Int(n2)`.
- The consequence of these three inconsistent criteria is that `Int32 + Int64` is accepted and may
  produce an `Int32` result; `Int64 + Int32` may produce `Int64`; and `a + b` may have a different
  type from `b + a`. Mixed `Int + Float` always returns `Float(64)`, and `Float32` is lost.
  Assignment sites also permit implicit widening from `Int` to `Float`.

This is direct evidence that “two kinds of int are not one kind” and that “`+` changed.” It is not a
matter of style; the type domain is broader than the business domain.

#### 1.2.2 Refinements are lost at path joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within branches are removed by depth during `exit_scope`; the state after the join has no
representation of disjunction. Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path
```

Path sensitivity exists only within an individual branch and does not cross joins. This is a common
source of automatically generated code that “looks correct but has incorrect boundary behavior.”

#### 1.2.3 Unknown-type fallback

When the call result type cannot be determined, the IR side of `expr_result_types` in
`TypeCheckResult` falls back to the explicit unknown type `TypeRef("?")`. This is not the source
language’s `Any`, but it is an internal “any hole” in the compiler: once the IR or backend receives
an unknown type, it can only handle it conservatively or dynamically.

The `ExternRef`/`LibraryRef` used by FFI are opaque handles, and currently have no contract,
ownership, or lifetime proof. If reflection (the RFC-033 draft) is adopted, it will open another
dynamic surface.

#### 1.2.4 Proof trust

- The failure algebra has only `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `try_implication` in `layers/predicate.rs` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time as `Bool` values (`proof_execution.rs`), rather than
  being proof terms replayed by the kernel.
- The RFC-027 contract is “producer supplies proof/certificate → kernel replays it → verdict is
  determined.”

#### 1.2.5 Specification–implementation inversion

The specification already contains GATs (§6.2), conditional types (§8.1), type families (§8.2), and
dependent records Σ (§8.3); however, basic usability has not been aligned:

- No production implementation of record patterns can be found in `src/` (`Pattern::Record`/record
  pattern have zero hits); record destructuring in specifications/examples cannot be promised as an
  available feature.
- Generic constraints (`T: Add`) have corpora/tests, but coverage is incomplete (cross-module
  constraints, record fields, nested constraints, and so on; the historical boundaries are described
  in #511/#519).
- The result is that the specification promises more type-system features than users can actually
  use. This is a credibility problem, not merely “documentation running ahead.”

The Π/Σ core is to absorb GATs, conditional types, type families, and Σ, but it must proceed
bottom-up: first make generic constraints and record patterns usable, then add GATs, conditional
types, type families, and complete Π/Σ. 011c must no longer introduce “spec-only” features; every
feature must have an implementation and acceptance plan (see the comparison matrix in §10.2c).

### 1.3 Coverage and gaps in existing RFCs

| RFC                                                                                                             | Already covered                                                                             | Gaps required by this design                                                                                                 |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Ternary verdicts, certificate/kernel design, SMT outside the TCB by default, Σ, termination | Kernel not implemented; three-argument `check` does not take Γ; no inter-program equivalence; proof-function trust undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ   | No complete Π/Σ, inductive families, or proof terms; no numeric/path/unknown precision policy                                |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                        | Surface for numeric nominal types, units, and quotient types                                                                 |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                        | Placement of verification stages, certificate obligations, and L2 specification elaboration                                  |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                            | Resource logic, IO protocols, and environmental axioms                                                                       |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                     | Adversarial test forms for certificates/kernel                                                                               |

Conclusion: the existing RFCs are sufficient for the skeleton of a “proof pipeline,” but not for the
complete design of “path-sensitive Hoare logic + program equivalence + type precision.” The approach
must be **primarily modification, with additions as a supplement**: rewrite RFC-027 for the
kernel/Γ/SMT demotion/proof-function trust; rewrite RFC-011/010/SPEC for numeric/path/unknown
precision; rewrite RFC-039 for stages/obligations; carry L2 relational specifications in sub-RFC
027c; and carry the complete Π/Σ core in sub-RFC 011c (see §9.9).

### 1.4 Design goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/pairs, inductive families, proof terms, universes,
   defeq, elaboration, termination, and erasure; it is the language foundation of the verification
   layer.
1. The kernel is the only exit point for `Proved`; SMT/proof search only produces candidate
   certificates or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins retain
   disjunctive information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence can be
   written and checked.
4. Type precision is sufficient to support these specifications: no information is lost across
   numeric, nominal, path, or unknown dimensions.
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification–implementation consistency: every spec feature of the type system has an
   implementation and acceptance plan; there are no spec-only features.

**Non-goals (this phase)**

- Complete Hoare logic for IO/concurrency/ownership (start with pure functions, sequential
  execution, and a single resource);
- Native backend/translation validation (to be designed separately at the system level);
- Group/quotient/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works);
- Lean’s mathematical library, tactic ecosystem, or full mathlib; not a general theorem prover;
- Mathematical formalization not required for program verification.
- No LLM/external generator framework is introduced; code/specifications/proofs generated by LLMs or
  tools are merely external inputs.

The Π/Σ core is a necessary investment, not a goal in itself; the goal is program acceptance.

## 2. Core Model

### 2.0 Dependent Type Core (Π/Σ): Language Foundation

The verification layer is not built in the air: it requires a language core capable of expressing
“value-dependent propositions/proofs.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Contents                                                                                 | Relationship to existing code                                                        |
| ---------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Π type                 | `(x: A) -> B(x)`; dependent functions; application; βη                                   | `DepFn` is a dormant seed; `Fn` does not support return-type dependence              |
| Σ type                 | `(x: A, B(x))`; dependent pairs; projections; Σ records                                  | Reuse `record_model`/Σ records; extend `Struct`                                      |
| Inductive family       | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursive functions/pattern matching         | `Enum`/`Struct` are an ADT subset; inductive families/recursive functions are needed |
| Universe               | `Type_n` (internal levels); cumulativity; proof irrelevance                              | `UniverseLevel` is a seed; complete checking is needed                               |
| Definitional equality  | βδι, η, recursive-function computation; normalization/convertibility                     | `defeq`/`normalize` are seeds; complete type-level support is needed                 |
| Proof term             | Proposition=type; proof=inhabitant; erasure                                              | RFC-027’s `Certificate` is transitional; the goal is a proof term                    |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, errors           | Existing HM inference must be migrated or coexist                                    |
| Termination/positivity | Structural recursion/well-foundedness; positivity of inductive families; universe checks | The termination layer already exists; it must be moved into the kernel               |
| Erasure                | Proofs/compile-time items do not enter the runtime layout                                | Σ witness erasure already exists; the entire core needs it                           |

**Why completeness is required**:

- L2 specifications need value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which the
  restricted subset cannot express;
- Propositions=types and proofs=terms are necessary for the kernel to check proof terms rather than
  merely trusting proof steps or solver results;
- Resources/protocols/units/group actions require dependent types to carry them (such as file-handle
  state, currency units, and vector lengths); these are things the Π/Σ core must be able to express.
  The specific domain-library rules belong in L4, and the core does not implement domain theory.
- A unified term world (RFC-027 §4) requires types, propositions, proofs, programs, and resources to
  share one term system.

**Costs**:

- Replace or extend HM inference, monomorphization, and the `MonoType` representation; activate
  `DepFn`; reuse Σ records;
- Elaboration, defeq, termination, universes, and inductive families are research-grade engineering;
  performance and error messages require long-term work;
- Existing corpora/tests must be migrated and classified; this is not “adding one feature,” but
  replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core provides the **language/proof terms**; the verification layer provides the **program
  logic** (State/Hoare/specifications/certificates);
- Kernel = dependent type checker; `LogicSignature` = axioms/library interfaces; SMT/proof search
  produce proof terms/lemmas;
- Path-sensitive Hoare logic can be encoded as a logic in dependent types (propositions=types), or
  as an independent judgment + proof term; either way, the kernel must check it.

### 2.1 Four Concepts

| Concept     | Semantics                                                              | Carrier                                                                |
| ----------- | ---------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| State       | Path conditions + refinements + resource assertions at a program point | `Γ`, `Ω`, `Ρ`                                                          |
| Transition  | `{P} stmt {Q}`; composition of sequencing/branches/loops/calls/IO      | Hoare rules                                                            |
| Spec        | Relations between initial/final states, or between two programs        | `pre/post`, two-sided equality, invariants (Type families/refinements) |
| Certificate | A proof term/derivation sequence (a proof term under Π/Σ)              | `Kernel::check` type checking                                          |

Two engines: **Producer** (symbolic execution/SMT/proof search, outside the TCB) and **Kernel** (the
sole trust root). One loop: **diagnosis → repair → re-acceptance**.

```
Program ──elaborate──▶ Obligations + candidate certificates
                        │
              producer (outside TCB)
                        │
                        ▼
              Kernel::check(signature, proof_term, proposition, Γ)
                        │
          ┌─────────────┼─────────────┐
          ▼             ▼             ▼
       Proved(checked) Disproved(model) Unproven(reason)
          │             │             │
     Compile passes  Compile error  Add evidence/repair
```

### 2.2 State: Path Conditions + Refinements + Resource Assertions

The semantic definition of State:

```
State = (Γ, Ω, Ρ)
Γ : path conditions (conjunction of Boolean propositions)
Ω : refinement map (variables/fields/items → constraints)
Ρ : resource assertions (ownership/handles/protocol states)
```

- `Γ` consists of facts that hold on the current control-flow path; its sources are branch guards,
  `assert`, `match` patterns, and injections within evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` extends resources/IO; it may be empty before stage 6.
- State is a semantic object; an implementation need not materialize an object for every line. A
  symbolic executor maintains `(Γ, symbolic state)`, with State serving as an interpretation.

**Join**: the exit state of `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = merge by variable: preserve constraints common to both branches; preserve differing constraints as a disjunction
Ρ_out = resource assertions must agree on both sides; disagreement is an error (a resource cannot “sometimes exist and sometimes not”)
```

**Path split**: when disjunctive expressiveness is insufficient—for example, when exact integer
intervals are required—the state is split by branch/guard, and the same goal is proved separately
for each state. Path splitting is a precision fallback, not the default; by default, disjunctive
joins control state size.

**Evidence barrier (barrier)**: function bodies, closure bodies, and `spawn` bodies are barriers;
facts from outside do not enter the body, and facts from inside die when they leave it. The current
`FlowSensitiveGamma` already has the barrier concept; this design elevates it to an explicit State
rule.

**Kill set**: when assigning to a `mut` variable, kill all Γ facts that reference that variable.
This is conservative but sound. Path sensitivity does not mean “remembering every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of each statement is a state transition:

| Statement                    | Rule (outline)                                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Assignment `x = e`           | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts that depend on `x`                                     |
| Sequencing `s1; s2`          | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                |
| Branch `if c {s1} else {s2}` | Prove each branch separately; use the join from §2.2 for the exit                                            |
| Loop `while c {s}`           | Requires invariant `I`: `I ∧ c ⇒ wp(s, I)`, `I ∧ ¬c ⇒ Q`; termination is proved separately (variant/measure) |
| Call `f(a)`                  | Use `f`’s `pre/post` contract; arguments satisfy `pre`, and the return value satisfies `post`                |
| IO `read(f)`                 | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (stage 6)                        |
| `unsafe`/FFI                 | Boundary contract + runtime validation; verification code must not silently pass through it (stage 6)        |

**Forward vs. backward**: by default, use **strongest postconditions (SP)** for path-sensitive
inference because they directly produce State. When the goal specification is a postcondition, use
**weakest preconditions (WP)** to generate obligations. The two are equivalent; the choice depends
on which side is easier to automate. No second semantics is invented.

**Obligation generation**: every transition point generates a verification condition (VC); a VC is a
proposition handed to a producer to seek a certificate. If the producer cannot supply one, the
result is `Unproven`, and it must not pass silently. Loop invariants, call contracts, and resource
protocols are inputs to VCs; when missing, a person/tool must supply them rather than the compiler
guessing.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimal specification surface (current RFC-027 syntax: propositions are types, proofs are
functions, and pre/postconditions use refined types):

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
the 027c relational propositions; current RFC-027 covers only data refinements such as
`Positive`/`Sorted`. It has been decided **not to add new keywords**: specifications use `Type`
families/refinements/proof functions; under Π/Σ, propositions=types and proofs=terms.

**Scope**:

| Form                    | Meaning                                                                            | Automation                                                         |
| ----------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Universal               | Prove `impl ≡ ref` for every input                                                 | Requires induction/invariants; hardest                             |
| Bounded/business domain | Validate within a domain (e.g., at most N cart items), with a coverage certificate | Symbolic execution/enumeration; often sufficient in business terms |
| Property                | Prove only an invariant (stock is non-negative, total=sum of lines)                | Cheapest; possible at L1                                           |

**Equivalence kinds**:

- **Observational equivalence**: the same inputs produce the same outputs (pure functions);
- **Trace equivalence**: the same sequence of external interactions (IO/protocols);
- **Refinement**: the set of behaviors allowed by the implementation is ⊆ the set allowed by the
  specification;
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: a compiler can accept correctness only “relative to a specification,” not
whether the specification matches the intended meaning. A person confirms the specification;
external parties may draft it, but cannot replace confirmation. This step cannot be eliminated.

### 2.5 Certificate: Proof Term/Derivation, Γ

A certificate is the compile-time representation of a “proof term.” Its minimal structure:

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

**Taking Γ as an argument is mandatory**: the current three-argument
`check(signature, certificate, proposition)` in RFC-027 §4 does not verify that `context` is the
real Γ. When the producer is outside the TCB, a certificate can carry `[P]` and then prove `P` in
one `Assumption` step. This design defines the input to `Kernel::check` as
`(signature, certificate, proposition, Γ)`. An `Assumption` step must hit the real Γ; this is a
semantic revision to RFC-027.

Under Π/Σ, the structure above is replaced by a proof term; the step form is retained for external
lemma/axiom libraries (§4.9).

**Certificate lifecycle**: in stage 1, the kernel checks it and then discards it—the check itself is
the purpose. In stage 4, cross-module caching/incremental reuse is added, invalidated by
`signature_hash`. Do not create a dead “certificate store” field in stage 1.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, and proof search; produces candidate certificates, hints,
  and counterexamples; **outside the TCB by default**: conclusions require certificate/model
  verification, and this does not imply poor implementation quality.
- **Kernel**: deterministic replay; does not search, guess, or supply certificates; the sole
  `Proved` exit point.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs must likewise be accepted or
  rejected by the kernel; diagnostics must guide repair.

### 2.7 An End-to-End Example

Business function: shopping-cart total (including discounts). Types/functions use the current syntax
from RFC-011, RFC-010, and RFC-027:

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # Reference implementation: sum each item - discount
total_opt: (cart: Cart) -> Money = { ... }   # Optimized implementation: formula/cache

# RFC-027 §4.3: propositions are types, and proofs are functions
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> Note: the proposition body of `TotalOptEquiv` contains business-function calls and therefore
> belongs to 027c relational propositions. The current RFC-027 predicate pipeline covers only data
> refinements such as `Positive`/`Sorted`, not arbitrary function calls. It has been decided **not
> to add new keywords**: when a named specification is needed, use a `Type` family + proof function,
> and do not introduce `theorem`/`≡`.

Acceptance path:

1. Type/unit checks for `total_ref`/`total_opt`: `Money` uses the same currency; `+` does not mix
   widths;
2. Path-sensitive obligations: `cart` is non-empty, discount is in range, and amounts are
   non-negative;
3. Equivalence proof: structural induction over `Cart` (or bounded validation of the business
   domain); each branch’s State is merged by join;
4. The proof term/certificate is checked by the kernel; SMT supplies only hints;
5. Repair: if a branch’s total differs, diagnostics provide a counterexample/obligation, and
   external code or specifications are changed.

This example covers all four surfaces—type precision, path sensitivity, equivalence, and the
acceptance loop—and is a candidate for the stage 4 vertical slice.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current syntax of RFC-011/010/027 (records, type families,
refinements, proof functions). Propositions involving business-function calls or cross-function
relations belong to 027c; units/dimensions belong to the P7 domain library. Examples use comments to
mark these points and do not present unimplemented syntax as current syntax. These examples are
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

# Reference: analytic/small-step; numerical: semi-implicit Euler (showing the interface only)
step_ref: (s: Oscillator, dt: Float) -> Oscillator = { ... }
step_num: (s: Oscillator, dt: Float) -> Oscillator = { ... }

# Single-step energy error bound (027c relational proposition)
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

Acceptance points: the single-step error bound; extension to a drift bound over N steps through
induction/invariants; SMT/interval arithmetic supply only hints, and the certificate is checked by
the kernel.

#### 2.8.2 Physics: Projectile Motion and Horizontal Momentum Conservation

```
Vec2: Type = { x: Float, y: Float }
Projectile: Type = { pos: Vec2, vel: Vec2, g: Float }
PositiveFloat: (x: Float) -> Type = { x > 0.0 }

# Units: pos: m; vel: m/s; g: m/s^2 (P7 unit domain library; Float + comments here)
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

Acceptance points: `vel.x` remains exactly unchanged when there is no horizontal external force; `g`
affects only `vel.y`; unit conversion is handled by the P7 domain library; cross-function equality
belongs to 027c.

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
implementation; Kahan’s bound depends on input conditions (the example only shows its shape).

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
`dt > 0` is guaranteed by refinement; the proportional/derivative terms do not alter the integral
bound; time jitter/overflow requires separate resource/numeric contracts.

| Domain                  | Type/function | Proposition                      | Automation                                   |
| ----------------------- | ------------- | -------------------------------- | -------------------------------------------- |
| Numerical simulation    | Oscillator    | Single-step energy error bound   | Interval/error analysis; inductive extension |
| Physics                 | Projectile    | Horizontal momentum conservation | Symbolic simplification; exact equality      |
| High-precision numerics | Kahan         | Relative error bound             | Error analysis; reference implementation     |
| High-precision control  | PID           | Integral bound                   | Interval/linear arithmetic                   |

## 3. Type-System Changes

### 3.1 Integration of Path-Sensitive State

Existing foundations:

- `MonoType::Refined { base, constraint }` expresses refinements;
- `FlowSensitiveGamma` expresses path conditions;
- `record_model` / Σ expresses record-field dependencies;
- `layers/ownership` expresses Move/Dup/borrow.

Required integration:

1. **Unified interpretation of State**: elevate the four levels of `check_predicate` (direct eval /
   Γ / SMT / proof function) to “decide a proposition over State”; `Γ`, `Ω`, and `Ρ` are three
   projections of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; preserve disjunctions at branch exits; when merging
   `Ω`, preserve common constraints and store differing constraints as a disjunction.
3. **Loop invariants**: the loop’s `I` is supplied by a person/tool (a small number, not one per
   line), or inferred from templates; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` enters State transitions; call sites do not repeatedly inline the
   callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction sites/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending decision)**:

| Option                      | Rules                                                                                                 | Advantages                                                             | Costs                                                      |
| --------------------------- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ---------------------------------------------------------- |
| A Strict nominal            | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` required                               | Consistent with “two kinds of int are not one kind”; proofs are simple | Existing mixed-width code becomes an error (class D)       |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type and carries an overflow contract | Less disruption; still provable                                        | Requires a lattice/axioms; result-type rules must be fixed |
| C Maintain the status quo   | Left operand determines type + width-insensitive                                                      | No changes                                                             | This is the bug in §1.2.1                                  |

**Recommendation**: use A in verification code; provide B as an explicit `widen` library. The reason
is not “the size of the change,” but correctness: the type of `a + b` cannot depend on operand
order, and width loss produces silently incorrect types.

**Operator types**: write each operator’s domain/codomain/overflow/failure behavior into axioms
rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: implemented as an L4 domain library, not in the kernel; the type layer
supplies tags/dimension parameters, and the axiom layer supplies group/monoid laws. Two
currencies/two units are not the same.

### 3.3 Isolation of unknown/any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole.
  Verification code that encounters an unknown type must report `Unproven`/an error and must not
  continue silently.
- FFI’s `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  mode; perform runtime validation at the boundary.
- If reflection (RFC-033 draft) is adopted, define a separate dynamic boundary; verification code is
  disabled by default.
- Principle: **unknown values may appear only at boundaries and must not pass through verification
  code**.

### 3.4 Resource/IO Types (Stage 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprint.
- Linear/affine: a `q=1` resource cannot be copied; `ref` is a shared resource; `q=0` is
  compile-time erasure.
- Protocol: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extension: frame rules for resource assertions; disjoint resources may be composed in
  parallel.
- Environmental axioms: the semantics of the file system/network/DB are an explicit axiom library;
  proofs are relative to those axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Stage 4)

- New semantic surface: two-sided relations/proof obligations; the surface uses existing `Type`
  families/refinements/proof functions, with no new keywords.
- Reference implementation: `ref` is an executable function; theorem assertion `impl ≡ ref`.
- Scope: universal/bounded/property; bounded validation includes a coverage certificate.
- Semantics: State-based relational Hoare/trace equivalence; observational equivalence for pure
  functions, trace equivalence for IO.
- Under the Π/Σ core, propositions=types and proofs=terms; two-sided equality can serve as an
  identity type/inductive family; the return type of a proof function is the proposition.
- This is a new language surface, for which sub-RFC 027c has been selected (see §9.7).

### 3.6 Boundary Between Type System and Proof System

- `defeq`/`normalize` are **trusted direct-decision rules** (a trusted normalizer), not producers;
- SMT is an **outside-the-TCB producer** (not trusted by default); `unsat` is only a hint;
- `Bool` proof functions are retained only for migration compatibility (interpreter execution is a
  known trust assumption); under Π/Σ, write a proof term whose return type is a proposition, and let
  the kernel check it;
- Axiom libraries are a **trust surface**: registered, hashed, and auditable; the more axioms there
  are, the smaller the kernel must remain;
- Do not hide environmental axioms in the compiler; do not write “the compiler believes it is
  correct” into the rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as one valid derivation step.” Fields are trimmed according to
the rule “implement only when there is a consumer,” avoiding empty shells.

| Field     | Purpose                                             | Stage 1                                   | Later                                  |
| --------- | --------------------------------------------------- | ----------------------------------------- | -------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Built-in Bool/Int/Type                    | Resource/unit/quotient-type extensions |
| rules     | Rules that the kernel can replay                    | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules     |
| axioms    | Axioms accepted by this signature                   | None                                      | Axiom library/environmental contracts  |
| libraries | Manifest + hash for axiom/proof libraries           | None                                      | User/project libraries                 |
| hash      | Covers sorts/rules/axioms/libraries                 | Required                                  | Cross-module/cache key                 |

**Boundary of sorts**: `Bool`/`Int` provide only categories of terms/propositions; arithmetic
theories and widening rules belong in `libraries`/`axioms`, not in the core.

**Not doing**: stage 1 does not implement a complete manifest for `LibraryRef` or consumers of the
`sorts` `space` classification. Fields without consumers are not implemented and are registered for
later stages; this is more honest than creating an empty shell and forgetting it.

**Replaceable signature**: the same kernel replays under arithmetic/resource/constructivist
signatures; a certificate carries `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translation terms/bridge axioms/re-proving), with no implicit transfer.

### 4.2 Certificate and ProofStep

Minimal certificate:

```
Certificate {
  signature_hash: ContentHash,
  proposition: Proposition,
  steps: [ProofStep],
  evidence_refs: [EvidenceRef],   // Empty in stage 1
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

| Rule       | Semantics                                        | Kernel check                                                            |
| ---------- | ------------------------------------------------ | ----------------------------------------------------------------------- |
| Eval       | The proposition normalizes to true under Γ       | Re-run normalization; do not use the producer’s Boolean value           |
| Assumption | The proposition is a member of Γ                 | Reconcile each entry with the real Γ; reject forged certificate context |
| ModelCheck | A counterexample model falsifies the proposition | Substitute the model and evaluate; only false counts as Disproved       |
| DefEq      | Type equality A ≡ B                              | Invoke the trusted normalizer; failure means Unproven                   |
| AndIntro   | Derive P ∧ Q from P and Q                        | Structurally validate premises and conclusion                           |

`EvidenceRef` is not implemented in stage 1 (evidence means proof functions/axiom libraries/library
proofs). Proof functions follow an independent path in stage 1 (§4.6) and must not masquerade as
kernel evidence.

### 4.3 Kernel::check

Input:

```
check(signature, certificate, proposition, Γ) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `certificate` is a proof term; the `ProofStep` form is retained for external
lemma/axiom libraries (§4.9).

Checking order (every failed step returns `Unproven`; no panic or ICE):

1. `certificate.signature_hash == signature.hash`; reject immediately on mismatch.
2. `certificate.proposition == proposition`; reject on mismatch.
3. `steps.len()` does not exceed the hard replay-step limit; otherwise `Unproven{BudgetExceeded}`.
4. Replay each step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the real Γ/evidence;
   - `subst` and `conclusion` are the same after applying the substitution;
   - the proposition in an `Assumption` step must be in the real Γ;
   - `Eval`/`DefEq` rerun normalization in the kernel and do not read the producer’s conclusion;
   - `ModelCheck` evaluates the substituted model in the kernel and does not read the producer’s
     “sat” result;
5. The final `conclusion == certificate.proposition`.
6. Return `Proved(checked)`; in stage 1, `checked` may be discarded, and in stage 4 it is cached.

`check` is a pure function: the same signature, certificate, proposition, and Γ produce the same
result; it does not read the clock or files and does not invoke a solver. Budgets constrain only the
producer’s search; kernel replay has an independent step limit.

### 4.4 Counterexample Validation

`SMTResult::Sat { model }` is not sufficient to produce `Disproved`. The process is:

1. The producer supplies `sat + model`;
2. The kernel substitutes the model’s assignments into the proposition;
3. Normalizing evaluation:
   - `false` ⇒ generate `Disproved(model)` (a counterexample may be attached);
   - `true`/evaluation failure/contains unbound symbols ⇒ `Unproven` (do not fabricate a
     counterexample).

This eliminates the category of “translation distortion causing false rejection of legitimate
programs” (the lesson of historical issue 561). Counterexample validation is a kernel
direct-decision rule and does not depend on the producer’s model explanation.

### 4.5 SMT Demotion

- `unsat` is only a `ProducerHint` (for example, an SMT-LIB script or unsat core), not `Proved`.
- Until a proof-producing adapter is available, arithmetic fragments use kernel direct-decision
  rules (structural equivalence, constant folding, βδι reduction) and entries from registered proof
  libraries; SMT’s `unsat` must not independently trigger `Proved`.
- `sat` is validated through §4.4; failed validation means `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; it must not be degraded to an internal error.

**Behavior change**: programs that currently pass using bare `unsat` will become `Unproven` (E4023).
This is a class D behavior change and requires user approval, baseline regeneration in the same
commit, and item-by-item classification of the corpus. This is the cost of trustworthiness, not a
defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted execution and return `Bool`;
they are not proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is retained only as
**migration compatibility**:

- Old code/migration period: `Bool` proof functions are registered as known trust assumptions
  (interpreter/IR/code generation are in the trust surface) and explicitly documented in the
  RFC/documentation;
- New code: proof functions return propositions rather than `Bool`, and the kernel checks the proof
  term; the interpreter is not in the trust base;
- Migration interface: `Bool` functions may be bridged at the boundary into proof terms via
  `decide`/reflection, but the bridge must also be audited;
- No silent path where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in the `libraries` manifest with a content hash; certificates reference
  `(LibraryId, AxiomId)`;
- Built-in libraries (Int linear arithmetic, units, protocols) are ordinary `LibraryRef`s and do not
  hardcode a trust root;
- Environmental axioms (file system/network/DB) are explicit “contracts with the world”; proofs are
  relative to those contracts, with runtime monitoring/contract tests as a fallback;
- More axioms mean a larger trust surface; keep the kernel small and split, audit, and replace axiom
  libraries by domain.

### 4.8 Trust-Base Checklist

The stage 1 trust base:

| Item                              | Trust status                   | Explanation                                                                                                                  |
| --------------------------------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                           |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel’s direct-decision rules                                                                                   |
| Construction of Γ/State           | Trusted                        | Comes from type checking; boundary injection requires auditing                                                               |
| Proof-function interpreter        | **Known trust assumption**     | Removed in stage 2                                                                                                           |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; may be promoted after its implementation, translation, and assumptions are validated/audited |
| Backend/runtime                   | Outside the proof scope        | System-level work requires translation validation (a separate design)                                                        |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass such as
`SMTResult::Unsat => Ok(())` by grep is a failure; trust assumptions for proof functions must be
explicitly registered in documentation/code comments.

**Trust is relative**: being outside the TCB does not mean “unreliable.” A producer can be promoted
to trusted if its implementation, the translation from program obligations to its logic, and its
assumptions are validated/audited and incorporated into the TCB. The default is not to promote it
because the cost of validating Z3, the translation, and assumptions involving
quantifiers/floats/arrays/nonlinear reasoning is much greater than the cost of checking
certificates. This is a trade-off in TCB size, not a rejection of SMT’s strength. Code
authors/generators, specification authors, and producers make three different claims: code vs.
specification, specification vs. intent, and producer vs. certificate; the kernel is responsible
only for the last category. Code authors/generators are the primary source of bugs, specification
authors are the source of intent drift, and producers are the source of automation errors; these are
respectively blocked by verification, human confirmation, and kernel certificates. Saying a producer
is outside the TCB does not mean that symbolic reasoning itself is untrustworthy—if its
implementation, translation, and assumptions are validated, it can enter the TCB; not entering by
default is a cost trade-off.

### 4.9 Kernel Shape Under Π/Σ

Complete Π/Σ changes the shape of the kernel: it is no longer merely a “step replayer,” but a
**dependent type checker**.

- Propositions=types; proofs=terms; `Kernel::check(Γ, term, type, signature)` performs type checking
  (the parameter order follows RFC-011c §5.8).
- `LogicSignature` is retained as an **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, and environmental contracts; it is not the entire type theory.
- `Certificate`/`ProofStep` are **transitional forms**: used for step replay of external lemma/axiom
  libraries; proofs internal to Π/Σ use proof terms.
- SMT/proof search produce proof terms, lemmas, or hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic: encode propositions and proofs using dependent types, or use
  an independent judgment + proof term; both are checked by the kernel.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; make `Refined` the predicate/refinement layer;
  reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

It has been decided: **no new keywords**. Specifications use only existing constructs; see §5.1a for
three rules, two general conventions, and the review gate.

### 5.1a Intuition and Rule Budget

**Intuition = compressed rules + predictable composition + explainable errors.** It does not mean
“like natural language” or “fewer keystrokes”; it means that after learning a small number of rules,
a user can predict previously unseen combinations.

The basic specification surface has only three rules and two general conventions:

| Category     | Contents                                                                                                                                                                                           | Form                                                                                                 |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family whose body is a type expression; records and propositions are both type expressions, and `Type` unifies them | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function returning a proposition type                                                                                                                                                 | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = argument type; postcondition = return type                                                                                                                                          | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Capitalized types, lowercase functions (mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                               | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept, one notation; retain only the canonical form. Synonyms/aliases are marked `legacy`; unnecessary ones are deleted directly in the implementation rather than retained indefinitely     | The concrete list is determined by the P0.7 matrix in §10.2c                                         |

“Necessary” includes only published contracts/ABIs, migration of the existing corpus, and external
toolchains; everything else is deleted directly. Deletions are recorded as class D/breaking changes,
and baselines are regenerated in the same commit.

There is no specification-specific syntax beyond this: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see D12 in §9.8); loop invariants
use refinement variables; a proof is a function, not a separate proof language.

**Advanced-rule isolation** (not required for people writing business specifications):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading; the compiler infers it, and basic specifications do not
  require it to be written manually.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule is added? Which old rule is removed? Adding without removing = rejection.
2. Is it a local desugaring of an existing rule? Introducing new semantics = not a syntax
   optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After a new user learns one page of rules + three examples, can they write a fourth domain? After
   being given three to five in-context examples, what is the AI’s syntax/semantics pass rate?
5. Can an error message state the violated general rule + minimal counterexample + fix in one
   sentence?

**Known costs**:

- Every named specification takes two lines: proposition type + proof function; tooling sugar
  (snippet/formatter) can hide the boilerplate without changing the syntax.
- The body of `Type = { ... }` is a record or a proposition depending on its contents
  (fields/expressions); these are two forms of type expression, not two rules; canonical formatting
  aids readability.
- Refined parameters repeat the value name (`PositiveFloat(dt)`); this is the general rule
  “refinement = type family applied to a value,” not a special case; library aliases/diagnostics can
  reduce the burden.

**Metrics**: time to write the first specification, accuracy in predicting the fourth domain, number
of help queries, error rate; AI syntax/semantics pass rate, tokens, and repair rounds. Do not use
“looks good” as an acceptance criterion.

### 5.2 Equivalence Kinds and Scope

| Kind                      | Specification                           | Automation                         |
| ------------------------- | --------------------------------------- | ---------------------------------- |
| Observational equivalence | Pure functions: same input, same output | Symbolic execution/SMT/induction   |
| Trace equivalence         | Same/refined IO interaction sequence    | Session logic/coinduction; stage 6 |
| Refinement                | impl behavior ⊆ spec behavior           | Relational Hoare; stage 4          |
| Translation validation    | source ≡ IR ≡ machine                   | Compiler backend; system level     |

Choose one of three scopes: universal / bounded (business domain) / property. Stage 4 begins with
**pure functions + bounded/structural induction**; universal equivalence is extended after mature
induction templates are available.

### 5.3 Business Templates

| Business              | Specification                                            | Type-level hook                                     |
| --------------------- | -------------------------------------------------------- | --------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`  | Permutation-group action/quotient type; Money units |
| Discount/pricing      | `discount` is monotone and non-negative; total invariant | Refinement/interval; units                          |
| Inventory             | Inventory ≥ 0; deductions do not exceed quantities       | Refinement/boundaries; DB transaction protocol      |
| Reconciliation        | Sum of lines = summary; order-independent                | Permutation invariant; Σ records                    |
| Permissions/protocols | Operation sequences conform to the protocol              | Resource/protocol types (stage 6)                   |

### 5.4 Specification Cost

- Top-level specifications cannot be omitted: reference implementation, pre/postconditions, or
  properties; external parties may draft them, but a person confirms them;
- Do not annotate every line of code; add only a small number of **loop invariants/call
  contracts/resource protocols**;
- Specification line count, automatically proved proportion, and verification time are product
  metrics;
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logical formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specification can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement needs a trusted backend; translation validation moves the
backend out of the trust base by validating each compilation step rather than proving the entirety
of LLVM. This is the second use of L2 and a prerequisite for system-level design.

## 6. IO and Resources (Stage 6)

### 6.1 Resource Types

IO is not “flattening interactions into values.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` is not merely “returns String”; it declares resource state, the next protocol
step, and the payload’s domain. A value is only a projection of one protocol step.

### 6.2 Resource Hoare

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources can be composed
```

- Linear/affine: `File` is `q=1`; it cannot be copied; `ref` is a shared resource;
- Protocol: `use-after-close`, `double-close`, and `read-after-close` are type errors;
- Σ/records: dependency/witness erasure for resource fields follows RFC-027 §14.

### 6.3 Environmental Axioms and Monitoring

- File system/network/DB semantics are not in the kernel; they are registered as axioms in
  `libraries`;
- The proof conclusion is “if the environment obeys the contract, then the program’s trace satisfies
  the specification”;
- Environmental assumptions that cannot be proved use runtime monitoring/contract tests as a
  fallback; proof and monitoring complement each other;
- Axioms must not be hidden in the compiler; every environmental contract has a hash, can be
  replaced, and is auditable.

### 6.4 Concurrency

- `spawn`/`ref` require session types/dependent rely-guarantee/separation-logic extensions;
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; do them last
  in stage 6;
- Start with sequential execution, a single resource, and finite state; then add multi-resource
  frame rules; finally add concurrency.

§7 has been deleted (no LLM/external generator framework is introduced); the later numbering is
retained to avoid cross-document reference drift.

## 8. Compiler Architecture and Stages

### 8.1 New Stages

The stage table in RFC-039 is exhaustively enumerable. This design requires:

| Stage                   | Purpose                                                                         | Owner               |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates in the kernel; produce Proved/Disproved/Unproven            | L2 semantics        |
| ProofExecution          | Execute proof functions (stage 1); merge into the kernel in stage 2             | L1/L2 orchestration |

Whether to add a `Stage` variant depends on the topology and obligation ledger of
`Stage::ALL`/`ProgramKind::stages()`; manual wiring is forbidden (RFC-039 §stage contracts). Stage 1
may first place certificate checking after TypeCheck and before ProofExecution; stage 2 enumerates
it.

### 8.2 Obligation Ledger

- Audit `TypeCheckResult` fields to register whether certificates/obligations are cross-stage
  products or facts within the tree;
- Any new field must also update `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture obligation
  table; otherwise `check-obligations.py` fails;
- Stage 1 does not put certificates in `TypeCheckResult` (there is no cross-stage consumer);
  certificate checking occurs within the sema tree, avoiding an inflated obligation ledger;
- Stage 4 caching/cross-module exports are then registered as obligations.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps;
- Allow jumping to the explanation for “why does this branch not pass?”;
- Do not display tactic state;
- Diagnostics share their source with E4018/E4023; do not create a separate system.
  Diagnostics/obligations/proof status are compiler UX, not an LLM/external generator framework. CI
  accepts by sha, and failures cannot be merged.

### 8.4 Caching and Incremental Processing

- Cache certificates by `signature_hash` + proposition + Γ hash;
- Do this in stage 4; stage 1 only guarantees kernel checking and performs no caching;
- Cache invalidation must be conspicuous; do not accept “roughly compatible” caches.

## 9. RFC Revision Package

### 9.1 Principle: Primarily Modification, with Additions as a Supplement

- Modify an existing RFC in place whenever possible;
- Add an RFC only for a “new language surface/new semantic object”;
- Prefer **sub-RFCs** (027c/011c) for additions rather than opening a new top-level RFC;
- Every RFC revision must provide a basis, counterexamples, and status; it must not use SPEC as its
  basis (RFC is upstream of SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Demotion, Proof Functions

| Clause                       | Current state                                                | Revision                                                                                                                                                               |
| ---------------------------- | ------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check` input     | Three arguments (signature, certificate, proposition)        | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` references only Γ variables                                                                     |
| §4.2 `ProofStep.context`     | Certificate carries Γ without reconciling it with the real Γ | Remove the field; `GammaVar` must match an entry in Γ; certificates do not supply assumptions                                                                          |
| §4.1 `CheckVerdict`          | Risk of coexistence with existing `ProofResult`              | Public `CheckVerdict<Checked>`; implement `Result<C, ProofFailure>` as an adapter; one failure-side algebra                                                            |
| §8.1 Forbid `Unsat ⇒ Proved` | Already written                                              | Retain; acceptance is covered in §8.7                                                                                                                                  |
| §8.3 proof-producing adapter | Design                                                       | Implement in stage 2; in stage 1, `unsat` is only a `ProducerHint`, and a missing certificate reports Unproven (option B approved)                                     |
| §4.3 Proof functions         | One kind of proof term                                       | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is retained only for migration compatibility and explicitly registered as a trust assumption |
| §8.4 Budget/replay           | Design                                                       | The kernel replay-step hard limit is independent of the producer budget; exceeding it reports Unproven                                                                 |
| §4.1 `SortSpace`             | Binary Proof/Data                                            | Ternary Data/Proof/TypeLevel + space template; report an error when unresolved                                                                                         |
| §13/§14 Erasure/Σ            | Certificate/q=0/witness; per-family space                    | proof term/TypeLevel erasure; space template + TypeLevel field                                                                                                         |

**Itemized list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved option B, and the RFC-027 body has been updated according to the list;
code proceeds under P4.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Clause               | Current state                                                           | Revision                                                                                                                                                                                    |
| -------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numeric width        | `Int(w)` exists, but arithmetic/dispatch are width-insensitive          | The core recognizes only the `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules come from numeric-library signatures/axioms; verification code defaults to explicit widen |
| Implicit conversion  | Assignment sites permit Int→Float; mixed arithmetic widens to Float(64) | Verification code forbids implicit conversion; use explicit `widen`/`to_float`; narrowing must be checked                                                                                   |
| Operator types       | Whitelist fast path + interface table                                   | Write operator domain/codomain/overflow into axioms; the type checker uses axioms rather than a hardcoded widening table                                                                    |
| Path join            | `FlowSensitiveGamma` has no join                                        | RFC-027 §12 adds join/disjunctive refinement; or adds criteria for path splitting                                                                                                           |
| Unknown types        | `TypeRef("?")` fallback                                                 | Unknown types in verification code cause an error/Unproven; boundaries (FFI/reflection) define contracts                                                                                    |
| Units/quotient types | None                                                                    | Implemented as an L4 domain library, outside the RFC-011 core; the type layer supplies tags/dimension parameters                                                                            |

**Note**: the A/B choice for numeric policy (strict nominal vs. explicit widening lattice) is a
class D decision requiring user approval; first perform a type-leak audit to obtain red-state data.

### 9.4 RFC-039: Stages, Obligations, Architecture

| Clause                 | Current state                      | Revision                                                                                                                                            |
| ---------------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage table            | 12 stages; no certificate checking | Add candidates `VerificationElaboration`/`CertificateCheck`; or clearly locate certificate checking within TypeCheck                                |
| Obligation ledger      | Audit of `TypeCheckResult` fields  | If certificates/obligations cross stages, register `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep them in-tree in stage 1 where possible |
| LSP capability routing | Existing semantic index            | Add a read surface for obligations/counterexamples/failed certificate steps; use registration/consumption tests                                     |
| ProgramKind/Stage::ALL | Exhaustive enumeration             | New stages must add a variant and update topology/skip reasons; manual wiring is forbidden                                                          |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Clause          | Current state                          | Revision                                                                            |
| --------------- | -------------------------------------- | ----------------------------------------------------------------------------------- |
| Ownership model | Move/Dup/borrow tokens, SMT back-edges | Add resource logic/protocol types (stage 6); ownership becomes a resource predicate |
| IO/FFI          | No resource protocol                   | Handles/protocols/environmental axioms; `unsafe` boundary contracts                 |
| Concurrency     | High-level spawn/ref semantics         | Session types/dependent rely-guarantee; done last in stage 6                        |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add adversarial tests for certificates/kernel, mutation testing, and the test form for
  coverage certificates to the test specification;
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses the `UnprovenReason::BeyondKernel` wording and does not add a
  code-table entry;
- If a code is added, `locales/zh.json`/`locales/en.json` and the generator must be updated in the
  same change; this design phase will not do so.

### 9.7 Sub-RFC 027c: L2 Relational Specifications

**Why it is needed**: L2 needs a new **semantic object** (inter-program relations/proof
obligations), but **does not need new keywords**; the surface uses existing `Type`
families/refinements/proof functions and must not be inserted into RFC-027’s “compile-time
predicates” body. The sub-RFC preserves RFC 027’s stable contract.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords);
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation);
- Universal vs. bounded vs. property;
- Interfaces with State/Hoare/the certificate kernel;
- Relationship to translation validation/backend (interfaces only; no backend implementation).

**Decision**: the user selected option B (modification + sub-RFC 027c). **Alternative A** (adding a
chapter to RFC-027) was discussed and rejected.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                        | Options                                                             | Recommendation                                                                       | User decision required?       |
| --- | ----------------------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | ----------------------------- |
| D1  | Whether `Kernel::check` takes Γ                 | Take/do not take                                                    | Take                                                                                 | Yes (RFC semantic revision)   |
| D2  | Numeric-width policy (P1/numeric library)       | A strict nominal/B explicit lattice/C status quo                    | A in verification code + B library; the core provides only type constructors         | Yes (P1; does not block A-01) |
| D3  | Path join                                       | Disjunctive join/path split                                         | Disjunctive join by default, path split as fallback                                  | Yes (design choice)           |
| D4  | Stage 1 trust for proof functions               | Bool execution/must be a proof term                                 | Migration-period Bool compatibility + explicit registration; proof term for new code | Yes (trust assumption)        |
| D5  | L2 carrier                                      | 027c/merge into 027                                                 | **Decided: B (027c)**                                                                | Decided                       |
| D6  | Top-level specification form                    | Two-sided equality/argument+return refinement/both                  | Two-sided equality + postcondition refinement first                                  | Yes (semantic choice)         |
| D7  | SMT demotion                                    | Demote immediately/wait for adapter                                 | Measure first, then demote                                                           | Yes (class D)                 |
| D8  | Whether certificates cross stages/are cached    | Stage 1 in-tree/directly cross-stage                                | In-tree in stage 1; cached in stage 4                                                | No (engineering)              |
| D9  | Π/Σ core carrier                                | 011c/040/merge into 011                                             | **Decided: A (011c)**                                                                | Decided                       |
| D10 | Order of Π/Σ core and verification layer        | Core first/parallel prototype/migrate later                         | **Decided: parallel (A/B/C)**                                                        | Decided                       |
| D11 | SMT trust strategy                              | Small kernel+certificates/validated solver+translation/hybrid       | A small kernel+certificates by default; B/C later                                    | Yes (TCB trade-off)           |
| D12 | Whether the specification surface adds keywords | Add theorem/requires/ensures/Prop/by / use only existing constructs | **Decided: no new keywords** (Type families/refinements/proof functions)             | Decided                       |

**Boundary of D2**: the Π/Σ core treats `Int(w)`/`Float(w)` only as distinct type constructors and
provides reducible `Nat`/`Int` and `add`/`mul` terms to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules are provided by the numeric library’s
`LibraryRef`/axioms; the core does not implement an arithmetic decision procedure. D2 belongs to P1
type precision and does not block A-01.

### 9.9 Sub-RFC 011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011’s existing “generics/value
dependence” body; merging it would make RFC 011 unreadable and difficult to review.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activate `DepFn`; reuse Σ records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                      | Assessment                                                                                                            |
| ------ | ----------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| A      | Revise RFC-011 + sub-RFC 011c | Recommended; follows the same logic as 027c; RFC 011 retains generics/value dependence, and 011c carries the Π/Σ core |
| B      | New top-level RFC-040         | Clean but a new top-level RFC; overlaps RFC 011’s authority                                                           |
| C      | Merge everything into RFC-011 | Overloads RFC 011; difficult to review                                                                                |

**Decision**: A (011c). As with 027c, RFC 011 retains generics/value dependence, while 011c carries
the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: one declarative sentence per item; check it off when complete; numbers are used for
commits/issues; design rationale is in §1–§9, and stage details are in §10.1–§10.10. Completion =
deliverable + corresponding tests/documentation + gates pass; acceptance details are not repeated
here. Progress: 22/63 (P0-00 through P0-03, A-01 through A-10, B-01 through B-05, M1, M2, and M3 are
complete).

#### P0 Contracts and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The trade-off boundaries for D1–D12 are in §9.8.

#### A Π/Σ Core (P0.5/P0.6)

- [x] A-01 Define the core Term/Type/Context/Proof representations.
- [x] A-02 Implement Π/Σ/universes/cumulativity checking.
- [x] A-03 Implement defeq (βδι/η/recursive functions).
- [x] A-04 Implement bidirectional elaboration/metavariables/implicit arguments.
- [x] A-05 Connect the `DepFn`/`MonoType`/HM migration interface.
- [x] A-06 Build Π/Σ core tests and corpora.
- [x] A-07 Implement inductive families/recursive functions/pattern matching.
- [x] A-08 Implement proof terms/`space`/erasure.
- [x] A-09 Move termination/positivity/universe checking into the kernel.
- [x] A-10 Run adversarial/mutation tests.

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [x] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [x] B-02 Implement record patterns and exhaustiveness.
- [x] B-03 Incorporate GATs/conditional types/type families/Σ into 011c.
- [x] B-04 Delete unnecessary legacy aliases.
- [x] B-05 Establish canonical formatting and example corpora.

#### Milestone M3

- [x] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [ ] C-01 Run an obligation-generation/kernel-skeleton prototype over the existing subset.
- [ ] C-02 Validate three-rule specifications in the prototype.
- [ ] C-03 Build type-leak red-state use cases.
- [ ] C-04 Build a prototype diagnostics/proof-status interface.

#### P1 Type Precision

- [ ] P1-01 Fix numeric width and operator result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path-join join/disjunction.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type use cases and go from red to green.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interface.
- [ ] P2-02 Connect proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Connect LogicSignature axioms/libraries.
- [ ] P2-04 Connect Γ/Assumption/ModelCheck.
- [ ] P2-05 Demote SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forgery/tampering/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.

#### P3 Path State

- [ ] P3-01 Connect the three State projections.
- [ ] P3-02 Add branch join/disjunction.
- [ ] P3-03 Connect loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classification checks over the corpus.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface.
- [ ] P4-02 Write reference/optimized implementations.
- [ ] P4-03 Check pure functions/bounded domains/structural induction.
- [ ] P4-04 Pass one business-equivalence theorem end to end.
- [ ] P4-05 Measure specification lines/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice work on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare/frame rules.
- [ ] P6-03 Build environmental axioms/runtime monitoring.
- [ ] P6-04 Run sequential single resource → multiple resources → concurrency.
- [ ] P6-05 Build rejection use cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a system-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build the canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof status.
- [ ] X-03 Build example corpora and toolchain examples.
- [ ] X-04 Connect CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review each stage against the rule budget.

### 10.1 Stage Summary

| Stage                                           | Tasks                                                                                                                                     | Dependencies  | Acceptance                                                                                                                                            | Risk                   |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| P0 Contracts and measurement                    | Finalize this document; red-state use cases for the type-leak audit; RFC-027c/011c revision drafts                                        | —             | Decisions D1–D12 have conclusions; the audit has a failure list/classification                                                                        | Decision delays        |
| P0.5 Π/Σ core skeleton                          | Π/Σ, universes, defeq, elaboration; activate `DepFn`; `MonoType`/HM migration interface                                                   | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus migration is classified                                                       | Largest work unit      |
| P0.6 Inductive families/proof terms/termination | Inductive families/recursive functions/proof terms/termination/positivity/erasure                                                         | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                                    | Research-grade         |
| P1 Type precision (on the Π/Σ core)             | Numeric width/implicit conversion/path join/unknown; red→green; baselines                                                                 | P0.5, D2/D3   | Red-state use cases turn green; no regressions in legitimate programs (or item-by-item class D decisions); numeric width follows the library strategy | Destructive            |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom library; SMT demotion; adversarial tests | P0.5/P0.6, P1 | Proof terms type-check; forged/unregistered axioms are rejected; no bypass to `Proved`                                                                | Larger trust surface   |
| P3 Path state                                   | State/join; branch disjunction; loop-invariant interface; connection to P1/P2                                                             | P1, P2        | Refinements survive after an `if`; loop invariants can be checked; no corpus drift or classified drift                                                | State explosion        |
| P4 L2 slice                                     | Type families/refinements/proof functions; ref/opt; pure functions+bounded domains/structural induction; certificate kernel; metrics      | P2, P3        | One business-equivalence theorem passes; specification lines/automatic proof rate/verification time are measured                                      | Specification cost     |
| P6 IO/resources                                 | Resource types/protocols/frames/environmental axioms; sequential single resource → multiple resources → concurrency                       | P2, P3        | Type errors such as use-after-close; environmental contracts are auditable                                                                            | Concurrency is hardest |
| P7 Domain libraries                             | Business (Money/permutations)/system (resources)/simulation (tensors/units/conservation)                                                  | P4, P6        | One vertical slice per domain; measurements                                                                                                           | Scope creep            |

### 10.1a Parallel Tracks (Decided)

D10 selects parallelism. There are three tracks:

| Track                                                         | Contents                                                                                            | Start/end | Merge point                                    |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | --------- | ---------------------------------------------- |
| A Π/Σ core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                      | P0 →      | M2 core MVP                                    |
| B Specification–implementation reconciliation/basic usability | Make generic constraints/record patterns usable; incorporate GATs/conditional types/type families/Σ | P0 →      | M1 boundaries; M3 basic usability              |
| C Verification-layer prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype on the existing subset          | P0 →      | Connect to the kernel after M2/M3; M4 L2 slice |

Merge points:

- M1: the trade-off boundaries for D1–D12 are in §9.8; D2 belongs to the P1 numeric-library
  strategy;
- M2: the Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and track C migrates to the core;
- M3: basic usability (generic constraints/record patterns) passes; A/B are aligned;
- M4: the kernel + L2 slice work on the core.

The tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring a
“spec-only feature” into a merge.

P5 has been deleted (no LLM/external generator framework is introduced); the P6/P7 numbering is
retained.

### 10.2 P0: Contracts and Measurement

Deliverables:

- This document (design outline) finalized;
- RFC-027 revision list (Γ argument, SMT acceptance criteria, proof-function trust);
- RFC-011/010/SPEC revision drafts (numeric/path/unknown);
- RFC-011c draft (Π/Σ core);
- RFC-039 stage/obligation revision draft;
- Conclusions for decision table D1–D12.

Not doing: production-code changes; only temporary patches/measurements in scratch batch trees.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ type representation and checking; activate `DepFn`; `MonoType`/HM migration interface;
2. Universes/cumulativity/`space`/proof irrelevance;
3. Definitional equality (βδι/η/recursive functions); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit arguments/error messages;
5. Tests: dependent functions/pairs, universes, defeq; classify migration of the existing corpus.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; no breakage of the existing corpus (or item-by-item approval).

### 10.2b P0.6: Inductive Families, Proof Terms, Termination

Tasks:

1. Inductive families/recursive functions/pattern matching (Vec/Eq/Fin/List);
2. Proof terms/`space`/proof irrelevance/erasure;
3. Move termination/positivity/universe checking into the kernel;
4. Interface with the RFC-027 kernel/axiom library.

Acceptance: inductive families/recursive functions work end to end; proof terms are checked;
termination/positivity/erasure criteria; adversarial tests.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every type-system spec feature × specification section × implementation
   location × test × target stage;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps;
3. Record patterns: parser/checker/exhaustiveness; make usable from scratch;
4. GATs/conditional types/type families/Σ: incorporate into 011c; explicitly defer/delete anything
   that cannot be incorporated;
5. Rules: 011c must not add spec-only features; every feature must have an implementation and
   acceptance plan.
6. Canonical/legacy/deletion: choose the canonical form for every synonym/alias; delete unnecessary
   legacy forms directly; record deletions as class D.

Acceptance: complete matrix; generic constraints/record patterns pass end to end; GATs/conditional
types/type families/Σ have destinations; no spec-only features.

### 10.3 P1: Type Precision (on the Π/Σ Core)

Work on the Π/Σ core’s defeq/elaboration; no longer assume the old HM/`MonoType` representation.

Tasks:

1. Numeric width: `Int32+Int64` in both orders, `Int32*Int32`, `Mod`, `Float32+Float64`,
   `Int+Float`; go from red to green first;
2. Implicit conversion: Int→Float at assignment sites; explicit `widen`/`narrow`;
3. Path join: `y >= 0` after `y = if x > 0 { x } else { -x }`; disjunctive join or path split;
4. Unknown: `TypeRef("?")` causes an error/Unproven in verification code; FFI contracts;
5. Nominal types: mixing `UserId`/`OrderId`, `Int`/`Count`.

Acceptance: every red-state use case goes from red to green; no regressions in legitimate programs
(item-by-item class D decisions); corpus/IR baselines regenerated in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. Kernel = dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` as the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environmental contracts);
3. Retain `Certificate`/`ProofStep` as a transition mechanism for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/budget overruns; removal of the kernel must fail.

Acceptance: proof terms type-check; forged/unregistered axioms are rejected; no bypass to `Proved`;
SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 updated; class D behavior changes
receive approval.

### 10.5 P3: Path State

Tasks:

1. Unified interpretation of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunction; kill/barrier rules;
3. Loop-invariant interface (supplied by a person/tool; the compiler does not guess);
4. Connection to Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements survive after a join; loop invariants can be checked; unknown is not treated
as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimal specification surface (Type families/refinements/proof functions; no new keywords);
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure functions/bounded domains/structural induction;
4. Proof-term/certificate kernel checking;
5. Metrics: specification lines/automatic proof proportion/verification time.

Acceptance: one business-equivalence theorem passes; failures produce counterexample/obligation
diagnostics; nothing passes silently.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare/frame rules;
3. Environmental axiom library/runtime monitoring;
4. Sequential single resource → multiple resources → concurrency.

Acceptance: use-after-close/double-close/protocol ordering is rejected by types/proofs;
environmental contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- System: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Build only one vertical slice per domain; do not use “a complete domain library” as stage
acceptance.

### 10.10 Do Not Do This Now

- Lean’s mathematical library, tactic ecosystem, or full mathlib (not a general theorem prover);
- Complete IO/concurrency Hoare logic (stage 6);
- Core implementations of groups/quotient types/units/physics/simulation (touch them only when
  building domain-library slices);
- Native backend/translation validation (a separate system-level effort);
- Mathematical formalization not required for program verification.
- No LLM/external generator framework is introduced; code/specifications/proofs generated by LLMs or
  tools are merely external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel soundness

| Test                                                           | Expected                              |
| -------------------------------------------------------------- | ------------------------------------- |
| Tamper with a certificate step conclusion                      | Unproven                              |
| Proof term has the wrong type                                  | Unproven                              |
| Unregistered axiom/library entry                               | Unproven                              |
| Replace signature_hash                                         | Unproven                              |
| Unregistered rule                                              | Unproven                              |
| Certificate carries a fake Γ / Assumption is not in the real Γ | Unproven                              |
| Sat model does not satisfy the negated proposition             | Unproven (must not be Disproved)      |
| Exceeds the replay-step limit                                  | Unproven                              |
| Valid certificate                                              | Proved, and `checked` is reproducible |

Adversarial tests must include “red before green” evidence; removing the kernel must fail (mutation
testing).

### 11.2 Type Precision

- Numeric: both operand orders, widths, mixed types, `Mod`, `Float32/Float64`;
- Path: disjunction/refinement after a join;
- Unknown: rejected by verification code;
- Nominal: mixed types are rejected/explicitly converted.

### 11.3 End to End

- A business-equivalence theorem (P4) passes;
- Specification lines/automatic proof proportion/verification time/false-positive rate are measured;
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

- P1/P2 behavior changes (width rejection, SMT-only becoming Unproven) are class D: user approval +
  baseline regeneration in the same commit + manual diff review;
- Corpus/IR snapshots must not be changed merely because they “turned red”; classify first, then
  change them;
- Do not delete tests to turn them green; test retirement passes three gates (clause/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Description                                                                               | Mitigation                                                                                           |
| -------------------------------------- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence cannot be automated for arbitrary programs                          | Restrict to fragments/bounded domains/properties; Unproven rather than arbitrary verdicts            |
| Specification bottleneck               | Formalizing business intent is costly; an incorrect specification yields incorrect proofs | External drafting + human confirmation; reference implementations lower the barrier                  |
| Trust chain                            | The kernel is trusted, but the interpreter/backend/environment are not covered by proofs  | Explicitly register them in stage 1; use proof terms in stage 2; system-level translation validation |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade   | Stage P0.5/P0.6; begin with Π/Σ/defeq/elaboration; defer inductive families/proof terms              |
| Performance                            | Certificate generation/replay/caching may slow compilation                                | Budgets/incremental processing/caching; start with small fragments                                   |
| Errors in external proof generation    | External proofs are outside the TCB by default                                            | The kernel rejects them; diagnostics guide repair; no silent acceptance                              |
| Incorrect axioms                       | An incorrect axiom makes a proof meaningless                                              | manifest/hash/audit; small kernel; split axioms by domain                                            |
| Scope creep                            | Business/system/simulation/groups/units all look desirable                                | One core, multiple libraries; one vertical slice per stage                                           |
| Specification–implementation inversion | Specifications run ahead of usable foundational features                                  | Comparison matrix in §10.2c; parallel track for basic usability; 011c adds no spec-only features     |
| RFC process                            | Reviewing/revising/adding RFCs has a cost                                                 | Start with 027c/011c; primarily modify                                                               |

### 12.2 Open Questions

1. Should the top-level specification begin with `impl ≡ ref` or pre/postconditions? (D6)
2. What is the shape and trustworthiness of a “coverage certificate” for bounded validation?
3. How is the size of disjunctions at path joins controlled (pruning/abstraction)?
4. How are typed proof terms for proof functions made compatible with existing `Bool` proof
   functions?
5. Who maintains environmental axioms for resources/IO, and how are they versioned?
6. When and through what interface do groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module exports (stage 4)?
9. Is the Π/Σ core carried by 011c or 040? (D9)
10. What is the stage order of the Π/Σ core and verification layer: core first/parallel
    prototype/migrate later? (D10)
11. SMT trust strategy: small kernel+certificates / validated solver+translation in the TCB /
    hybrid? (D11)

### 12.3 Unverified

- The existing behaviors cited in this document (width merging, path joins, `TypeRef("?")`, blind
  trust in SMT, and proof-function execution) all come from repository searches/readings; P0’s audit
  must reproduce them on the frozen revision, and this document must not be treated as an empirical
  conclusion.
- RFC clause line/section numbers follow the current `dev` body; recheck them before revising.
- Performance/coverage figures have not been measured before P4, and no targets should be fixed in
  advance.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                        |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | Path conditions + refinements + resource assertions at a program point                                                                                         |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                    |
| Spec               | pre/post, two-sided equality, invariants (expressed with Type families/refinements)                                                                            |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                        |
| Producer           | A component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply an unreliable implementation |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                        |
| CheckedCertificate | A certificate validated by the kernel                                                                                                                          |
| VC                 | Verification condition                                                                                                                                         |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                   |
| Γ/Ω/Ρ              | Path conditions/refinement map/resource assertions                                                                                                             |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                       |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                  |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                            |
| Proof term         | An inhabitant of a proposition; Curry-Howard                                                                                                                   |
| elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                        |
| defeq              | Definitional equality after βδι/η/recursive-function reduction                                                                                                 |
| Universe           | Type_n (internal levels); prevents Girard’s paradox; propositions and data share universes, distinguished by the `space` reading                               |
| Erasure            | Proofs/compile-time items do not enter the runtime                                                                                                             |

Code, specifications, and proofs written by LLMs, tools, or people are external inputs, not compiler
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

Acceptance points: same currency; non-negative; discount range; equivalence before and after
optimization; proof-term/certificate kernel checking.

> It has been decided not to add new keywords: specifications use `Type` families + proof functions;
> the current syntax follows RFC-027 §4.3.

### 13.3 Document Map

| Document                                                                                                        | Purpose                                |
| --------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Proof pipeline/kernel/Σ/termination    |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings/value dependence/Σ |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax/universes          |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four layers/stages/obligations         |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Ownership/borrow proofs                |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Testing/gates                          |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | Type-system specification              |
| [01-architecture](../architecture/01-architecture.md)                                                           | Layers/stages/obligations              |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-fix routing          |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                   |
| [coding-rules](../coding-rules.md)                                                                              | Coding rules                           |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                    |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinements), `layers/equivalence.rs` (equivalence), `judgement.rs` (judgment points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (stages), and
`src/driver/obligations.rs` (obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category           | Files/directories                                                                     | Changes                                                                             |
| ------------------ | ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| Π/Σ core           | Type representation/checker/elaboration                                               | Π/Σ/universes/defeq/inductive families/proof terms/erasure; `MonoType`/HM migration |
| Kernel             | `src/frontend/core/sema/kernel/`                                                      | Add: signature/certificate/check/rules/tests/README                                 |
| Proof types        | `src/frontend/core/sema/proof/`                                                       | `CheckVerdict`; certificate/proposition types; Γ argument                           |
| Refinement layer   | `src/frontend/core/sema/layers/predicate.rs`                                          | Integrate the kernel; demote SMT; ModelCheck                                        |
| Path state         | `assumptions.rs`, `checker/refinement.rs`                                             | join; State interpretation; loop invariants                                         |
| Basic usability    | parser/checker/pattern matching                                                       | Generic constraints end to end; record patterns; exhaustiveness                     |
| Numeric precision  | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs` | Nominal width; explicit widening; operator axioms                                   |
| Unknown types      | `types.rs`, `checker/interface.rs`, IR/lowering                                       | Tighten `TypeRef("?")`; FFI contracts                                               |
| L2                 | Syntax/frontend/checker                                                               | Type families/refinements/proof functions; vertical slice                           |
| Diagnostics        | `codes/e4xxx.rs`, `locales/*`                                                         | Reuse E4018/E4023; add codes if necessary                                           |
| Stages/obligations | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                           | Register new stages/obligations                                                     |
| Tests              | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                           | Adversarial/mutation/end-to-end                                                     |
| Baselines          | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                  | Regenerate class D changes in the same commit                                       |
| Documentation      | RFC-027/011/010/039, SPEC, this design                                                | Revise/add 027c/011c                                                                |

### 13.5 Non-goals and Follow-up

After this design is complete, the following work units are out of scope:

- Complete Hoare logic for IO/concurrency/ownership;
- Native backend/translation validation/system level;
- Group/quotient/unit/physics/simulation domain libraries;
- Lean’s mathematical library/tactic ecosystem (not a general theorem prover).

---

## 14. Conclusion

The core of this design can be stated in one sentence: **programs are state transitions, types are
path-sensitive state predicates, specifications are relations, certificates are checked by a small
kernel, SMT/proof search is outside the TCB by default, conclusions require certificates, and
verified producers may be promoted.** It uses complete Π/Σ as its language foundation and combines
types/proofs/program logic/ownership/automation into an auditable acceptance compiler. It is not a
Lean clone; its differentiators are program logic and acceptance engineering.

Priority: **Π/Σ core first, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** In engineering terms, work proceeds along
parallel tracks: A Π/Σ core, B specification–implementation reconciliation/basic usability, and C
verification-layer prototype. M1 boundaries land first to avoid “specification promises >
implementation availability.” No stage uses “a stronger design” as its selling point; acceptance is
based on “certificates pass through the kernel, diagnostics are repairable, and types lose no
information.”

This document is a design outline; RFC revisions use Section 9 as the checklist, and implementation
follows Section 10 as the roadmap. The next step is the Π/Σ core (starting with A-01 in §10.0 and
RFC-011c).
