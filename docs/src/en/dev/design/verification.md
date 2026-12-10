---
title:
  'Core Verification Design Outline: Π/Σ, Path-Sensitive Hoare Logic, Certificate Kernel, and
  Program Equivalence'
description:
  'An acceptance-oriented compiler: Π/Σ core, state model, certificate kernel, program-equivalence
  specifications, and implementation roadmap'
---

# Core Verification Design Outline

> This is a design outline, not the body of an RFC or a task ledger. Semantic decisions are governed
> by RFC revisions; task contracts are governed by issue / AgentTeams.
>
> Authority chain: RFC (basis) → SPEC / design documents. This document proposes revisions to
> RFC-027, RFC-011, RFC-010, and RFC-039, carries the new surfaces in sub-RFCs 027c/011c, and
> provides an implementation roadmap. See Section 9 for the revision list and Section 10 for the
> implementation roadmap.

## 0. Summary

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by humans, tools, or optimizers; the compiler translates programs into
path-sensitive state transitions, automatically generates proof obligations, hands those obligations
to a producer outside the TCB (symbolic execution, SMT, proof search) to find certificates, and has
a small kernel, `Kernel::check`, replay them step by step. Specifications are relations between
states: `pre/post`, `impl ≡ ref`, `invariant`. Ownership, IO, units, and group actions are all
domain libraries over the same set of state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination/erasure.
The verification layer (path-sensitive Hoare logic, the certificate kernel, and program equivalence)
is built on this core. It is not a Lean clone: its differentiation lies in program logic and
acceptance engineering, not in the core calculus, although the core calculus is a necessary
prerequisite. It addresses five concrete problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications/proof
   terms;
1. The trust root for proofs is SMT’s `unsat`, rather than certificates;
2. Types lose information in four places: numeric width, implicit conversion, path joins, and
   unknown types;
3. There is only single-program refinement, with no equivalence between programs;
4. There is no structured acceptance-diagnostic and repair loop.

Success criterion: a business theorem of the form `impl ≡ ref`, given a specification and axioms, is
proved by a certificate checked by the kernel; an SMT/proof-search conclusion does not constitute
`Proved`; type vulnerabilities have red-state test cases and a taxonomy; and diagnostics can guide
external repairs.

## 1. Problems

### 1.1 The acceptance gap for automatically generated code

The cost of code generation is falling, while the cost of acceptance is rising. Testing is
probabilistic: it can only show that “this set of inputs did not trigger an error,” not that “all
inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but cannot
rule out business semantics, units, numeric boundaries, or information lost after path joins.

Typical defects in automatically generated code do not lie in “syntax/method names,” but in four
classes of information-loss points:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and an
  operator’s result type varies with operand position;
- Path insensitivity: refinements within branches are lost after joining, leaving only the declared
  type after `if`;
- Unknown/dynamic: the IR result type falls back to `TypeRef("?")`, and FFI returns opaque handles;
- Proof trust: SMT’s `unsat` is directly treated as `Proved`, with no certificate and no kernel.

These are not abstract complaints that “types are not strong enough”; they are concrete
inconsistencies in judgment criteria that can be identified in the repository.

### 1.2 The four information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` directly returns the **left operand’s** type for `Int(_) + Int(_)`; it
  likewise returns the left operand’s type for `Float(_) + Float(_)`.
- The operator interface’s built-in scalar matching compares by “variant” and is width-insensitive;
  `Int(32)` and `Int(64)` are treated as the same at dispatch.
- The `unify` operation in `TypeConstraintSolver` in turn requires `n1 == n2` for `Int(n1)` and
  `Int(n2)`.
- The consequence of these three inconsistent criteria is that `Int32 + Int64` is accepted and the
  result type may be `Int32`; `Int64 + Int32` may be `Int64`; and `a + b` may have a different type
  from `b + a`. Mixed `Int + Float` always returns `Float(64)`, losing `Float32`. Assignment sites
  also permit implicit widening from `Int → Float`.

This is direct evidence that “two kinds of int are not one kind” and “`+-` changed.” It is not a
style issue; the type domain is broader than the business domain.

#### 1.2.2 Refinements are lost at path joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within a branch are removed by depth at `exit_scope`; the state after the join has no “disjunction”
representation. Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path
```

Path sensitivity exists only inside an individual branch and does not cross a join. This is a common
source of code that “looks correct but gets the boundary wrong” in automatically generated code.

#### 1.2.3 Unknown-type fallback

The `expr_result_types` field in `TypeCheckResult` falls back to the explicit unknown `TypeRef("?")`
on the IR side whenever the result type of a call cannot be determined. This is not the source
language’s `Any`, but it is the compiler’s internal “any hole”: after receiving an unknown type, the
IR/backend can only handle it conservatively or dynamically.

FFI’s `ExternRef`/`LibraryRef` are opaque handles with no current contract, ownership, or lifetime
proof. If reflection (the RFC-033 draft) is implemented, it will open another dynamic surface.

#### 1.2.4 Proof trust

- The failure algebra contains only `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `layers/predicate.rs` maps `try_implication` directly from `SMTResult::Unsat` to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time as `Bool` (`proof_execution.rs`), rather than being
  proof terms replayed by the kernel.
- RFC-027’s contract is “producer submits proof/certificate → kernel replays it → verdict is
  determined.”

#### 1.2.5 Specification–implementation inversion

The specification already includes GAT (§6.2), conditional types (§8.1), type families (§8.2), and
dependent record types Σ (§8.3); however, foundational usability has not been aligned:

- No production implementation of record patterns can be found in `src/` (`Pattern::Record`/record
  pattern have zero matches); record destructuring in the specification/examples therefore cannot be
  promised as a usable feature.
- Generic constraints (`T: Add`) have corpus/test coverage, but it is incomplete
  (cross-module/record-field/nested constraints and other cases; the historical boundaries are
  described in #511/#519).
- Result: the specification promises more type features than users can actually use. This is a
  credibility problem, not merely a case of “documentation running ahead.”

The Π/Σ core is to absorb GAT/conditional types/type families/Σ, but it must proceed bottom-up:
first make generic constraints/record patterns usable, then add GAT/conditional types/type
families/complete Π/Σ. 011c must no longer include “spec-only” features; every feature must have an
implementation/acceptance plan (see the comparison matrix in §10.2c).

### 1.3 Coverage and gaps in the existing RFCs

| RFC                                                                                                             | Covered                                                                                          | Gaps required by this design                                                                                                 |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdicts, certificate/kernel design, SMT outside the TCB by default, Σ, termination | Kernel not implemented; three-argument `check` does not take Γ; no inter-program equivalence; proof-function trust undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ        | No complete Π/Σ/inductive families/proof terms; no numeric/path/unknown precision policy                                     |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                             | Surface for numeric nominal types/units/quotient types                                                                       |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                             | Placement of verification stages/certificate obligations/L2 specification elaboration                                        |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                                 | Resource logic/IO protocols/environmental axioms                                                                             |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                          | Adversarial test forms for certificates/kernel                                                                               |

Conclusion: the existing RFCs are sufficient to carry the skeleton of a “proof pipeline,” but not
the complete design of “path-sensitive Hoare logic + program equivalence + type precision.” The
approach must be **primarily modification, with additions as a supplement**: rewrite RFC-027 for the
kernel/Γ/SMT demotion/proof-function trust; rewrite RFC-011/010/SPEC for numeric/path/unknown
precision; rewrite RFC-039 for stages/obligations; use sub-RFC 027c for L2 relational
specifications; and use sub-RFC 011c for the complete Π/Σ core (see §9.9).

### 1.4 Design goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/pairs/inductive families/proof
   terms/universes/defeq/elaboration/termination/erasure; it is the language foundation for the
   verification layer.
1. The kernel is the sole exit point for `Proved`; SMT/proof search only produces candidate
   certificates or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins preserve
   disjunctive information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence can be
   written and checked.
4. Type precision is sufficient to support those specifications: no gaps in numeric, nominal, path,
   or unknown information.
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification–implementation consistency: every spec feature of the type system has an
   implementation/acceptance plan; there are no spec-only features.

**Non-goals (this phase)**

- Complete Hoare logic for IO/concurrency/ownership (pure functions, sequential execution, and a
  single resource come first);
- Native backends/translation validation (to be designed at the system level);
- Group/quotient/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works);
- Lean’s mathematics library/tactic ecosystem/full mathlib; not a general-purpose theorem prover;
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by
  LLMs/tools are merely external inputs.

The Π/Σ core is a necessary investment, not an end in itself of making the system “stronger”; the
goal is program acceptance.

## 2. Core Model

### 2.0 Dependent Type Core (Π/Σ): The Language Foundation

The verification layer is not built on air: it needs a language core capable of expressing
“propositions/proofs dependent on values.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Contents                                                                                         | Relationship to the existing code                                          |
| ---------------------- | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------- |
| Π type                 | `(x: A) -> B(x)`; dependent functions; application; βη                                           | `DepFn` is a dormant seed; `Fn` does not support dependent return types    |
| Σ type                 | `(x: A, B(x))`; dependent pairs; projections; Σ records                                          | Reuse `record_model`/Σ records; extend `Struct`                            |
| Inductive family       | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursors/pattern matching                           | `Enum`/`Struct` are ADT subsets; inductive families/recursors are required |
| Universe               | `Type_n` (internal levels); cumulativity; proof irrelevance                                      | `UniverseLevel` is a seed; complete checking is required                   |
| Definitional equality  | βδι, η, recursor computation; normalization/convertibility                                       | `defeq`/`normalize` are seeds; complete type-level support is required     |
| Proof term             | Proposition = type; proof = inhabitant; erasure                                                  | RFC-027’s `Certificate` is transitional; the target is a proof term        |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, error messages           | Existing HM inference must be migrated or coexist                          |
| Termination/positivity | Structural recursion/well-founded recursion; positivity of inductive families; universe checking | A termination layer exists; it must be internalized                        |
| Erasure                | Proofs/compile-time items do not enter the runtime layout                                        | Σ witness erasure exists; the entire core is required                      |

**Why completeness is required**:

- L2 specifications need value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which a
  restricted subset cannot express;
- Proposition = type and proof = term are necessary for the kernel to check proof terms rather than
  merely trusting steps/solver conclusions;
- Resources/protocols/units/group actions need dependent types to carry them (such as file-handle
  state, currency units, or vector lengths); these are things the Π/Σ core must be able to express.
  The specific domain-library rules live in L4; the core does not implement domain theory.
- The unified term world (RFC-027 §4) requires types/propositions/proofs/programs/resources to share
  one term system.

**Costs**:

- Replacing/extending HM inference, monomorphization, and the `MonoType` representation; activating
  `DepFn` and reusing Σ records;
- Elaboration/defeq/termination/universes/inductive families are research-grade engineering;
  performance and error messages are long-term work;
- Existing corpora/tests must be migrated and classified; this is not “adding a feature,” but
  replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core provides the **language/proof terms**; the verification layer provides the **program
  logic** (State/Hoare/specifications/certificates);
- Kernel = dependent type checker; `LogicSignature` = axioms/library interface; SMT/proof search
  produces proof terms/lemmas;
- Path-sensitive Hoare logic can be encoded as a logic within dependent types (proposition = type),
  or as an independent judgment + proof term; either way, the kernel checks it.

### 2.1 Four Concepts

| Concept     | Semantics                                                           | Carrier                                                                |
| ----------- | ------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| State       | A program point’s path condition + refinement + resource assertions | `Γ`, `Ω`, `Ρ`                                                          |
| Transition  | `{P} stmt {Q}`; composition of sequence/branch/loop/call/IO         | Hoare rules                                                            |
| Spec        | A relation between initial/final states, or between two programs    | `pre/post`, two-sided equality, invariants (Type families/refinements) |
| Certificate | A proof term/derivation sequence (a proof term under Π/Σ)           | `Kernel::check` type checking                                          |

There are two engines: the **Producer** (symbolic execution/SMT/proof search, outside the TCB) and
the **Kernel** (the sole trust component). There is one loop: **diagnose → repair → re-accept**.

```
Program ──elaborate──▶ Obligations + candidate certificates
                        │
              producer (outside the TCB)
                        │
                        ▼
              Kernel::check(signature, proof_term, proposition, Γ)
                        │
          ┌─────────────┼─────────────┐
          ▼             ▼             ▼
       Proved(checked) Disproved(model) Unproven(reason)
          │             │             │
     Compile passes  Compile error   Add evidence/repair
```

### 2.2 State: Path Condition + Refinement + Resource Assertions

The semantic definition of State is:

```
State = (Γ, Ω, Ρ)
Γ : Path condition (conjunction of Boolean propositions)
Ω : Refinement map (variables/fields/items → constraints)
Ρ : Resource assertions (ownership/handles/protocol states)
```

- `Γ` contains facts established on the current control-flow path; its sources are branch guards,
  `assert`, `match` patterns, and injections within evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` is an extension for resources/IO; it may remain empty before Stage 6.
- State is a semantic object; an implementation need not materialize an object for every line. A
  symbolic executor maintains `(Γ, symbolic state)`, and State is the way it is read.

**Join**: the exit state of a branch `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = Merge by variable: retain constraints common to both branches; retain differing constraints as a disjunction
Ρ_out = Resource assertions must agree on both sides; disagreement is an error (a resource cannot “sometimes exist and sometimes not”)
```

**Path split**: when disjunctive expressiveness is insufficient (for example, when exact integer
intervals are required), split the state by branch/guard and prove the same goal separately. Path
splitting is an exactness fallback, not the default; by default, disjunctive joins control state
growth.

**Evidence barrier**: function bodies/closure bodies/`spawn` bodies are barriers; facts from outside
the body do not enter it, and facts from inside it die when it exits. The current
`FlowSensitiveGamma` already has a barrier concept; this design promotes it to an explicit State
rule.

**Kill set**: when assigning to a `mut` variable, kill all Γ facts that refer to that variable; this
is conservative but sound. Path sensitivity does not mean “remembering every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of every statement is a state transition:

| Statement                    | Rule (summary)                                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Assignment `x = e`           | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts dependent on `x`                                       |
| Sequence `s1; s2`            | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                |
| Branch `if c {s1} else {s2}` | Prove each branch separately; use the join from §2.2 at the exit                                             |
| Loop `while c {s}`           | Requires an invariant `I`: `I ∧ c ⇒ wp(s, I)`, `I ∧ ¬c ⇒ Q`; termination proved separately (variant/measure) |
| Call `f(a)`                  | Use `f`’s `pre/post` contract; arguments satisfy `pre`, and the return value satisfies `post`                |
| IO `read(f)`                 | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (Stage 6)                        |
| `unsafe`/FFI                 | Boundary contract + runtime validation; must not silently cross in verified code (Stage 6)                   |

**Forward vs. backward**: by default, use the **strongest postcondition (SP)** for path-sensitive
inference because it directly produces State; when the goal is a postcondition, use the **weakest
precondition (WP)** to generate obligations. The two are equivalent; the choice depends on which
side is easier to automate. Do not invent a second semantics.

**Obligation generation**: every transition point generates a verification condition (VC); a VC is a
proposition handed to the producer to find a certificate; if the producer cannot produce one, the
result is `Unproven`, and it must not be silently accepted. Loop invariants/call contracts/resource
protocols are VC inputs; when missing, they must be supplied by a human/tool rather than guessed by
the compiler.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimal specification surface (current RFC-027 syntax: propositions are types, proofs are
functions; pre/post use refinement types) is:

```
# Proposition/proof (RFC-027 §4.3)
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# Precondition: parameter refinement (RFC-027 §10)
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# Postcondition: return value depends on a refinement (RFC-027 §10)
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

The proposition body of `CheckoutOptEquiv` contains business-function calls and therefore belongs to
the 027c relational propositions; current RFC-027 covers only data refinements such as
`Positive`/`Sorted`. The decision is **not to add keywords**: specifications use `Type`
families/refinements/proof functions; under Π/Σ, proposition = type and proof = term.

**Scope**:

| Form                    | Meaning                                                                     | Automation                                                   |
| ----------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------ |
| Universal               | Prove `impl ≡ ref` for all inputs                                           | Requires induction/invariants; hardest                       |
| Bounded/business domain | Verify within a domain (e.g. cart ≤ N items), with a coverage certificate   | Symbolic execution/enumeration; often sufficient in practice |
| Property                | Prove only an invariant (inventory not negative, total = sum of line items) | Cheapest; possible in L1                                     |

**Kinds of equivalence**:

- **Observational equivalence**: identical inputs produce identical outputs (pure functions);
- **Trace equivalence**: identical sequences of external interactions (IO/protocols);
- **Refinement**: the set of behaviors allowed by the implementation is ⊆ the set allowed by the
  specification;
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: the compiler can accept only “correctness relative to a specification,” not
whether the specification matches the intent. Humans confirm specifications; external parties may
draft them, but cannot replace confirmation. This step cannot be eliminated.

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

**Taking Γ as an argument is a hard requirement**: RFC-027 §4’s current three-argument
`check(signature, certificate, proposition)` does not check whether `context` is the real Γ. When
the producer is outside the TCB, a certificate can carry `[P]` and then prove `P` with a single
`Assumption` step. This design defines the input of `Kernel::check` as
`(signature, certificate, proposition, Γ)`. An `Assumption` step must match the real Γ; this is a
semantic revision to RFC-027.

Under Π/Σ, the step structure above is replaced by proof terms; the step form is retained for
external lemma/axiom libraries (§4.9).

**Certificate lifecycle**: in Stage 1, the kernel checks it and then discards it (the check itself
is the purpose); in Stage 4, cross-module caching/incremental reuse is added (invalidated by
`signature_hash`). Do not create a dead “certificate store” field in Stage 1.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, proof search; produces candidate
  certificates/hints/counterexamples; **outside the TCB by default**: conclusions require
  certificate/model verification; this does not imply poor implementation quality.
- **Kernel**: deterministic replay; does not search, guess, or fill in certificates; the sole exit
  point for `Proved`.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs must likewise be accepted or
  rejected by the kernel; diagnostics must be actionable.

### 2.7 An Example Used Throughout

Business function: shopping-cart total (including discounts). Types/functions use the current syntax
from RFC-011, RFC-010, and RFC-027:

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # Reference implementation: sum the items - discount
total_opt: (cart: Cart) -> Money = { ... }   # Optimized implementation: formula/cache

# RFC-027 §4.3: propositions are types, proofs are functions
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> Note: the proposition body of `TotalOptEquiv` contains business-function calls and therefore
> belongs to the 027c relational propositions; current RFC-027’s predicate pipeline covers only data
> refinements such as `Positive`/`Sorted`, not arbitrary function calls. The decision is **not to
> add keywords**: when a named specification is needed, use a `Type` family + proof function; do not
> introduce `theorem`/`≡`.

Acceptance path:

1. Type/unit checking for `total_ref`/`total_opt`: `Money` uses the same currency; `+` does not mix
   widths;
2. Path-sensitive obligations: `cart` is nonempty/discount is in range/amount is nonnegative;
3. Equivalence proof: structural induction over `Cart` (or bounded verification over the business
   domain); each branch’s State is combined with a join;
4. The proof term/certificate is checked by the kernel; SMT only provides hints;
5. Repair: if a branch’s total differs, diagnostics provide a counterexample/obligation, and
   external code or specifications are repaired.

This example covers all four surfaces—type precision, path sensitivity, equivalence, and the
acceptance loop—and is a candidate for the Stage 4 vertical slice.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current syntax of RFC-011/010/027 (records, type families,
refinements, proof functions). Propositions involving business-function calls/cross-function
relations belong to 027c; units/dimensions belong to the P7 domain libraries. Comments mark these
points so that unimplemented syntax is not presented as current syntax. These examples are
acceptance slices, not core definitions; numeric/unit/physics libraries are in P7, and the core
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

Acceptance points: single-step error bound; extend to a drift bound over N steps through
induction/invariants; SMT/interval arithmetic only provide hints, and the kernel checks the
certificate.

#### 2.8.2 Physics: Projectile Motion and Conservation of Horizontal Momentum

```
Vec2: Type = { x: Float, y: Float }
Projectile: Type = { pos: Vec2, vel: Vec2, g: Float }
PositiveFloat: (x: Float) -> Type = { x > 0.0 }

# Units: pos: m; vel: m/s; g: m/s^2 (P7 unit domain library; Float + comments used here)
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

Acceptance points: `vel.x` remains exactly unchanged when there is no horizontal force; `g` in the
vertical direction affects only `vel.y`; unit conversion is handled by the P7 domain library;
cross-function equalities belong to 027c.

#### 2.8.3 High-Precision Numerics: Kahan Summation and an Error Bound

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
`sum_ref` is a reference implementation/high-precision oracle and cannot be treated as a runtime
implementation; Kahan’s bound depends on input conditions (the example only shows the shape).

#### 2.8.4 High-Precision Control: PID with Anti-Windup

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
`dt > 0` is guaranteed by the refinement; the proportional/derivative terms do not alter the
integral bound; timing jitter/overflow requires a separate resource/numerical contract.

| Domain                  | Type/Function | Proposition                         | Automation                                   |
| ----------------------- | ------------- | ----------------------------------- | -------------------------------------------- |
| Numerical simulation    | Oscillator    | Single-step energy error bound      | Interval/error analysis; inductive extension |
| Physics                 | Projectile    | Conservation of horizontal momentum | Symbolic simplification; exact equality      |
| High-precision numerics | Kahan         | Relative error bound                | Error analysis; reference implementation     |
| High-precision control  | PID           | Integral bound                      | Interval/linear arithmetic                   |

## 3. Type-System Changes

### 3.1 Integration of Path-Sensitive State

Existing foundations:

- `MonoType::Refined { base, constraint }` expresses refinements;
- `FlowSensitiveGamma` expresses path conditions;
- `record_model` / Σ expresses record-field dependencies;
- `layers/ownership` expresses Move/Dup/borrows.

Required integration:

1. **Unified reading of State**: elevate the four levels of `check_predicate` (direct eval / Γ / SMT
   / proof function) to “judge a proposition over State”; `Γ`, `Ω`, and `Ρ` are three projections of
   the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; retain disjunctions at branch exits; when merging
   `Ω`, retain common constraints and store differing constraints as a disjunction.
3. **Loop invariants**: a loop’s `I` is supplied by a human/tool (a small number, not one per line),
   or inferred from a template; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` enter State transitions; call sites do not repeatedly inline the
   callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction sites/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy options (pending decision)**:

| Option                       | Rule                                                                                           | Advantages                                                    | Costs                                                      |
| ---------------------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------- | ---------------------------------------------------------- |
| A. Strict nominal types      | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` is required                     | Consistent with “two kinds of int are not one”; simple proofs | Existing mixed-width code becomes an error (Class D)       |
| B. Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type with an overflow contract | Less breakage; still provable                                 | Requires a lattice/axioms; result-type rules must be fixed |
| C. Preserve current behavior | Left operand determines the type + width-insensitive                                           | No changes                                                    | Exactly the bug in §1.2.1                                  |

**Recommendation**: use A for verified code; use B as an explicit `widen` library. The reason is not
“change footprint,” but correctness: the type of `a + b` cannot depend on operand order; losing
width produces silent mistyping.

**Operator types**: write each operator’s domain/codomain/overflow/failure behavior into axioms
rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: implemented as an L4 domain library, not in the kernel; the type layer
provides tags/dimension parameters, and the axiom layer provides group/monoid laws. Two
currencies/two units are not the same.

### 3.3 Isolation of unknown / any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole. When
  verified code encounters an unknown type, it should report `Unproven`/an error and must not
  silently continue.
- FFI’s `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  modes; perform runtime validation at the boundary.
- If reflection (the RFC-033 draft) is implemented, define a separate dynamic boundary; verified
  code disables it by default.
- Principle: **unknown types may occur only at boundaries and must not cross verified code**.

### 3.4 Resource/IO Types (Stage 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprint.
- Linear/affine: a resource with `q=1` cannot be copied; `ref` is a shared resource; `q=0` is erased
  at compile time.
- Protocols: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extension: frame rules for resource assertions; disjoint resources can be composed in
  parallel.
- Environmental axioms: the semantics of the file system/network/database is an explicit axiom
  library; proofs are relative to axioms; runtime monitoring provides a backstop.

### 3.5 L2 Relational Specifications (Stage 4)

- New semantic surface: two-sided relations/proof obligations; the surface uses the existing `Type`
  families/refinements/proof functions, with no new keywords.
- Reference implementation: `ref` is an executable function; theorem assertions use `impl ≡ ref`.
- Scope: universal/bounded/property; bounded verification includes a coverage certificate.
- Semantics: State-based relational Hoare logic/trace equivalence; pure functions use observational
  equivalence, and IO uses trace equivalence.
- Under the Π/Σ core, proposition = type and proof = term; two-sided equality can be an identity
  type/inductive family; the return type of a proof function is the proposition.
- This is a new language surface and, by decision, belongs in sub-RFC 027c (see §9.7).

### 3.6 Boundary Between the Type System and Proof System

- `defeq`/`normalize` are **trusted direct-judgment rules** (a trusted normalizer), not producers;
- SMT is a **producer outside the TCB** (not trusted by default; it may be promoted after
  verification); `unsat` is only a hint;
- `Bool` proof functions are only transitional compatibility (interpreter execution is a known trust
  assumption); under Π/Σ, write a proof term returning a proposition and have the kernel check it;
- Axiom libraries are a **trust surface**: registered, hashed, and auditable; the more axioms there
  are, the smaller the kernel must remain;
- Do not hide environmental axioms inside the compiler; do not encode “the compiler thinks it is
  correct” into the rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as one valid step of derivation.” Fields are trimmed according
to “implement only when there is a consumer”; do not create empty shells.

| Field     | Purpose                                             | Stage 1                                   | Later                                   |
| --------- | --------------------------------------------------- | ----------------------------------------- | --------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Built-in Bool/Int/Type                    | Resource/unit/quotient-type extensions  |
| rules     | Rules replayable by the kernel                      | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules      |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom libraries/environmental contracts |
| libraries | Axiom/proof library manifest + hash                 | Empty                                     | User/project libraries                  |
| hash      | Covers sorts/rules/axioms/libraries                 | Required                                  | Cross-module/cache key                  |

**Boundary of sorts**: `Bool`/`Int` provide only the categories of terms/propositions; arithmetic
theories and widening rules belong in `libraries`/`axioms`, not in the core.

**Not doing**: Stage 1 does not implement a complete `LibraryRef` manifest or consume the `space`
classification of `sorts`. Do not implement fields without consumers; register them for later
stages. This is more honest than creating an empty shell and forgetting it.

**Replaceable signatures**: the same kernel replays under arithmetic/resource/constructivist
signatures; certificates carry `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translation terms/bridging axioms/re-proving); no implicit transfer.

### 4.2 Certificate and ProofStep

Minimal certificate:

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

| Rule       | Semantics                                          | Kernel check                                                                    |
| ---------- | -------------------------------------------------- | ------------------------------------------------------------------------------- |
| Eval       | The proposition normalizes to true under Γ         | Rerun normalization; do not use the producer’s Boolean value                    |
| Assumption | The proposition is a member of Γ                   | Reconcile each item with the real Γ; do not accept a forged certificate context |
| ModelCheck | The counterexample model falsifies the proposition | Substitute the model and evaluate; Disproved only if evaluation is false        |
| DefEq      | Type equality A ≡ B                                | Invoke the trusted normalizer; failure means Unproven                           |
| AndIntro   | Derive P ∧ Q from P, Q                             | Validate the structure of premises and conclusion                               |

`EvidenceRef` is not implemented in Stage 1 (evidence = proof functions/axiom libraries/library
proofs). Proof functions take an independent path in Stage 1 (§4.6) and do not masquerade as kernel
evidence.

### 4.3 Kernel::check

Inputs:

```
check(signature, certificate, proposition, Γ) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `certificate` is a proof term; the `ProofStep` form is retained for external
lemma/axiom libraries (§4.9).

Checking order (every failed step returns `Unproven`; no panic, no ICE):

1. `certificate.signature_hash == signature.hash`; reject immediately on mismatch.
2. `certificate.proposition == proposition`; reject on mismatch.
3. `steps.len()` does not exceed the hard replay-step limit; return `Unproven{BudgetExceeded}` on
   overflow.
4. Replay step by step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the real Γ/evidence;
   - `subst` is applied and matches `conclusion`;
   - the proposition of an `Assumption` step exists in the real Γ;
   - `Eval`/`DefEq` are rerun by the kernel’s normalizer, without reading the producer’s conclusion;
   - `ModelCheck` is evaluated by the kernel by substituting the model, without reading the
     producer’s “sat” result;
5. The final `conclusion == certificate.proposition`.
6. Return `Proved(checked)`; in Stage 1, `checked` can be discarded; Stage 4 caches it.

`check` is a pure function: the same signature, certificate, proposition, and Γ return the same
result; it does not read the clock or files or invoke solvers. Budgets constrain only the producer’s
search; kernel replay has an independent step limit.

### 4.4 Counterexample Verification

`SMTResult::Sat { model }` is not sufficient to establish `Disproved`. The process is:

1. The producer supplies `sat + model`;
2. The kernel substitutes the model’s assignments into the proposition;
3. Normalized evaluation:
   - `false` ⇒ generate `Disproved(model)` (optionally with a counterexample);
   - `true`/evaluation failure/unbound symbols ⇒ `Unproven` (do not fabricate a counterexample).

This eliminates the category of “translation distortion causing false rejection of valid programs”
(the lesson of historical issue 561). Counterexample verification is a kernel direct-judgment rule
and does not depend on the producer’s model explanation.

### 4.5 SMT Demotion

- `unsat` is only a `ProducerHint` (for example, an SMT-LIB script or unsat core), not `Proved`.
- Before proof-producing adapters are implemented, arithmetic fragments use the kernel’s
  direct-judgment rules (structural equivalence, constant folding, βδι reduction) and registered
  proof-library entries; SMT’s `unsat` must not independently trigger `Proved`.
- `sat` is verified through §4.4; if verification fails, the result is `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; do not downgrade this to an internal error.

**Behavior change**: programs that currently pass using bare `unsat` become `Unproven` (E4023). This
is a Class D behavior change requiring user approval, regeneration of the baseline in the same
commit, and classification of every corpus case. This is the cost of “trustworthiness,” not a
defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted execution and return `Bool`;
they are not proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is only **transitional
compatibility**:

- Legacy code/transitional period: a `Bool` proof function is registered as a known trust assumption
  (the interpreter/IR/code generator is in the trust surface), explicitly documented in the
  RFC/documentation;
- New code: a proof function returns a proposition (not `Bool`), and the kernel checks the proof
  term; the interpreter is not in the trust base;
- Migration interface: a `Bool` function may be bridged at the boundary into a proof term via
  `decide`/reflection, but the bridge itself must be audited;
- Do not provide a silent path where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in the `libraries` manifest with a content hash; certificates refer to
  `(LibraryId, AxiomId)`;
- Built-in libraries (Int linear arithmetic, units, protocols) are ordinary `LibraryRef`s and do not
  hardcode a trust root;
- Environmental axioms (file system/network/database) are explicit “contracts with the world”;
  proofs are relative to contracts; runtime monitoring/contract tests provide a backstop;
- The more axioms there are, the larger the trust surface; keep the kernel small and split, audit,
  and replace axiom libraries by domain.

### 4.8 Trust-Base Inventory

Stage 1 trust base:

| Item                              | Trust status                   | Description                                                                                                                 |
| --------------------------------- | ------------------------------ | --------------------------------------------------------------------------------------------------------------------------- |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                          |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel’s direct-judgment rules                                                                                  |
| Construction of Γ/State           | Trusted                        | Comes from type checking; boundary injections require auditing                                                              |
| Proof-function interpreter        | **Known trust assumption**     | Removed in Stage 2                                                                                                          |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; may be promoted after its implementation, translation, and assumptions are verified/audited |
| Backend/runtime                   | Outside the proof scope        | System-level work requires translation validation (a separate design)                                                       |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass of the form
`SMTResult::Unsat => Ok(())` via grep is a failure; proof-function trust assumptions must be
explicitly registered in documentation/code comments.

**Trust is relative**: being outside the `TCB` does not mean “unreliable.” A producer can be
promoted to trusted if its implementation, the translation from program obligations to its logic,
and the assumptions on which it depends are all verified/audited and included in the TCB. The
default is not to promote it because the cost of verifying Z3 + translation +
quantifier/floating-point/array/nonlinear assumptions is far greater than checking certificates;
this is a trade-off in TCB size, not a rejection of SMT’s power. Code authors/generators,
specification authors, and producers make three different claims: code vs. specification,
specification vs. intent, and producer vs. certificate; the kernel is responsible only for the last
category. Code authors/generators are the primary source of bugs, specification authors are the
source of intent deviations, and producers are the source of automation errors; these are
respectively blocked by verification, human confirmation, and kernel-checked certificates. Saying a
producer is outside the `TCB` does not mean symbolic reasoning itself is untrustworthy—if its
implementation, translation, and assumptions are verified, it can enter the TCB; excluding it by
default is a cost trade-off.

### 4.9 Kernel Form Under Π/Σ

Complete Π/Σ changes the form of the kernel: it is no longer merely a “step replayer,” but a
**dependent type checker**.

- Proposition = type; proof = term; `Kernel::check(Γ, term, type, signature)` performs type checking
  (parameter order per RFC-011c §5.8).
- `LogicSignature` is retained as an **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, environmental contracts; not the entire type theory.
- `Certificate`/`ProofStep` are **transitional forms**: used to replay external lemma/axiom-library
  steps; proofs inside Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare logic/program logic: encode propositions and proofs in dependent types, or
  use an independent judgment + proof term; either way, the kernel checks them.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; make `Refined` the predicate/refinement layer;
  reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

Decision: **do not add keywords**. Specifications use only existing constructs; the three rules, two
general conventions, and review gate are in §5.1a.

### 5.1a Intuition and Rule Budget

**Intuition = rule compression + predictable composition + explainable errors.** This means neither
“like natural language” nor “writing less”; after learning a few rules, users should be able to
predict combinations they have not seen.

The basic specification surface has only three rules and two general conventions:

| Category     | Contents                                                                                                                                                                                            | Syntax                                                                                               |
| ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family, whose body is a type expression; records and propositions are both type expressions, and `Type` unifies them | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function returning a proposition type                                                                                                                                                  | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = parameter type; postcondition = return type                                                                                                                                          | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Capitalized types, lowercase functions (the mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                            | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept, one syntax; retain only the canonical form. Mark synonyms/aliases as `legacy`; delete unnecessary ones directly in the implementation rather than retaining indefinite compatibility   | The concrete list is determined by the P0.7 matrix in §10.2c                                         |

“ necessary” includes only published contracts/ABIs, existing-corpus migration, and external
toolchains; everything else is deleted directly. Deletions are recorded as Class D/breaking changes,
and the baseline is regenerated in the same commit.

There is no specification-specific syntax beyond this: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see §9.8 D12); loop invariants use
refinement variables; proofs are functions, not a separate proof language.

**Advanced rules are isolated** (business-specification authors do not need to remember them):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general-purpose runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading inferred by the compiler; the basic specification does not
  require it to be written by hand.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule is added? Which old rule is removed? Adding without removing = rejection.
2. Is this merely local desugaring of an existing rule? Introducing new semantics = not a syntax
   optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After learning one page of rules + three examples, can a new user write a fourth domain? After
   being given 3–5 in-context examples, what is the AI’s syntax/semantics pass rate?
5. Can an error message state the violated general rule + minimal counterexample + fix in one
   sentence?

**Known costs**:

- Every named specification takes two lines: proposition type + proof function; tooling
  (snippets/formatters) may hide the boilerplate, but does not change the syntax.
- The body of `Type = { ... }` is a record or proposition depending on its contents
  (fields/expressions); these are two forms of type expression, not two rules; the canonical format
  aids readability.
- Refinement parameters repeat the value name (`PositiveFloat(dt)`); this is the general rule
  “refinement = type family applied to a value,” not a special case; library aliases/diagnostics can
  mitigate it.

**Metrics**: time to write a specification for the first time, correctness rate for predicting a
fourth domain, number of help lookups, error rate; AI syntax/semantics pass rate, token count, and
number of repair rounds. Do not use “looks good” as an acceptance criterion.

### 5.2 Kinds of Equivalence and Scope

| Kind                      | Specification                              | Automation                         |
| ------------------------- | ------------------------------------------ | ---------------------------------- |
| Observational equivalence | Pure functions: same input, same output    | Symbolic execution/SMT/induction   |
| Trace equivalence         | Identical/refined IO interaction sequences | Session logic/coinduction; Stage 6 |
| Refinement                | impl behavior ⊆ spec behavior              | Relational Hoare logic; Stage 4    |
| Translation validation    | source ≡ IR ≡ machine                      | Compiler backend; system level     |

Choose one of three scopes: universal / bounded (business domain) / property. Stage 4 starts with
**pure functions + bounded/structural induction**; universal equivalence is added after the
induction templates mature.

### 5.3 Business Templates

| Business              | Specification                                           | Type-level leverage                                  |
| --------------------- | ------------------------------------------------------- | ---------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref` | Permutation-group action/quotient types; Money units |
| Discount/pricing      | `discount` is monotonic/nonnegative; total invariant    | Refinements/intervals; units                         |
| Inventory             | Inventory ≥ 0; deduction does not exceed the quantity   | Refinements/boundaries; DB transaction protocols     |
| Reconciliation        | Sum of details = total; order-independent               | Permutation invariants; Σ records                    |
| Permissions/protocols | Operation sequences conform to the protocol             | Resource/protocol types (Stage 6)                    |

### 5.4 Cost of Specifications

- A top-level specification is mandatory: a reference implementation, pre/post, or properties;
  external parties may draft it, but a human confirms it;
- Do not annotate every line of code; add a small number only at **loop invariants/call
  contracts/resource protocols**;
- Specification line count, automatic-proof ratio, and verification time are product metrics;
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logical formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specifications can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement needs a trustworthy backend; translation validation moves the
backend out of the trust base (by validating compiler by compiler, rather than proving all of LLVM).
This is the second use of L2 and a prerequisite for system-level design.

## 6. IO and Resources (Stage 6)

### 6.1 Resource Types

IO is not “flattening interactions into values.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` does more than “return a String”; it declares resource state, the next protocol
step, and the payload’s domain. A value is only a projection of one protocol step.

### 6.2 Resource Hoare Logic

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources can be composed
```

- Linear/affine: `File` is `q=1`; it cannot be copied; `ref` is a shared resource;
- Protocols: `use-after-close`, `double-close`, and `read-after-close` are type errors;
- Σ/records: dependencies/witness erasure for resource fields follow RFC-027 §14.

### 6.3 Environmental Axioms and Monitoring

- File-system/network/database semantics are not in the kernel; they are registered as axioms in
  `libraries`;
- The proof conclusion is “if the environment obeys the contract, the program trace satisfies the
  specification”;
- Unprovable environmental assumptions are backed by runtime monitoring/contract tests; proof and
  monitoring complement each other;
- Axioms must not be hidden in the compiler; every environmental contract has a hash and is
  replaceable and auditable.

### 6.4 Concurrency

- `spawn`/`ref` require session types/dependent-guarantee (rely-guarantee)/separation-logic
  extensions;
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; do these
  last in Stage 6;
- Start with sequential execution, a single resource, and finite states; then add multi-resource
  frame rules; finally add concurrency.

§7 has been deleted (no LLM/external-generator framework is introduced); later numbering is retained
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
the obligation ledger; manual wiring is forbidden (RFC-039 §stage contracts). Stage 1 may initially
place certificate checking after TypeCheck and before ProofExecution; Stage 2 enumerates it as a
formal stage.

### 8.2 Obligation Ledger

- Register, by inventorying `TypeCheckResult` fields, whether certificates/obligations are
  cross-stage products or facts within the tree;
- New fields must be synchronized with `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table; otherwise `check-obligations.py` fails;
- Stage 1 does not put certificates into `TypeCheckResult` (there are no cross-stage consumers);
  certificate checking occurs within the sema tree to avoid bloating the obligation ledger;
- Stage 4 registers caching/cross-module export as an obligation.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps;
- Allow “Why does this branch fail?” to be navigated;
- Do not display tactic state;
- Diagnostics use the same source as E4018/E4023; do not create a separate system.
  Diagnostics/obligations/proof state are compiler UX, not an LLM/external-generator framework. CI
  accepts by sha, and failures must not be merged.

### 8.4 Caching and Incremental Processing

- Cache certificates by `signature_hash` + proposition + Γ hash;
- Do this in Stage 4; Stage 1 only guarantees kernel checking and does not cache;
- Cache invalidation must be loud; do not accept “roughly compatible” caches.

## 9. RFC Revision Package

### 9.1 Principle: Primarily Modification, with Additions as a Supplement

- If a correction can be made in place within an existing RFC, amend that RFC;
- Add an RFC only for a “new language surface/new semantic object”;
- Prefer **sub-RFCs** (027c/011c) for additions rather than opening a new top-level RFC;
- RFC revisions must provide a rationale, counterexamples, and status; they must not use SPEC as
  their basis (RFC is upstream of SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Demotion, Proof Functions

| Clause                               | Current state                                             | Revision                                                                                                                                               |
| ------------------------------------ | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| §4 `Kernel::check` input             | Three arguments (signature, certificate, proposition)     | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` refers only to Γ variables                                                      |
| §4.2 `ProofStep.context`             | The certificate carries Γ, not reconciled with the real Γ | Remove the field; `GammaVar` must match the entry Γ; certificates do not provide assumptions                                                           |
| §4.1 `CheckVerdict`                  | Risk of coexistence with the current `ProofResult`        | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; one failure-side algebra                                                |
| §8.1 Prohibition of `Unsat ⇒ Proved` | Already specified                                         | Preserve; acceptance is covered in §8.7                                                                                                                |
| §8.3 Proof-producing adapter         | Design                                                    | Implement in Stage 2; in Stage 1, `unsat` is only a `ProducerHint`, and a missing certificate reports Unproven (B approved)                            |
| §4.3 Proof functions                 | One class of proof item                                   | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is transitional compatibility with an explicitly registered trust assumption |
| §8.4 Budget/replay                   | Design                                                    | The kernel replay-step hard limit is independent of the producer budget; exceeding it reports Unproven                                                 |
| §4.1 `SortSpace`                     | Binary Proof/Data                                         | Ternary Data/Proof/TypeLevel + space templates; report an error when unresolved                                                                        |
| §13/§14 Erasure/Σ                    | Certificate/q=0/witness; per-family space                 | proof term/TypeLevel erasure; space templates + TypeLevel fields                                                                                       |

**Itemized list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved B, and the body of RFC-027 has been updated according to the list;
implementation proceeds under P4.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Clause               | Current state                                                          | Revision                                                                                                                                                                               |
| -------------------- | ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numeric width        | `Int(w)` exists, but arithmetic/dispatch are width-insensitive         | The core recognizes only `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules come from the numeric library signature/axioms; verified code defaults to explicit widen |
| Implicit conversion  | Assignment sites allow Int→Float; mixed arithmetic widens to Float(64) | Verified code forbids implicit conversion; use explicit `widen`/`to_float`; narrowing must be checked                                                                                  |
| Operator types       | Whitelisted fast path + interface table                                | Operator domain/codomain/overflow go into axioms; the type checker uses axioms rather than hardcoding a widening table                                                                 |
| Path join            | `FlowSensitiveGamma` has no join                                       | RFC-027 §12 adds join/disjunctive refinements; or criteria for path splitting                                                                                                          |
| Unknown types        | `TypeRef("?")` fallback                                                | Unknown types in verified code produce an error/Unproven; boundary types (FFI/reflection) have defined contracts                                                                       |
| Units/quotient types | None                                                                   | Implemented as an L4 domain library, outside the RFC-011 core; the type layer provides tags/dimension parameters                                                                       |

**Note**: the A/B numeric policy choice (strict nominal vs. an explicit widening lattice) is a Class
D decision requiring user approval; first conduct a type-leak audit to produce red-state data.

### 9.4 RFC-039: Stages, Obligations, Architecture

| Clause                 | Current state                      | Revision                                                                                                                                                    |
| ---------------------- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage table            | 12 stages; no certificate checking | Add candidates for `VerificationElaboration`/`CertificateCheck`; or clearly locate certificate checking within TypeCheck                                    |
| Obligation ledger      | `TypeCheckResult` field inventory  | If certificates/obligations cross stages, register them in `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep Stage 1 within the tree where possible |
| LSP capability routing | Existing semantic index            | Add a read surface for obligations/counterexamples/failed certificate steps; use registration-consumption tests                                             |
| ProgramKind/Stage::ALL | Exhaustive enumeration             | New stages must add variants and update topology/skip reasons; manual wiring is forbidden                                                                   |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Clause          | Current state                          | Revision                                                                            |
| --------------- | -------------------------------------- | ----------------------------------------------------------------------------------- |
| Ownership model | Move/Dup/borrow tokens, SMT back-edges | Add resource logic/protocol types (Stage 6); ownership becomes a resource predicate |
| IO/FFI          | No resource protocols                  | Handles/protocols/environmental axioms; `unsafe` boundary contracts                 |
| Concurrency     | High-level spawn/ref semantics         | Session types/dependent guarantees; do these last in Stage 6                        |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add adversarial tests for certificates/the kernel, mutation testing, and the test form
  for coverage certificates to the testing specification;
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses the `UnprovenReason::BeyondKernel` wording and adds no code-table
  entry;
- If a code is added: synchronize `locales/zh.json`/`locales/en.json` and the generator; this is not
  done in this design phase.

### 9.7 Sub-RFC 027c: L2 Relational Specifications

**Why it is needed**: L2 needs a new **semantic object** (inter-program relations/proof
obligations), but **does not need new keywords**; the surface uses the existing `Type`
families/refinements/proof functions and does not go into RFC-027’s “compile-time predicates” body;
the sub-RFC keeps RFC-027’s contract stable.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords);
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation);
- Universal vs. bounded vs. property;
- Interfaces with State/Hoare logic/the certificate kernel;
- Relationship to translation validation/backends (interfaces only; no backend implementation).

**Decision**: the user chose B (modification + sub-RFC 027c). **Alternative A** (adding a chapter to
RFC-027) was discussed and rejected.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                   | Options                                                             | Recommendation                                                                      | User decision required?       |
| --- | ------------------------------------------ | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | ----------------------------- |
| D1  | Should `Kernel::check` take Γ?             | Take/do not take                                                    | Take                                                                                | Yes (semantic RFC revision)   |
| D2  | Numeric-width policy (P1/numeric library)  | A strict nominal/B explicit lattice/C current                       | A for verified code + B library; the core provides only type constructors           | Yes (P1; does not block A-01) |
| D3  | Path join                                  | Disjunctive join/path split                                         | Disjunctive join by default; path split as fallback                                 | Yes (design choice)           |
| D4  | Proof-function trust in Stage 1            | Bool execution/must be a proof term                                 | Transitional Bool compatibility + explicit registration; new code uses a proof term | Yes (trust assumption)        |
| D5  | L2 carrier                                 | 027c/merge into 027                                                 | **Decided: B (027c)**                                                               | Decided                       |
| D6  | Top-level specification form               | Two-sided equality/parameter + return refinement/both               | Start with two-sided equality + postcondition refinement                            | Yes (semantic choice)         |
| D7  | SMT demotion                               | Demote immediately/wait for adapter                                 | Measure first, then demote                                                          | Yes (Class D)                 |
| D8  | Cross-stage certificates/caching           | Stage 1 within the tree/directly cross-stage                        | Stage 1 within the tree; cache in Stage 4                                           | No (engineering)              |
| D9  | Π/Σ core carrier                           | 011c/040/merge into 011                                             | **Decided: A (011c)**                                                               | Decided                       |
| D10 | Order of Π/Σ core and verification layer   | Core first/parallel prototype/migrate later                         | **Decided: parallel (A/B/C)**                                                       | Decided                       |
| D11 | SMT trust policy                           | Small kernel + certificates/verified solver + translation/hybrid    | A small kernel + certificates by default; B/C later                                 | Yes (TCB trade-off)           |
| D12 | Add keywords to the specification surface? | Add theorem/requires/ensures/Prop/by / use only existing constructs | **Decided: add no keywords** (Type families/refinements/proof functions)            | Decided                       |

**Boundary of D2**: the Π/Σ core treats only `Int(w)`/`Float(w)` as distinct type constructors and
provides reducible `Nat`/`Int` and `add`/`mul` items to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules come from the numeric library’s `LibraryRef`/axioms;
the core does not implement an arithmetic decision procedure. D2 belongs to P1 type precision and
does not block A-01.

### 9.9 Sub-RFC 011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011’s existing “generics/value
dependence” body; merging it would make 011 less readable/reviewable.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activate `DepFn`; reuse Σ records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                      | Assessment                                                                                                     |
| ------ | ----------------------------- | -------------------------------------------------------------------------------------------------------------- |
| A      | Amend RFC-011 + sub-RFC 011c  | Recommended; same logic as 027c; 011 retains the generics/value-dependence body, and 011c carries the Π/Σ core |
| B      | New top-level RFC-040         | Clean but creates a new top-level RFC and overlaps 011’s authority                                             |
| C      | Merge everything into RFC-011 | Overloads 011; difficult to review                                                                             |

**Decision**: A (011c). As with 027c, 011 retains the generics/value-dependence body, and 011c
carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: one declarative sentence per item; check it off when complete; identifiers are used for
commits/issues; design rationale is in §1–§9, and stage details are in §10.1–§10.10. Completion =
deliverable + corresponding tests/documentation + passing gates; acceptance details are not repeated
here. Progress: 26/63 (P0-00 through P0-03, A-01 through A-10, B-01 through B-05, C-01 through C-04,
M1, M2, and M3 are complete).

#### P0 Contracts and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The boundaries of the D1–D12 trade-offs are in §9.8.

#### A Π/Σ Core (P0.5/P0.6)

- [x] A-01 Define the core Term/Type/Context/Proof representations.
- [x] A-02 Implement Π/Σ/universe/cumulativity checking.
- [x] A-03 Implement defeq (βδι/η/recursors).
- [x] A-04 Implement bidirectional elaboration/metavariables/implicit arguments.
- [x] A-05 Connect the `DepFn`/`MonoType`/HM migration interface.
- [x] A-06 Build Π/Σ core tests and corpora.
- [x] A-07 Implement inductive families/recursors/pattern matching.
- [x] A-08 Implement proof terms/`space`/erasure.
- [x] A-09 Internalize termination/positivity/universe checking.
- [x] A-10 Run adversarial/mutation tests.

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [x] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [x] B-02 Implement record patterns and exhaustiveness.
- [x] B-03 Absorb GAT/conditional types/type families/Σ into 011c.
- [x] B-04 Delete unnecessary legacy aliases.
  - The remaining C5/C7/C8/C11 are semantic migrations rather than aliases; tracking is in #632;
    prioritize functionality and migrate by stage.
- [x] B-05 Establish a canonical format and example corpus.

#### Milestone M3

- [x] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [x] C-01 Run an obligation-generation/kernel-skeleton prototype over the existing subset.
  - The prototype is in `src/middle/verification/`: specification → obligation → producer candidate
    → kernel check → three-valued verdict; proof-term checking reuses `dep_core::Kernel` and is not
    connected to the production decision path.
- [x] C-02 Validate specifications for the three rules in the prototype.
  - The three rules are validated as core-term shapes (record/type family, proposition-typed proof
    function, precondition/postcondition as parameter/return type); elaboration from surface syntax
    to core terms belongs to P1/P2 and is not pretended to be connected in the prototype.
- [x] C-03 Establish red-state type-leak test cases.
  - The four leak classes (width/join/unknown/proof trust) reside permanently in
    `tests/integration/type_leak_audit.rs` at the manual tier; red-state data is used for Class D
    decisions and P1/P2 fixes and does not affect the default suite.
  - Numeric policy (§9.3) and unknown boundaries (§3.3) are Class D decision points; this item only
    supplies decision data and does not change the production decision path.
- [x] C-04 Build a diagnostic/proof-state interface prototype.
  - `ProofState`/`ObligationView` reuse E4023/E4018 without adding code points; failure diagnostics
    include the proposition, reason, and location.

#### P1 Type Precision

- [ ] P1-01 Fix numeric widths and operator result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path-join/disjunction support.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type cases and make them fail before passing.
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
- [ ] P3-02 Add branch joins/disjunctions.
- [ ] P3-03 Connect loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classification checks over the corpus.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface.
- [ ] P4-02 Write the reference/optimized implementations.
- [ ] P4-03 Implement pure-function/bounded/structural-induction checking.
- [ ] P4-04 Pass one business-equivalence theorem end to end.
- [ ] P4-05 Measure specification lines/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice work on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare logic/frame rules.
- [ ] P6-03 Establish environmental axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource → multi-resource → concurrency.
- [ ] P6-05 Establish rejection cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a systems-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build a canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof state.
- [ ] X-03 Establish example corpora and toolchain examples.
- [ ] X-04 Connect CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review the rule budget at every stage.

### 10.1 Stage Summary

| Stage                                           | Tasks                                                                                                                                       | Dependencies  | Acceptance                                                                                                                                      | Risks                  |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------- |
| P0 Contracts and measurement                    | Finalize this document; type-leak audit red-state cases; RFC-027c/011c revision drafts                                                      | —             | Decision table D1–D12 has conclusions; audit has a failure list/classification                                                                  | Decision delays        |
| P0.5 Π/Σ core skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interface                                                         | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus-migration classification                                                | Largest work unit      |
| P0.6 Inductive families/proof terms/termination | Inductive families/recursors/proof terms/termination/positivity/erasure                                                                     | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                              | Research-grade         |
| P1 Type precision (on the Π/Σ core)             | Numeric width/implicit conversion/path join/unknown; red → green; baselines                                                                 | P0.5, D2/D3   | Red-state cases turn green; valid programs have no regression (or each case receives a Class D decision); numeric widths use the library policy | Destructive            |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom libraries; SMT demotion; adversarial tests | P0.5/P0.6, P1 | Proof terms type-check; forged/unregistered axioms are rejected; no bypass to Proved                                                            | Larger trust surface   |
| P3 Path state                                   | State/join; branch disjunctions; loop-invariant interface; integration with P1/P2                                                           | P1, P2        | Refinements survive after `if`; loop invariants can be checked; corpus has zero drift or is classified                                          | State explosion        |
| P4 L2 slice                                     | Type families/refinements/proof functions; ref/opt; pure functions + bounded/structural induction; certificate kernel; metrics              | P2, P3        | One business-equivalence theorem passes; specification lines/automatic-proof rate/verification time are measured                                | Specification cost     |
| P6 IO/resources                                 | Resource types/protocols/frames/environmental axioms; sequential single-resource → multi-resource → concurrency                             | P2, P3        | Type errors such as use-after-close; environmental contracts are auditable                                                                      | Concurrency is hardest |
| P7 Domain libraries                             | Business (Money/permutations)/systems (resources)/simulation (tensors/units/conservation)                                                   | P4, P6        | One vertical slice per domain; metrics                                                                                                          | Scope creep            |

### 10.1a Parallel Tracks (Decided)

D10 selects parallelism. There are three tracks:

| Track                                                         | Contents                                                                                      | Start/end | Merge point                               |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | --------- | ----------------------------------------- |
| A Π/Σ core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                | P0 →      | M2 core MVP                               |
| B Specification–implementation reconciliation/basic usability | Make generic constraints/record patterns usable; absorb GAT/conditional types/type families/Σ | P0 →      | M1 boundaries; M3 basic usability         |
| C Verification-layer prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype over the existing subset  | P0 →      | Move to the core after M2/M3; M4 L2 slice |

Merge points:

- M1: The boundaries of the D1–D12 trade-offs are in §9.8; D2 belongs to the P1 numeric-library
  strategy;
- M2: The Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and track C moves to the core;
- M3: Basic usability (generic constraints/record patterns) passes; A/B are aligned;
- M4: The kernel + L2 slice work on the core.

The tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring a
“spec-only feature” into a merge.

P5 has been deleted (no LLM/external-generator framework is introduced); P6/P7 numbering is
retained.

### 10.2 P0: Contracts and Measurement

Deliverables:

- This document (design outline) finalized;
- RFC-027 revision list (Γ input, SMT landing criteria, proof-function trust);
- RFC-011/010/SPEC revision drafts (numeric/path/unknown);
- RFC-011c draft (Π/Σ core);
- RFC-039 stage/obligation revision draft;
- Conclusions for decision table D1–D12.

Not done: production-code changes; only temporary patches/measurements over the scratch batch tree.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ type representation and checking; activate `DepFn`; `MonoType`/HM migration interface;
2. Universes/cumulativity/`space`/proof irrelevance;
3. Definitional equality (βδι/η/recursors); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit arguments/error messages;
5. Tests: dependent functions/pairs, universes, defeq; classification of existing-corpus migration.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; a migration
list/classification exists; existing corpora are not broken (or each break receives a decision).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursors/pattern matching (Vec/Eq/Fin/List);
2. Proof terms/`space`/proof irrelevance/erasure;
3. Internalize termination/positivity/universe checking;
4. Interface with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursors work end to end; proof terms are checked;
termination/positivity/erasure criteria are defined; adversarial tests are run.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every feature in the type-system spec × specification section × implementation
   location × test × target stage;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps;
3. Record patterns: parser/checker/exhaustiveness; make usable from scratch;
4. GAT/conditional types/type families/Σ: absorb into 011c; explicitly defer/delete anything that
   cannot be absorbed;
5. Rules: 011c does not add spec-only features; every feature has an implementation/acceptance plan.
6. Canonical/legacy/deletion: choose a canonical form for every synonym/alias; delete unnecessary
   legacy forms immediately; record deletions as Class D.

Acceptance: the matrix is complete; generic constraints/record patterns pass end to end;
GAT/conditional types/type families/Σ have a destination; there are no spec-only features.

### 10.3 P1: Type Precision (on the Π/Σ Core)

Work on the Π/Σ core’s defeq/elaboration; do not assume the old HM/MonoType representation.

Tasks:

1. Numeric widths: both orders of `Int32+Int64`, `Int32*Int32`, `Mod`, `Float32+Float64`, and
   `Int+Float`; make them fail before passing;
2. Implicit conversion: Int→Float at assignment sites; explicit `widen`/`narrow`;
3. Path join: `y = if x > 0 { x } else { -x }` followed by `y >= 0`; disjunctive join or path
   splitting;
4. Unknown: `TypeRef("?")` produces an error/Unproven in verified code; FFI contracts;
5. Nominal types: mixing `UserId`/`OrderId` and `Int`/`Count`.

Acceptance: every red-state case fails before passing; valid programs have no regression (each case
receives a Class D decision); corpus/IR baselines are regenerated in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. Kernel = dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` as an axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environmental contracts);
3. Retain `Certificate`/`ProofStep` as a transition for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/budget overruns; removing the kernel must fail.

Acceptance: proof terms type-check; forged/unregistered axioms are rejected; there is no bypass to
`Proved`; SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 are updated; Class D behavior
changes receive approval.

### 10.5 P3: Path State

Tasks:

1. Unified reading of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunctions; kill/barrier rules;
3. Loop-invariant interface (supplied by a human/tool; the compiler does not guess);
4. Integration with Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements survive after a join; loop invariants can be checked; unknown is not treated
as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimal specification surface (Type families/refinements/proof functions; no new keywords);
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure functions/bounded verification/structural induction;
4. Proof-term/certificate kernel checking;
5. Metrics: specification lines/automatic-proof ratio/verification time.

Acceptance: one business-equivalence theorem passes; failures have counterexample/obligation
diagnostics; nothing is silently accepted.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare logic/frame rules;
3. Environmental axiom libraries/runtime monitoring;
4. Sequential single-resource → multi-resource → concurrency.

Acceptance: use-after-close/double-close/protocol ordering is rejected by types/proofs;
environmental contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- Systems: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Each domain gets only one vertical slice; “the complete domain library” is not a stage acceptance
criterion.

### 10.10 Do Not Do This Now

- Lean’s mathematics library/tactic ecosystem/full mathlib (not a general-purpose theorem prover);
- Complete IO/concurrency Hoare logic (Stage 6);
- Core implementations for groups/quotient types/units/physics/simulation (only touch these when
  building domain-library slices);
- Native backends/translation validation (a separate system-level design);
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by
  LLMs/tools are merely external inputs.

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
| Sat model does not satisfy the negated proposition             | Unproven (not Disproved)              |
| Exceed the replay-step limit                                   | Unproven                              |
| Valid certificate                                              | Proved, and `checked` is reproducible |

Adversarial tests must include “fail before pass” evidence; removing the kernel must fail (mutation
testing).

### 11.2 Type Precision

- Numeric: both operand orders, widths, mixed types, `Mod`, and `Float32/Float64`;
- Path: disjunctions/refinements after a join;
- Unknown: rejected by verified code;
- Nominal: mixed types are rejected or require explicit conversion.

### 11.3 End-to-End

- A business-equivalence theorem (P4) passes;
- Specification lines/automatic-proof ratio/verification time/false-positive rate are measured;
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
  baseline regeneration in the same commit + manual diff review;
- Corpus/IR snapshots must not be changed merely because they “went red”; classify them first;
- Do not delete tests to turn them green; retiring a test follows three gates
  (clause/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Description                                                                                 | Mitigation                                                                                           |
| -------------------------------------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence cannot be automated for arbitrary programs                            | Restrict fragments/use bounded/property specifications; report Unproven rather than guessing         |
| Specification bottleneck               | Formalizing business intent is costly; an incorrect specification yields an incorrect proof | External drafting + human confirmation; reference implementations lower the barrier                  |
| Trust chain                            | The kernel is trusted, but interpreters/backends/environments are outside the proof         | Explicit registration in Stage 1; proof terms in Stage 2; system-level translation validation        |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade     | Stage them through P0.5/P0.6; start with Π/Σ/defeq/elaboration; defer inductive families/proof terms |
| Performance                            | Certificate generation/replay/caching may slow compilation                                  | Budgets/incremental processing/caching; start with small fragments                                   |
| Incorrect external proof generation    | External proofs are outside the TCB by default                                              | Kernel rejection; diagnostic repair; no silent acceptance                                            |
| Incorrect axiom                        | An incorrect axiom makes a proof meaningless                                                | manifest/hash/audit; small kernel; split axioms by domain                                            |
| Scope creep                            | Business/systems/simulation/groups/units are all tempting                                   | One core, many libraries; one vertical slice per stage                                               |
| Specification–implementation inversion | The specification runs ahead, and basic features are unusable                               | §10.2c comparison matrix; parallel basic-usability track; 011c adds no spec-only features            |
| RFC process                            | Reviewing/amending/adding RFCs is costly                                                    | Start with 027c/011c; primarily amend                                                                |

### 12.2 Open Questions

1. Should top-level specifications begin with `impl ≡ ref` or pre/post? (D6)
2. What form and trust level should a bounded-verification “coverage certificate” have?
3. How should the size of disjunctions at path joins be controlled (pruning/abstraction)?
4. How can typed proof terms coexist with existing `Bool` proof functions?
5. Who maintains environmental axioms for resources/IO, and how are they versioned?
6. When and through what interface should groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module export (Stage 4)?
9. Should the Π/Σ core live in 011c or 040? (D9)
10. What is the stage order of the Π/Σ core and verification layer: core first/parallel
    prototype/migrate later? (D10)
11. What is the SMT trust policy: small kernel + certificates / verified solver + translation in the
    TCB / hybrid? (D11)

### 12.3 Unverified

- The existing behaviors cited in this document (width merging, path joins, `TypeRef("?")`, bare
  trust in SMT, and proof-function execution) all come from repository searches/reading; P0’s audit
  must reproduce them on a frozen revision and must not treat this document as an empirical
  conclusion.
- RFC clause line/section numbers follow the current `dev` body; recheck them before revising.
- There are no measured performance/coverage numbers before P4, so no target figures should be
  hard-coded.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                        |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | A program point’s path condition + refinement + resource assertions                                                                                            |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                    |
| Spec               | Pre/post, two-sided equality, invariant (expressed with Type families/refinements)                                                                             |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                        |
| Producer           | A component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply an unreliable implementation |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                        |
| CheckedCertificate | A certificate verified by the kernel                                                                                                                           |
| VC                 | Verification condition                                                                                                                                         |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                   |
| Γ/Ω/Ρ              | Path condition/refinement map/resource assertions                                                                                                              |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                       |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                  |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                            |
| Proof term         | An inhabitant of a proposition; Curry-Howard                                                                                                                   |
| elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                        |
| defeq              | Definitional equality after βδι/η/recursor reduction                                                                                                           |
| Universe           | `Type_n` (internal levels); prevents Girard’s paradox; propositions and data share universes, distinguished by the `space` reading                             |
| Erasure            | Proofs/compile-time items do not enter the runtime                                                                                                             |

Code/specifications/proofs written by LLMs/tools/humans are external inputs, not compiler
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

Acceptance points: same currency; nonnegative; discount range; pre/post-optimization equivalence;
proof-term/certificate kernel checking.

> The decision is not to add keywords: specifications use `Type` families + proof functions; the
> current syntax follows RFC-027 §4.3.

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
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-correction routing   |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                   |
| [coding-rules](../coding-rules.md)                                                                              | Coding rules                           |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                    |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinements), `layers/equivalence.rs` (equivalence), `judgement.rs` (decision points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (stages), and
`src/driver/obligations.rs` (obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category           | Files/Directories                                                                     | Changes                                                                           |
| ------------------ | ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Π/Σ core           | Type representation/checker/elaboration                                               | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration |
| Kernel             | `src/frontend/core/sema/kernel/`                                                      | Add: signature/certificate/check/rules/tests/README                               |
| Proof types        | `src/frontend/core/sema/proof/`                                                       | CheckVerdict; certificate/proposition types; Γ input                              |
| Refinement layer   | `src/frontend/core/sema/layers/predicate.rs`                                          | Integrate the kernel; demote SMT; ModelCheck                                      |
| Path state         | `assumptions.rs`, `checker/refinement.rs`                                             | Join; State reading; loop invariants                                              |
| Basic usability    | parser/checker/pattern matching                                                       | Generic constraints end to end; record patterns; exhaustiveness                   |
| Numeric precision  | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs` | Nominal widths; explicit widening; operator axioms                                |
| Unknown types      | `types.rs`, `checker/interface.rs`, IR/lowering                                       | Tighten `TypeRef("?")`; FFI contracts                                             |
| L2                 | Syntax/frontend/checker                                                               | Type families/refinements/proof functions; vertical slice                         |
| Diagnostics        | `codes/e4xxx.rs`, `locales/*`                                                         | Reuse E4018/E4023; add if necessary                                               |
| Stages/obligations | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                           | Register new stages/obligations                                                   |
| Testing            | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                           | Adversarial/mutation/end-to-end                                                   |
| Baselines          | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                  | Regenerate Class D changes in the same commit                                     |
| Documentation      | RFC-027/011/010/039, SPEC, this design                                                | Revise/add 027c/011c                                                              |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work units remain outside this document’s scope:

- Complete Hoare logic for IO/concurrency/ownership;
- Native backends/translation validation/system-level work;
- Group/quotient/unit/physics/simulation domain libraries;
- Lean mathematics library/tactic ecosystem (not a general-purpose theorem prover).

---

## 14. Conclusion

The core of this design can be expressed in one sentence: **Programs are state transitions, types
are path-sensitive state predicates, specifications are relations, certificates are checked by a
small kernel, SMT/proof search is outside the TCB by default, conclusions require certificates, and
verified producers can be promoted.** It uses complete Π/Σ as its language foundation and combines
types/proofs/program logic/ownership/automation into an auditable acceptance compiler. It is not a
Lean clone; its differentiation lies in program logic and acceptance engineering.

Priority: **Π/Σ core first, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** Engineering proceeds in parallel tracks: A Π/Σ
core, B specification–implementation reconciliation/basic usability, and C verification-layer
prototype; M1 boundaries land first to avoid “specification promises > implementation usability.” No
stage uses “a stronger design” as its selling point; acceptance is based on “certificates pass the
kernel, diagnostics enable repair, and types do not lose information.”

This document is a design outline; RFC revisions use Section 9 as the checklist, and implementation
uses Section 10 as the roadmap. The next step is the Π/Σ core (starting with A-01 in §10.0 and
RFC-011c).
