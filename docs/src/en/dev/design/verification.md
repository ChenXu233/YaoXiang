---
title:
  'Verification Core Design Outline: Π/Σ, Path-Sensitive Hoare, Certificate Kernel, and Program
  Equivalence'
description:
  'Acceptance-oriented compiler: Π/Σ core, state model, certificate kernel, program equivalence
  specifications, and implementation roadmap'
---

# Verification Core Design Outline

> This is a design outline, not the body of an RFC or a task ledger. Semantic decisions are governed
> by RFC revisions; task contracts are governed by issues / AgentTeams.
>
> Authority chain: RFC (basis) → SPEC / design documents. This document proposes revisions to
> RFC-027, RFC-011, RFC-010, and RFC-039, and uses the child RFC-027c/011c to carry the new surface;
> it also provides an implementation roadmap. See Section 9 for the revision list and Section 10 for
> the implementation roadmap.

## 0. Summary

This design changes the compiler's core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates programs into
path-sensitive state transitions, automatically generates proof obligations, hands those obligations
to producers outside the TCB (symbolic execution, SMT, proof search) to find certificates, and has
the small kernel `Kernel::check` replay them step by step. Specifications are relations between
states: `pre/post`, `impl ≡ ref`, and `invariant`. Ownership, IO, units, and group actions are all
domain libraries over the same set of state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination, and
erasure. The verification layer—path-sensitive Hoare logic, the certificate kernel, and program
equivalence—is built on this core. It is not a Lean clone: its differentiation lies in program logic
and acceptance engineering, not in the core calculus, although the core calculus is a necessary
prerequisite. It addresses five concrete problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications/proof
   terms.
1. The trust root of proofs is SMT's `unsat`, not a certificate.
2. Types lose information in four places: numeric width, implicit conversions, path joins, and
   unknown types.
3. There is only single-program refinement, with no equivalence between programs.
4. There is no structured acceptance-diagnostics and repair loop.

Success criterion: a business theorem of the form `impl ≡ ref` is proved by a certificate checked by
the kernel, given a specification and axioms; an SMT/proof-search conclusion does not constitute
`Proved`; type holes have red-state test cases and a classification; and diagnostics can guide
external repairs.

## 1. Problems

### 1.1 The acceptance gap in automatic code generation

The cost of code generation is falling, while the cost of acceptance is rising. Tests are
probabilistic: they can show only that “this set of inputs did not trigger an error,” not that “all
inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but cannot
rule out errors in business semantics, units, numeric boundaries, or information lost after path
joins.

The typical defects in automatically generated code are not in “syntax/method names,” but in four
kinds of information-loss points:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and an
  operator's result type varies with operand position.
- Path insensitivity: refinements within a branch are lost after the join, leaving only the declared
  type after an `if`.
- Unknown/dynamic: an IR result type falls back to `TypeRef("?")`, and FFI returns opaque handles.
- Proof trust: SMT's `unsat` is treated directly as `Proved`, with no certificate and no kernel.

These are not abstract complaints that “the types are not strong enough,” but concrete
inconsistencies of criteria that can be identified in the repository.

### 1.2 The four information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` directly returns the **left operand's** type for `Int(_) + Int(_)`; it
  likewise returns the left operand's type for `Float(_) + Float(_)`.
- The operator interface's built-in scalar matching compares by “variant” and is insensitive to
  width; `Int(32)` and `Int(64)` are treated as the same type at dispatch.
- The `unify` operation in `TypeConstraintSolver` in turn requires `n1 == n2` for `Int(n1)` and
  `Int(n2)`.
- The consequence of these three inconsistent criteria is that `Int32 + Int64` is accepted and its
  result type may be `Int32`; `Int64 + Int32` may be `Int64`; and `a + b` and `b + a` may have
  different types. Mixed `Int + Float` always returns `Float(64)`, losing `Float32`. Assignment
  sites also permit implicit widening from `Int` to `Float`.

This is direct evidence that “two kinds of int are not one kind” and that “`+` changed.” It is not a
style issue; the type domain is broader than the business domain.

#### 1.2.2 Path joins lose refinements

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within a branch are removed by depth on `exit_scope`; the state after the join has no representation
of “disjunction.” Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path
```

Path sensitivity exists only within an individual branch and does not cross a join. This is a common
source of automatically generated code that “looks correct but has incorrect boundary behavior.”

#### 1.2.3 Unknown-type fallback

When the result type of a call cannot be determined, `expr_result_types` in `TypeCheckResult` falls
back on the IR side to the explicit unknown type `TypeRef("?")`. This is not the source language's
`Any`, but it is an internal “any hole” in the compiler: once the IR/backend receives an unknown
type, it can only handle it conservatively or dynamically.

FFI's `ExternRef`/`LibraryRef` are opaque handles, with no current contracts/ownership/lifetime
proofs. If the reflection draft (RFC-033) is adopted, it will open yet another dynamic surface.

#### 1.2.4 Proof trust

- The failure algebra has only `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `try_implication` in `layers/predicate.rs` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time into `Bool` (`proof_execution.rs`), rather than being
  proof terms replayed by the kernel.
- RFC-027's contract is “producer submits proof/certificate → kernel replays → verdict is
  determined.”

#### 1.2.5 Specification–implementation inversion

The specification already contains GAT (§6.2), conditional types (§8.1), type families (§8.2), and
dependent Σ records (§8.3); however, basic usability has not been aligned:

- No production implementation of record patterns can be found in `src/` (`Pattern::Record`/record
  pattern have zero hits); record destructuring in specifications/examples cannot be promised as a
  usable feature.
- Generic constraints (`T: Add`) have a corpus/tests, but coverage is incomplete (cross-module
  constraints, record fields, nested constraints, etc.; the historical boundaries of #511/#519).
- As a result, the specification promises more type features than users can actually use. This is a
  credibility problem, not merely a case of “documentation running ahead.”

The Π/Σ core is to absorb GAT/conditional types/type families/Σ, but it must proceed from the bottom
up: first make generic constraints and record patterns usable, then add GAT/conditional types/type
families/complete Π/Σ. 011c must no longer introduce “spec-only” features; every feature must have
an implementation/acceptance plan (see the comparison matrix in §10.2c).

### 1.3 Coverage and gaps in the existing RFCs

| RFC                                                                                                             | Covered                                                                                          | Gap required by this design                                                                                                       |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdicts, certificate/kernel design, SMT outside the TCB by default, Σ, termination | Kernel not implemented; three-argument `check` does not accept Γ; no inter-program equivalence; proof-function trust is undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier reading `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ         | No complete Π/Σ/inductive families/proof terms; no numeric/path/unknown precision policy                                          |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                             | Surface for numeric nominal types/units/quotient types                                                                            |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                             | Position of verification stage/certificate obligations/L2 specification elaboration                                               |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                                 | Resource logic/IO protocols/environment axioms                                                                                    |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                          | Adversarial test forms for certificates/kernel                                                                                    |

Conclusion: the existing RFCs are sufficient for the skeleton of a “proof pipeline,” but not for the
complete design of “path-sensitive Hoare + program equivalence + type precision.” The design must
**primarily modify, secondarily add**: rewrite RFC-027 for the kernel/Γ/SMT downgrade/proof-function
trust; rewrite RFC-011/010/SPEC for numeric/path/unknown precision; rewrite RFC-039 for
stages/obligations; carry L2 relational specifications in child RFC-027c; and carry the complete Π/Σ
core in child RFC-011c (see §9.9).

### 1.4 Design goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/dependent pairs/inductive families/proof
   terms/universes/defeq/elaboration/termination/erasure; it is the language foundation for the
   verification layer.
1. The kernel is the sole source of `Proved`; SMT/proof search only produces candidate certificates
   or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins preserve
   disjunctive information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence can be
   written and checked.
4. Type precision is sufficient to support these specifications: no losses across the numeric,
   nominal, path, and unknown dimensions.
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification–implementation consistency: every spec feature of the type system has an
   implementation/acceptance plan; there are no spec-only features.

**Non-goals (this phase)**

- Complete Hoare logic for IO/concurrency/ownership (start with pure functions, sequential
  execution, and a single resource);
- Native backends/translation validation (to be designed at the system level);
- Group/quotient/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works);
- Lean's mathematical library/tactic ecosystem/full mathlib; not a general-purpose theorem prover;
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by
  LLMs/tools are merely external inputs.

The Π/Σ core is a necessary investment, but “stronger” is not its goal; the goal is program
acceptance.

## 2. Core Model

### 2.0 Dependent-Type Core (Π/Σ): Language Foundation

The verification layer is not built on air: it requires a language core capable of expressing
“propositions/proofs dependent on values.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Content                                                                                          | Relationship to Existing Code                                                          |
| ---------------------- | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| Π type                 | `(x: A) -> B(x)`; dependent function; application; βη                                            | `DepFn` is a dormant seed; `Fn` does not support dependent return types                |
| Σ type                 | `(x: A, B(x))`; dependent pair; projection; Σ record                                             | `record_model`/Σ records are reused; `Struct` is extended                              |
| Inductive family       | `Vec(n)`、`Eq`、`Fin`、`List`; constructors/recursive eliminators/pattern matching               | `Enum`/`Struct` are ADT subsets; inductive families/recursive eliminators are required |
| Universe               | `Type_n` (internal levels); cumulativity; proof irrelevance                                      | `UniverseLevel` is a seed; complete checking is required                               |
| Definitional equality  | βδι, η, recursive-eliminator computation; normalization/convertibility                           | `defeq`/`normalize` are seeds; complete type-level support is required                 |
| Proof term             | Proposition = type; proof = inhabitant; erasure                                                  | RFC-027's `Certificate` is transitional; target = proof term                           |
| Elaboration            | Bidirectional checking, metavariables, implicit parameters, unification, error messages          | Existing HM inference must be migrated/coexist                                         |
| Termination/positivity | Structural recursion/well-founded recursion; positivity of inductive families; universe checking | The termination layer already exists; it must be internalized                          |
| Erasure                | Proofs/compile-time items do not enter the runtime layout                                        | Σ witness erasure already exists; it must cover the whole core                         |

**Why completeness is required**:

- L2 specifications need value-dependent quantification (`forall n: Nat, Vec(n) -> ...`), which the
  restricted subset cannot express.
- Proposition = type and proof = term are needed for the kernel to check proof terms, rather than
  merely trusting steps or a solver.
- Resources/protocols/units/group actions need dependent types to carry them (such as file-handle
  state, currency units, and vector length); these belong in the Π/Σ core rather than being syntax
  extensions to the current core.
- A unified term world (RFC-027 §4) requires types/propositions/proofs/programs/resources to share
  one term language.

**Costs**:

- Replacing/extending HM inference, monomorphization, and the `MonoType` representation; activating
  `DepFn` and reusing Σ records;
- Elaboration/defeq/termination/universes/inductive families are research-grade engineering;
  performance and error messages require long-term work;
- Existing corpora/tests must be migrated and classified. This is not “adding a feature”; it is
  replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core provides the **language/proof terms**; the verification layer provides **program
  logic** (State/Hoare/specifications/certificates).
- Kernel = dependent type checker; `LogicSignature` = axiom/library interface; SMT/proof search
  produces proof terms/lemmas.
- Path-sensitive Hoare logic can be encoded as a logic within dependent types, or as an independent
  judgment plus proof terms; either way, the kernel must check it.

### 2.1 Four Concepts

| Concept     | Semantics                                                               | Carrier                                                                    |
| ----------- | ----------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| State       | The path condition + refinement + resource assertion at a program point | `Γ`、`Ω`、`Ρ`                                                              |
| Transition  | `{P} stmt {Q}`; composition of sequence/branch/loop/call/IO             | Hoare rules                                                                |
| Spec        | A relation between initial/final states, or between two programs        | `pre/post`, equations at both ends, invariants (Type families/refinements) |
| Certificate | A proof term/derivation sequence (a proof term under Π/Σ)               | `Kernel::check` type checking                                              |

Two engines: the **Producer** (symbolic execution/SMT/proof search, outside the TCB) and the
**Kernel** (the sole trusted component). One loop: **diagnosis → repair → re-acceptance**.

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

The semantic definition of State:

```
State = (Γ, Ω, Ρ)
Γ : 路径条件（布尔命题的合取）
Ω : 精化映射（变量/字段/项 → 约束）
Ρ : 资源断言（所有权/句柄/协议状态）
```

- `Γ` contains facts established on the current control-flow path. Its sources are branch guards,
  `assert`, `match` patterns, and injections within evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` is the resource/IO-layer extension; it may be empty before phase 6.
- State is a semantic object; an implementation need not materialize one object per line. The
  symbolic executor maintains `(Γ, symbolic state)`, and State is an interpretation.

**Join**: the exit state of the branch `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = 按变量合并：保留两分支共同约束；不同约束以析取保存
Ρ_out = 资源断言必须两边一致；不一致即报错（资源不能“有时有、有时无”）
```

**Path splitting**: when disjunctive expressiveness is insufficient (for example, when exact integer
intervals are required), split the state by branch/guard and prove the same goal separately. Path
splitting is a precision fallback, not the default; by default, disjunctive joins control state
size.

**Evidence barrier**: function bodies/closure bodies/`spawn` bodies are barriers; facts from outside
the body do not enter it, and facts from inside it die when it exits. The current
`FlowSensitiveGamma` already has the barrier concept; this design elevates it to an explicit State
rule.

**Kill set**: when assigning to a `mut` variable, kill all Γ facts that refer to that variable; this
is conservative but sound. Path sensitivity does not mean “remembering every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of each statement is a state transition:

| Statement                    | Rule (summary)                                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------ |
| Assignment `x = e`           | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts that depend on `x`                                     |
| Sequence `s1; s2`            | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                |
| Branch `if c {s1} else {s2}` | Prove each branch separately; use the join from §2.2 for the exit                                            |
| Loop `while c {s}`           | Requires invariant `I`: `I ∧ c ⇒ wp(s, I)`, `I ∧ ¬c ⇒ Q`; termination is proved separately (variant/measure) |
| Call `f(a)`                  | Use the `pre/post` contract for `f`; arguments satisfy `pre`, and the return value satisfies `post`          |
| IO `read(f)`                 | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (phase 6)                        |
| `unsafe`/FFI                 | Boundary contract + runtime validation; validation code must not silently cross it (phase 6)                 |

**Forward vs. backward**: by default, use **strongest postconditions (SP)** for path-sensitive
inference because they directly produce State; when the target specification is a postcondition, use
**weakest preconditions (WP)** to generate obligations. The two are equivalent; the choice depends
on which side is easier to automate. Do not invent a second semantics.

**Obligation generation**: every transition point generates a verification condition (VC); a VC is a
proposition handed to a producer to seek a certificate. If the producer cannot produce one, the
result is `Unproven`; it must not be silently accepted. Loop invariants/call contracts/resource
protocols are inputs to VCs; when missing, they are supplied by a person/tool rather than guessed by
the compiler.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimal specification surface (current RFC-027 syntax: propositions are types, proofs are
functions; pre/post conditions use refinement types):

```
# Proposition/proof (RFC-027 §4.3)
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# Precondition: parameter refinement (RFC-027 §10)
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# Postcondition: return-value-dependent refinement (RFC-027 §10)
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

The proposition body of `CheckoutOptEquiv` contains business-function calls and therefore belongs to
the 027c relational propositions; current RFC-027 covers only data refinements such as
`Positive`/`Sorted`. The decision is **not to add keywords**: specifications use `Type`
families/refinements/proof functions; under Π/Σ, proposition = type and proof = term.

**Scopes**:

| Form                    | Meaning                                                                                      | Automation                                                               |
| ----------------------- | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| Universal               | Prove `impl ≡ ref` for all inputs                                                            | Requires induction/invariants; most difficult                            |
| Bounded/business domain | Verify within a domain (such as a shopping cart with ≤ N items), with a coverage certificate | Symbolic execution/enumeration can be used; often sufficient in practice |
| Property                | Prove only an invariant (inventory is not negative, total = sum of line items)               | Cheapest; possible at L1                                                 |

**Kinds of equivalence**:

- **Observational equivalence**: the same inputs produce the same outputs (pure functions);
- **Trace equivalence**: the same sequence of external interactions (IO/protocols);
- **Refinement**: the set of behaviors allowed by the implementation is ⊆ the set allowed by the
  specification;
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: the compiler can accept correctness only “relative to a specification”; it
cannot determine whether the specification matches the intended meaning. A person confirms the
specification; external parties may draft it, but cannot replace confirmation. This step is
irreducible.

### 2.5 Certificate: Proof Terms/Derivations, Γ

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
  context: Γ,                 // assumptions used by the certificate; they must be reconciled with the actual Γ
  conclusion: Proposition,
  subst: Substitution,
}
```

**The Γ argument is a hard requirement**: the current three-argument
`check(signature, certificate, proposition)` in RFC-027 §4 does not verify that `context` is the
actual Γ. When the producer is outside the TCB, a certificate can carry `[P]` and then prove `P`
with an `Assumption` step. This design defines the inputs to `Kernel::check` as
`(signature, certificate, proposition, Γ)`, and an `Assumption` step must match the actual Γ; this
is a semantic revision to RFC-027.

Under Π/Σ, the step structure above is replaced by proof terms; the step form is retained for
external lemma/axiom libraries (§4.9).

**Certificate lifecycle**: in phase 1, it is discarded after the kernel checks it (the check itself
is the purpose); in phase 4, cross-module caching/incremental reuse is added (invalidated by
`signature_hash`). Do not create a dead “certificate store” field in phase 1.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, and proof search; produces candidate
  certificates/hints/counterexamples; **outside the TCB by default**: conclusions require
  certificate/model verification; this does not imply poor implementation quality.
- **Kernel**: deterministic replay; does not search, guess, or fill in certificates; the sole source
  of `Proved`.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs must likewise be accepted or
  rejected by the kernel; diagnostics must be actionable.

### 2.7 An End-to-End Example

Business function: total shopping-cart price, including discounts. Types/functions use the current
syntax from RFC-011, RFC-010, and RFC-027:

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # Reference implementation: sum each item - discount
total_opt: (cart: Cart) -> Money = { ... }   # Optimized implementation: formula/cache

# RFC-027 §4.3: propositions are types, proofs are functions
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> Note: the proposition body of `TotalOptEquiv` contains business-function calls and therefore
> belongs to 027c's relational propositions. The current RFC-027 predicate pipeline covers only data
> refinements such as `Positive`/`Sorted`, not arbitrary function calls. The decision is **not to
> add keywords**: when a named specification is needed, use a `Type` family + proof function; do not
> introduce `theorem`/`≡`.

Acceptance path:

1. Type/unit checks for `total_ref`/`total_opt`: the same currency for `Money`; `+` does not
   implicitly widen.
2. Path-sensitive obligations: non-empty `cart`, discount range, nonnegative amounts.
3. Equivalence proof: structural induction over `Cart` (or bounded verification over the business
   domain); the State for each branch is combined by join.
4. The proof term/certificate is checked by the kernel; SMT provides only a hint.
5. Repair: if the totals differ on a branch, diagnostics provide a counterexample/obligation, and
   external code or the specification is repaired.

This example covers all four dimensions—type precision, path sensitivity, equivalence, and the
acceptance loop—and is a candidate vertical slice for phase 4.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current RFC-011/010/027 syntax (records, type families,
refinements, proof functions). Propositions involving business-function calls/cross-function
relations belong to 027c; units/dimensions belong to the P7 domain library. Comments mark these
points so that unimplemented syntax is not presented as current syntax.

#### 2.8.1 Numerical Simulation: Damped Harmonic Oscillator

```
Vec2: Type = { x: Float, y: Float }
Oscillator: Type = { pos: Vec2, vel: Vec2, omega: Float, gamma: Float }

Energy: (s: Oscillator) -> Float = {
    kinetic = 0.5 * (s.vel.x * s.vel.x + s.vel.y * s.vel.y)
    potential = 0.5 * s.omega * s.omega * (s.pos.x * s.pos.x + s.pos.y * s.pos.y)
    return kinetic + potential
}

# Reference: analytical/small-step; numerical: semi-implicit Euler (interfaces only shown here)
step_ref: (s: Oscillator, dt: Float) -> Oscillator = { ... }
step_num: (s: Oscillator, dt: Float) -> Oscillator = { ... }

# One-step energy error bound (027c relational proposition)
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

Acceptance points: one-step error bound; N-step drift bound via induction/invariants; SMT/interval
arithmetic provides only hints, while the certificate is checked by the kernel.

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

Acceptance points: `vel.x` remains exactly unchanged when there is no horizontal external force; `g`
affects only the vertical direction and therefore only `vel.y`; unit conversion is handled by the P7
domain library; cross-function equations belong to 027c.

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
implementation; Kahan's bound depends on input conditions (the example only shows its form).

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
bound; time jitter/overflow require separate resource/numeric contracts.

| Domain                  | Type/Function | Proposition                         | Automation                                   |
| ----------------------- | ------------- | ----------------------------------- | -------------------------------------------- |
| Numerical simulation    | Oscillator    | One-step energy error bound         | Interval/error analysis; inductive extension |
| Physics                 | Projectile    | Conservation of horizontal momentum | Symbolic simplification; exact equality      |
| High-precision numerics | Kahan         | Relative error bound                | Error analysis; reference implementation     |
| High-precision control  | PID           | Integral bound                      | Interval/linear arithmetic                   |

## 3. Type-System Changes

### 3.1 Integration of Path-Sensitive State

Existing foundations:

- `MonoType::Refined { base, constraint }` expresses refinements;
- `FlowSensitiveGamma` expresses path conditions;
- `record_model` / Σ expresses dependent record fields;
- `layers/ownership` expresses Move/Dup/borrows.

Required integration:

1. **Unified interpretation of State**: elevate the four levels of `check_predicate` (direct eval /
   Γ / SMT / proof function) to “judging a proposition over State”; `Γ`, `Ω`, and `Ρ` are three
   projections of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; preserve disjunctions at branch exits; when merging
   `Ω`, retain common constraints and store differing constraints disjunctively.
3. **Loop invariants**: the loop's `I` is provided by a person/tool (a small number, not one per
   line), or inferred from a template; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` enters the State transition; the call site does not inline the
   callee's body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction sites/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending decision)**:

| Option                      | Rule                                                                                                  | Advantages                                                         | Costs                                                      |
| --------------------------- | ----------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ---------------------------------------------------------- |
| A Strict nominal            | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` is required                            | Consistent with “two kinds of int are not one kind”; simple proofs | Existing mixed-width code becomes an error (class D)       |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type and carries an overflow contract | Less disruption; still provable                                    | Requires a lattice/axioms; result-type rules must be fixed |
| C Preserve current behavior | Left operand determines the type + width-insensitive                                                  | No changes                                                         | Exactly the bug in §1.2.1                                  |

**Recommendation**: use A in validation code; use B as a library for explicit `widen`. The reason is
not “the size of the change,” but correctness: the type of `a + b` cannot depend on operand order;
losing width produces silently incorrect types.

**Operator types**: each operator's domain/codomain/overflow/failure behavior should be written into
axioms rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: implement them as an L4 domain library, outside the kernel; the type layer
provides tags/dimension parameters, and the axiom layer provides group/monoid laws. Two
currencies/two units are not the same.

### 3.3 Isolation of unknown / any

- The source language has no `Any`; however, the IR's `TypeRef("?")` is an internal any hole. When
  validation code encounters an unknown type, it must report `Unproven`/an error and must not
  silently continue.
- FFI's `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  mode; runtime validation is performed at the boundary.
- If the reflection draft (RFC-033) is adopted, define a separate dynamic boundary; validation code
  disables it by default.
- Principle: **unknown may appear only at boundaries and must not cross validation code**.

### 3.4 Resource/IO Types (Phase 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprint.
- Linear/affine: a resource with `q=1` cannot be copied; `ref` is a shared resource; `q=0` is
  compile-time erasure.
- Protocols: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extension: frame rule for resource assertions; disjoint resources can be composed in
  parallel.
- Environment axioms: the semantics of the file system/network/DB are an explicit axiom library;
  proofs are relative to those axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Phase 4)

- New semantic surface: relations between two endpoints/proof obligations; the surface uses existing
  `Type` families/refinements/proof functions, with no new keywords.
- Reference implementation: `ref` is an executable function; a theorem asserts `impl ≡ ref`.
- Scope: universal/bounded/property; bounded verification includes a coverage certificate.
- Semantics: State-based relational Hoare logic/trace equivalence; pure functions use observational
  equivalence, while IO uses trace equivalence.
- Under the Π/Σ core, proposition = type and proof = term; equations between endpoints can be
  identity types/inductive families; the return type of a proof function is the proposition.
- This is a new language surface and has been assigned to child RFC-027c (see §9.7).

### 3.6 Boundary between the Type System and Proof System

- `defeq`/`normalize` are **trusted direct-decision rules** (a trusted normalizer), not producers.
- SMT is a **producer outside the TCB** (not trusted by default; it may be promoted after
  verification); `unsat` is only a hint.
- `Bool` proof functions are only migration compatibility (interpreter execution is a known trust
  assumption); under Π/Σ, one should write a proof term returning a proposition, checked by the
  kernel.
- The axiom library is a **trust surface**: it is registered, hashed, and auditable; the more axioms
  there are, the smaller the kernel must remain.
- Do not hide environment axioms inside the compiler; do not encode “the compiler thinks it is true”
  in the rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as a valid derivation step.” Fields are trimmed according to
the rule “implement only what has a consumer”; do not create empty shells.

| Field     | Purpose                                             | Phase 1                                   | Later                                  |
| --------- | --------------------------------------------------- | ----------------------------------------- | -------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Built-in Bool/Int/Type                    | Resource/unit/quotient-type extensions |
| rules     | Rules the kernel can replay                         | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules     |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom library/environment contracts    |
| libraries | Manifest + hash for axiom/proof libraries           | Empty                                     | User/project libraries                 |
| hash      | Covers sorts/rules/axioms/libraries                 | Mandatory                                 | Cross-module/cache key                 |

**Not doing**: phase 1 does not implement a complete manifest for `LibraryRef` and does not
implement consumers of the `space` classification for `sorts`. Fields without consumers are not
implemented and are recorded for later phases; this is more honest than creating an empty shell and
forgetting it later.

**Replaceable signatures**: the same kernel replays under arithmetic/resource/constructivist
signatures; certificates carry `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translation terms/bridging axioms/re-proving), with no implicit
transfer.

### 4.2 Certificate and ProofStep

Minimal certificate:

```
Certificate {
  signature_hash: ContentHash,
  proposition: Proposition,
  steps: [ProofStep],
  evidence_refs: [EvidenceRef],   // Empty in phase 1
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

| Rule       | Semantics                                        | Kernel check                                                                                     |
| ---------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------ |
| Eval       | The proposition normalizes to true under Γ       | Rerun normalization; do not use the producer's Boolean value                                     |
| Assumption | The proposition is a member of Γ                 | Reconcile each item with the actual Γ; do not accept a forged context carried by the certificate |
| ModelCheck | A counterexample model falsifies the proposition | Substitute the model and evaluate; only a false evaluation counts as Disproved                   |
| DefEq      | Type equality A ≡ B                              | Invoke the trusted normalizer; failure means Unproven                                            |
| AndIntro   | Derive P ∧ Q from P and Q                        | Structurally validate premises and conclusion                                                    |

`EvidenceRef` is not implemented in phase 1 (evidence = proof functions/axiom libraries/library
proofs). Proof functions follow a separate path in phase 1 (§4.6); they must not masquerade as
kernel evidence.

### 4.3 Kernel::check

Inputs:

```
check(signature, certificate, proposition, Γ) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `certificate` is a proof term; the `ProofStep` form is retained for external
lemma/axiom libraries (§4.9).

Checking order (every failed step returns `Unproven`, with no panic or ICE):

1. `certificate.signature_hash == signature.hash`; reject immediately if they differ.
2. `certificate.proposition == proposition`; reject if they differ.
3. `steps.len()` must not exceed the hard limit on replay steps; return `Unproven{BudgetExceeded}`
   if it does.
4. Replay each step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the actual Γ/evidence;
   - after applying `subst`, it is identical to `conclusion`;
   - the proposition in an `Assumption` step must be in the actual Γ;
   - `Eval`/`DefEq` rerun normalization in the kernel and do not read the producer's conclusion;
   - `ModelCheck` substitutes and evaluates in the kernel and does not read the producer's “sat”;
5. The final step has `conclusion == certificate.proposition`.
6. Return `Proved(checked)`; `checked` may be discarded in phase 1 and cached in phase 4.

`check` is a pure function: the same signature, certificate, proposition, and Γ return the same
result; it does not read the clock, read files, or call solvers. Budgets constrain only the
producer's search; kernel replay has an independent step limit.

### 4.4 Counterexample Verification

`SMTResult::Sat { model }` is not sufficient for `Disproved`. The process is:

1. The producer supplies `sat + model`.
2. The kernel substitutes the model's assignments into the proposition.
3. It performs normalization and evaluation:
   - `false` ⇒ generate `Disproved(model)` (a counterexample may be attached);
   - `true`/evaluation failure/unbound symbols ⇒ `Unproven` (a counterexample must not be
     fabricated).

This eliminates the category of “translation distortion causing false rejection of a valid program”
(the lesson of historical issue 561). Counterexample verification is a kernel direct-decision rule
and does not depend on the producer's model explanation.

### 4.5 SMT Downgrade

- `unsat` is only a `ProducerHint` (such as an SMT-LIB script or unsat core), never `Proved`.
- Before a proof-producing adapter is available, the arithmetic fragment uses the kernel's
  direct-decision rules (structural equivalence, constant folding, βδι reduction) and entries from
  registered proof libraries; SMT's `unsat` must not alone trigger `Proved`.
- `sat` is verified under §4.4; failure to verify produces `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; it must not be downgraded to an internal error.

**Behavior change**: programs that currently pass by relying on bare `unsat` become `Unproven`
(E4023). This is a class-D behavior change requiring user adjudication, regeneration of baselines in
the same commit, and item-by-item classification of the corpus. This is the cost of being
“trustworthy,” not a defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted and return `Bool`; they are not
proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function's return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is only **migration
compatibility**:

- Legacy code/migration: `Bool` proof functions are registered as known trust assumptions (the
  interpreter/IR/code generator is on the trust surface), and this is stated explicitly in
  RFCs/documentation.
- New code: a proof function returns a proposition rather than `Bool`; the kernel checks the proof
  term; the interpreter is outside the trust base.
- Migration interface: a `Bool` function may be bridged at the boundary into a proof term using
  `decide`/reflection, but the bridge itself must be audited.
- There is no silent channel where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in a `libraries` manifest with a content hash; certificates reference
  `(LibraryId, AxiomId)`.
- Built-in libraries (Int linear arithmetic, units, protocols) are also ordinary `LibraryRef`s and
  must not hardcode trust roots.
- Environment axioms (file system/network/DB) are explicit “contracts with the world”; proofs are
  relative to those contracts; runtime monitoring/contract tests provide a fallback.
- More axioms mean a larger trust surface; keep the kernel small, split axiom libraries by domain,
  and make them auditable/replaceable.

### 4.8 Trust-Base Checklist

The phase 1 trust base:

| Item                              | Trust status                   | Description                                                                                                                    |
| --------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------ |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                             |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel's direct-decision rules                                                                                     |
| Construction of Γ/State           | Trusted                        | Comes from type checking; boundary injection requires auditing                                                                 |
| Proof-function interpreter        | **Known trust assumption**     | Removed in phase 2                                                                                                             |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; it may be promoted after its implementation, translation, and assumptions are verified/audited |
| Backend/runtime                   | Outside the proof scope        | System-level work requires translation validation (a separate design)                                                          |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass of the form
`SMTResult::Unsat => Ok(())` through grep is a failure; proof-function trust assumptions must be
explicitly registered in documentation/code comments.

**Trust is relative**: being **outside the TCB** does not mean “unreliable.” A producer can be
promoted to trusted if its implementation, the translation from program obligations to its logic,
and the assumptions it depends on are verified/audited and incorporated into the TCB. The default is
not to promote it because the cost of verifying Z3 + the translation +
quantified/floating-point/array/nonlinear assumptions is far greater than checking certificates;
this is a trade-off in TCB size, not a rejection of SMT's power. Code authors/generators,
specification authors, and producers make three different claims: code versus specification,
specification versus intent, and producer versus certificate; the kernel is responsible only for the
last category. Code authors/generators are the primary source of bugs, specification authors are the
source of intent deviations, and producers are the source of automation errors; these are blocked
respectively by verification, human confirmation, and kernel-checked certificates. Saying that a
producer is outside the TCB does not mean that symbolic calculus itself is untrustworthy—if its
implementation, translation, and assumptions are verified, it can enter the TCB; excluding it by
default is a cost trade-off.

### 4.9 Kernel Form Under Π/Σ

Complete Π/Σ changes the kernel's form: it is no longer merely a “step replayer,” but a **dependent
type checker**.

- Proposition = type; proof = term; `Kernel::check(Γ, term, type, signature)` performs type checking
  (parameter order follows RFC-011c §5.8).
- `LogicSignature` remains an **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, environment contracts; not the whole type theory.
- `Certificate`/`ProofStep` are **transitional forms**: used for replaying steps from external
  lemma/axiom libraries; proofs internal to Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic is encoded using dependent types, or represented as an
  independent judgment + proof term; both are checked by the kernel.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; make `Refined` a predicate/refinement layer;
  reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

Decision: **do not add keywords**. Specifications use only existing constructs; see §5.1a for the
three rules, two general conventions, and review gates.

### 5.1a Intuition and Rule Budget

**Intuition = compressed rules + predictable composition + explainable errors.** It is not “like
natural language” or “fewer characters,” but that after learning a small number of rules, a person
can predict unseen combinations.

The basic specification surface has only three rules and two general conventions:

| Category     | Content                                                                                                                                                                                               | Form                                                                                                 |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family, whose body is a type expression; records and propositions are both type expressions, with `Type` unifying them | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function returning a proposition type                                                                                                                                                    | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = parameter type; postcondition = return type                                                                                                                                            | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Uppercase types, lowercase functions (the mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                                | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept, one form; retain only the canonical form. Mark synonyms/aliases as `legacy`; delete nonessential aliases directly in the implementation rather than retaining unlimited compatibility    | The concrete list is determined by the P0.7 matrix in §10.2c                                         |

“Essential” includes only published contracts/ABIs, existing-corpus migration, and external
toolchains; everything else is deleted directly. Deletions are recorded as class-D/breaking changes,
and baselines are regenerated in the same commit.

There is no other specification-specific syntax: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see D12 in §9.8); loop invariants
use refinement variables; proofs are functions, not a separate proof language.

**Advanced rules are isolated** (business-specification writers do not need to remember them):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading inferred by the compiler; the basic specification does not
  require it to be written manually.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule is added? Which old rule is removed? Adding without removing = rejection.
2. Is it a local desugaring of an existing rule? Introducing new semantics = not a syntax
   optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After a new user learns one page of rules + three examples, can they write a fourth domain? What
   is the syntax/semantics pass rate after AI receives 3–5 in-context examples?
5. Can an error message state the violated general rule + minimal counterexample + repair in one
   sentence?

**Known costs**:

- Every named specification takes two lines: proposition type + proof function; tooling sugar
  (snippets/formatters) may hide the boilerplate, but the syntax does not change.
- The body of `Type = { ... }` is a record or a proposition depending on its content
  (fields/expressions); these are two forms of type expression, not two rules; the canonical format
  aids readability.
- A refinement parameter repeats the value name (`PositiveFloat(dt)`); this is the general rule
  “refinement = type family applied to a value,” not a special case; library aliases/diagnostics can
  reduce the burden.

**Metrics**: time to write a specification for the first time, accuracy when predicting a fourth
domain, number of help queries, error rate; AI syntax/semantics pass rate, tokens, and number of
repair rounds. Do not use “looks good” as the acceptance criterion.

### 5.2 Kinds and Scopes of Equivalence

| Kind                      | Specification                              | Automation                         |
| ------------------------- | ------------------------------------------ | ---------------------------------- |
| Observational equivalence | Same inputs and outputs for pure functions | Symbolic execution/SMT/induction   |
| Trace equivalence         | Same/refined IO interaction sequences      | Session logic/coinduction; phase 6 |
| Refinement                | impl behavior ⊆ spec behavior              | Relational Hoare logic; phase 4    |
| Translation validation    | source ≡ IR ≡ machine                      | Compiler backend; system level     |

Choose one of three scopes: universal / bounded (business domain) / property. Phase 4 begins with
**pure functions + bounded/structural induction**; universal equivalence is added after induction
templates mature.

### 5.3 Business Templates

| Business              | Specification                                               | Type-Level Leverage                                 |
| --------------------- | ----------------------------------------------------------- | --------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`     | Permutation group action/quotient type; Money units |
| Discount/pricing      | `discount` is monotone and nonnegative; total is invariant  | Refinement/interval; units                          |
| Inventory             | Inventory ≥ 0; deduction does not exceed available quantity | Refinement/boundary; DB transaction protocol        |
| Reconciliation        | Sum of line items = summary; order-independent              | Permutation invariant; Σ record                     |
| Permissions/protocols | Operation sequence conforms to the protocol                 | Resource/protocol types (phase 6)                   |

### 5.4 Cost of Specifications

- A top-level specification cannot be omitted: provide a reference implementation, pre/post, or a
  property; external parties may draft it, but a person confirms it.
- Do not annotate every line of code; add only a small number of annotations at **loop
  invariants/call contracts/resource protocols**.
- The number of specification lines, automatic proof ratio, and verification time are product
  metrics.
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logical formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specification can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement needs a trusted backend; translation validation moves the
backend out of the trust base (by verifying each compilation rather than proving the entire LLVM).
This is the second use of L2 and a prerequisite for system-level design.

## 6. IO and Resources (Phase 6)

### 6.1 Resource Types

IO is not “flattening interactions into values.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` is not merely “returns String”; it declares resource state, the next protocol
step, and the payload's domain. A value is only a projection of one step of a protocol.

### 6.2 Resource Hoare Logic

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources can be composed
```

- Linear/affine: `File` has `q=1`; it cannot be copied; `ref` is a shared resource.
- Protocols: `use-after-close`, `double-close`, and `read-after-close` are type errors.
- Σ/records: dependencies/witness erasure for resource fields follow RFC-027 §14.

### 6.3 Environment Axioms and Monitoring

- File-system/network/DB semantics are not in the kernel; they are registered as axioms in
  `libraries`.
- The proof conclusion is “if the environment obeys the contract, the program's trace satisfies the
  specification.”
- Unprovable environment assumptions are covered by runtime monitoring/contract testing; proofs and
  monitoring are complementary.
- Axioms must not be hidden inside the compiler; every environment contract is hashed, replaceable,
  and auditable.

### 6.4 Concurrency

- `spawn`/`ref` require session types/dependent rely-guarantee/separation-logic extensions.
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; do them last
  in phase 6.
- Begin with sequential execution, a single resource, and finite states; then add multi-resource
  frame rules; finally add concurrency.

§7 has been deleted (no LLM/external-generator framework is introduced); the numbering is retained
to avoid breaking cross-document references.

## 8. Compiler Architecture and Phases

### 8.1 New Phases

The phase table in RFC-039 is exhaustively enumerable. This design requires:

| Phase                   | Purpose                                                                         | Ownership           |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates in the kernel; produce Proved/Disproved/Unproven            | L2 semantics        |
| ProofExecution          | Execute proof functions (phase 1); merge into the kernel in phase 2             | L1/L2 orchestration |

Whether to add a `Stage` variant depends on the topology of `Stage::ALL`/`ProgramKind::stages()` and
the obligation ledger; manual wiring is forbidden (RFC-039 §phase contract). Phase 1 may initially
place certificate checking after TypeCheck and before ProofExecution; phase 2 makes it explicit as
an enumerated phase.

### 8.2 Obligation Ledger

- Determine by auditing `TypeCheckResult` fields whether certificates/obligations are cross-phase
  products or facts within the tree.
- New fields must simultaneously update `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table; otherwise `check-obligations.py` will fail.
- Phase 1 does not put certificates in `TypeCheckResult` (there is no cross-phase consumer);
  certificate checking is completed within the sema tree to avoid bloating the obligation ledger.
- Register phase 4 caching/cross-module exports as obligations.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps.
- Support navigation from “why does this branch fail?”
- Do not display tactic state.
- Diagnostics come from the same source as E4018/E4023; do not create a separate system.
  Diagnostics/obligations/proof status are compiler UX, not an LLM/external-generator framework. CI
  accepts them by sha; failures cannot be merged.

### 8.4 Caching and Incrementality

- Cache certificates by `signature_hash` + proposition + Γ hash.
- Do this in phase 4; phase 1 only guarantees kernel checking and does not cache.
- Cache invalidation must be conspicuous; do not use “roughly compatible.”

## 9. RFC Revision Package

### 9.1 Principle: Primarily Modify, Secondarily Add

- If a correction can be made in place within an existing RFC, modify the existing RFC.
- Add an RFC only for a “new language surface/new semantic object.”
- Prefer a **child RFC** (027c/011c) rather than opening a new top-level RFC.
- An RFC revision must provide a rationale, a counterexample, and a status; it must not use SPEC as
  its basis (RFC is upstream of SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Downgrade, and Proof Functions

| Clause                               | Current                                                                | Revision                                                                                                                                                   |
| ------------------------------------ | ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check` input             | Three arguments (signature, certificate, proposition)                  | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` may reference only Γ variables                                                      |
| §4.2 `ProofStep.context`             | The certificate carries Γ, without reconciling it against the actual Γ | Delete the field; `GammaVar` must match the entry Γ; the certificate supplies no assumptions                                                               |
| §4.1 `CheckVerdict`                  | Risk of coexistence with the current `ProofResult`                     | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; a single failure-side algebra                                               |
| §8.1 Prohibition of `Unsat ⇒ Proved` | Already specified                                                      | Preserve it; acceptance criteria are in §8.7                                                                                                               |
| §8.3 proof-producing adapter         | Design                                                                 | Implement in phase 2; in phase 1, `unsat` is only a `ProducerHint`, and a missing certificate reports Unproven (approved option B)                         |
| §4.3 Proof functions                 | A kind of proof item                                                   | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is migration-only compatibility, with the trust assumption explicitly registered |
| §8.4 Budget/replay                   | Design                                                                 | The kernel's hard replay-step limit is independent of the producer budget; exceeding it reports Unproven                                                   |
| §4.1 `SortSpace`                     | Binary Proof/Data                                                      | Three-valued Data/Proof/TypeLevel + a space template; report an error when unsolved                                                                        |
| §13/§14 Erasure/Σ                    | Certificate/q=0/witness; per-family space                              | proof term/TypeLevel erasure; space template + TypeLevel field                                                                                             |

**Itemized checklist**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved option B, and the body of RFC-027 has been updated according to the
checklist; code proceeds under P4.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Clause               | Current                                                                | Revision                                                                                                                                                    |
| -------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numeric width        | `Int(w)` exists, but arithmetic/dispatch is width-insensitive          | Define “width is part of the nominal type”; the result type of `+` must not depend on operand order; mixed widths are either rejected or explicitly widened |
| Implicit conversion  | Assignment sites allow Int→Float; mixed arithmetic widens to Float(64) | Validation code forbids implicit conversion; use explicit `widen`/`to_float`; narrowing requires a check                                                    |
| Operator types       | Whitelisted fast paths + interface table                               | Write the domain/codomain/overflow of operators into axioms; the type checker uses axioms instead of hardcoding a widening table                            |
| Path join            | `FlowSensitiveGamma` has no join                                       | RFC-027 §12 adds join/disjunctive refinement; or the criteria for path split                                                                                |
| Unknown types        | `TypeRef("?")` fallback                                                | Unknown types in validation code produce an error/Unproven; boundaries (FFI/reflection) define contracts                                                    |
| Units/quotient types | None                                                                   | Implement as an L4 domain library outside the RFC-011 core; the type layer provides tags/dimension parameters                                               |

**Note**: the A/B numerical-policy choice (strict nominal vs. an explicit widening lattice) is a
class-D decision requiring user adjudication; first run a type-leak audit to obtain red-state data.

### 9.4 RFC-039: Phases, Obligations, and Architecture

| Clause                 | Current                            | Revision                                                                                                                                                            |
| ---------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Phase table            | 12 phases; no certificate checking | Add `VerificationElaboration`/`CertificateCheck` as candidates; or explicitly locate certificate checking within TypeCheck                                          |
| Obligation ledger      | `TypeCheckResult` field audit      | If certificates/obligations cross phases, register them in `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep them within the tree in phase 1 where possible |
| LSP capability routing | Existing semantic index            | Add a read surface for obligations/counterexamples/failed certificate steps; test by registration/consumption                                                       |
| ProgramKind/Stage::ALL | Exhaustive enumeration             | New phases must add variants and update topology/skip reasons; manual wiring is forbidden                                                                           |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Clause          | Current                                | Revision                                                                             |
| --------------- | -------------------------------------- | ------------------------------------------------------------------------------------ |
| Ownership model | Move/Dup/borrow tokens, SMT back-edges | Add resource logic/protocol types (phase 6); treat ownership as a resource predicate |
| IO/FFI          | No resource protocols                  | Handles/protocols/environment axioms; `unsafe` boundary contracts                    |
| Concurrency     | spawn/ref high-level semantics         | Session types/dependent rely-guarantee; implement last in phase 6                    |

### 9.6 RFC-036 / RFC-013: Tests and Diagnostics

- Tests: add forms for adversarial/mutation testing of certificates/kernel and for testing coverage
  certificates to the test specification.
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses `UnprovenReason::BeyondKernel` wording and adds no new code-table
  entry.
- If a new code is added, it must simultaneously update `locales/zh.json`/`locales/en.json` and the
  generator; this design does not do so.

### 9.7 Child RFC-027c: L2 Relational Specifications

**Why it is needed**: L2 needs a new **semantic object** (inter-program relations/proof
obligations), but **no new keywords**; the surface uses existing `Type` families/refinements/proof
functions and is not inserted into RFC-027's “compile-time predicate” body. The child RFC keeps
RFC-027's contract stable.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords);
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation);
- Universal vs. bounded vs. property;
- Interfaces with State/Hoare/certificate kernel;
- Relationship to translation validation/backend (interfaces only; no backend implementation).

**Decision**: the user selected B (modification + child RFC-027c). **Alternative A** (adding a
chapter to RFC-027) was discussed and rejected.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                             | Options                                                             | Recommendation                                                                      | User decision required?     |
| --- | ---------------------------------------------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | --------------------------- |
| D1  | Whether `Kernel::check` accepts Γ                    | Accept/reject                                                       | Accept                                                                              | Yes (RFC semantic revision) |
| D2  | Numeric-width policy                                 | A strict nominal/B explicit lattice/C current state                 | A (validation code) + B library                                                     | Yes (class D)               |
| D3  | Path join                                            | Disjunctive join/path split                                         | Disjunctive join by default, path split as fallback                                 | Yes (design choice)         |
| D4  | Phase 1 trust in proof functions                     | Bool execution/require proof term                                   | Migration-time Bool compatibility + explicit registration; new code uses proof term | Yes (trust assumption)      |
| D5  | L2 carrier                                           | 027c/merge into 027                                                 | **Decided: B (027c)**                                                               | Decided                     |
| D6  | Top-level specification form                         | Equation between endpoints/parameter + return refinement/both       | Begin with equation between endpoints + postcondition refinement                    | Yes (semantic choice)       |
| D7  | SMT downgrade                                        | Downgrade immediately/wait for adapter                              | Measure first, then downgrade                                                       | Yes (class D)               |
| D8  | Whether certificates cross phases/are cached         | Within the tree in phase 1/directly cross phases                    | Within the tree in phase 1, cached in phase 4                                       | No (engineering)            |
| D9  | Π/Σ core carrier                                     | 011c/040/merge into 011                                             | **Decided: A (011c)**                                                               | Decided                     |
| D10 | Order of Π/Σ core and verification layer             | Core first/parallel prototype/migrate later                         | **Decided: parallel (A/B/C)**                                                       | Decided                     |
| D11 | SMT trust strategy                                   | Small kernel + certificates/verified solver + translation/hybrid    | A small kernel + certificates by default; B/C later                                 | Yes (TCB trade-off)         |
| D12 | Whether to add keywords to the specification surface | Add theorem/requires/ensures/Prop/by / use only existing constructs | **Decided: add no keywords** (Type families/refinements/proof functions)            | Decided                     |

### 9.9 Child RFC-011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011's existing “generics/value
dependence” body; merging it would make RFC-011 difficult to read and review.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activation of `DepFn`; reuse of Σ
  records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                        | Assessment                                                                                                                       |
| ------ | ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| A      | Revise RFC-011 + child RFC-011c | Recommended; follows the same logic as 027c; RFC-011 retains the generics/value-dependence body, while 011c carries the Π/Σ core |
| B      | New top-level RFC-040           | Clean, but a new top-level RFC; overlaps with RFC-011 authority                                                                  |
| C      | Merge everything into RFC-011   | Overloads RFC-011; difficult to review                                                                                           |

**Decision**: A (011c). This follows the same logic as 027c: RFC-011 retains the
generics/value-dependence body, while 011c carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: one declarative sentence per item; check when complete; IDs are used for commits/issues;
design rationale is in §1–§9 and phase details are in §10.1–§10.10. Completion = deliverable +
corresponding tests/documentation + passing gates; acceptance details are not repeated here.
Progress: 10/69 (P0-00 through P0-09 completed).

#### P0 Contract and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision checklist (Γ/kernel/SMT/proof functions).
- [x] P0-04 Run the type-leak audit and classify failures.
- [x] P0-05 Produce the spec-feature comparison matrix.
- [x] P0-06 Produce the canonical/legacy/deletion list.
- [x] P0-07 Reproduce and record the data required for D1–D8.
- [x] P0-08 Build the P0 acceptance corpus and baseline snapshot.
- [x] P0-09 Close out P0: summarize deliverables, gates, and pending decisions.

**P0-04/05/06 deliverables**: [type-leak-audit.md](./type-leak-audit.md),
[spec-implementation-matrix.md](./spec-implementation-matrix.md),
[canonical-legacy-list.md](./canonical-legacy-list.md).

**P0-07/08/09 deliverables**: [d1-d8-measurements.md](./d1-d8-measurements.md),
[p0-acceptance.md](./p0-acceptance.md), [p0-closeout.md](./p0-closeout.md),
`tests/baselines/p0-acceptance.jsonl`.

#### Milestone M1

- [ ] M1 The comparison matrix and D1–D8 data are complete.

#### A Π/Σ Core (P0.5/P0.6)

- [ ] A-01 Define the core Term/Type/Context/Proof representations.
- [ ] A-02 Implement Π/Σ/universe/cumulativity checking.
- [ ] A-03 Implement defeq (βδι/η/recursive eliminators).
- [ ] A-04 Implement bidirectional elaboration/metavariables/implicit parameters.
- [ ] A-05 Integrate the `DepFn`/`MonoType`/HM migration interface.
- [ ] A-06 Build Π/Σ core tests and a corpus.
- [ ] A-07 Implement inductive families/recursive eliminators/pattern matching.
- [ ] A-08 Implement proof terms/`space`/erasure.
- [ ] A-09 Internalize termination/positivity/universe checking.
- [ ] A-10 Run adversarial/mutation tests.

#### Milestone M2

- [ ] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [ ] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [ ] B-02 Implement record patterns and exhaustiveness checking.
- [ ] B-03 Absorb GAT/conditional types/type families/Σ into 011c.
- [ ] B-04 Delete unnecessary legacy aliases.
- [ ] B-05 Establish the canonical format and example corpus.

#### Milestone M3

- [ ] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [ ] C-01 Run an obligation-generation/kernel-skeleton prototype on the existing subset.
- [ ] C-02 Validate three-rule specifications in the prototype.
- [ ] C-03 Build type-leak red-state cases.
- [ ] C-04 Build a prototype diagnostics/proof-status interface.

#### P1 Type Precision

- [ ] P1-01 Fix numeric width and operator result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path joins/disjunctions.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type cases and make them fail before passing.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interface.
- [ ] P2-02 Integrate proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Integrate LogicSignature axioms/libraries.
- [ ] P2-04 Integrate Γ/Assumption/ModelCheck.
- [ ] P2-05 Downgrade SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forged/tampered/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.

#### P3 Path State

- [ ] P3-01 Integrate the three State projections.
- [ ] P3-02 Add branch joins/disjunctions.
- [ ] P3-03 Integrate loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classification checks over the corpus.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface.
- [ ] P4-02 Write reference/optimized implementations.
- [ ] P4-03 Implement pure-function/bounded/structural-induction checking.
- [ ] P4-04 Pass one business-equivalence theorem end to end.
- [ ] P4-05 Measure specification lines/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice run on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare logic/frame rules.
- [ ] P6-03 Build environment axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource→multi-resource→concurrent tests.
- [ ] P6-05 Build rejection cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a systems-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build the canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof status.
- [ ] X-03 Build example corpora and toolchain examples.
- [ ] X-04 Integrate CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review the rule budget after every phase.

### 10.1 Phase Summary

| Phase                                           | Tasks                                                                                                                                      | Dependencies  | Acceptance                                                                                                       | Risk                   |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------------- |
| P0 Contract and Measurement                     | Finalize this document; type-leak audit red-state cases; RFC-027c/011c revision drafts                                                     | —             | Decisions D1–D12 have conclusions; audit has a failure list/classification                                       | Decision delays        |
| P0.5 Π/Σ Core Skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interface                                                        | P0's D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus migration is classified                  | Largest work unit      |
| P0.6 Inductive Families/Proof Terms/Termination | Inductive families/recursive eliminators/proof terms/termination/positivity/erasure                                                        | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                               | Research grade         |
| P1 Type Precision (on the Π/Σ Core)             | Numeric width/implicit conversion/path joins/unknown; red→green; baselines                                                                 | P0.5, D2/D3   | Red-state cases become green; valid programs have zero regressions (or item-by-item class-D adjudication)        | Destructive            |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom library; SMT downgrade; adversarial tests | P0.5/P0.6, P1 | Proof-term type checking; forged/unregistered axioms are rejected; no bypass to Proved                           | Larger trust surface   |
| P3 Path State                                   | State/join; branch disjunctions; loop-invariant interface; integration with P1/P2                                                          | P1, P2        | Refinements are preserved after an `if`; loop invariants are checkable; zero corpus drift or classification      | State explosion        |
| P4 L2 Slice                                     | Type families/refinements/proof functions; ref/opt; pure functions + bounded/structural induction; certificate kernel; metrics             | P2, P3        | One business-equivalence theorem passes; specification lines/automatic proof rate/verification time are measured | Specification cost     |
| P6 IO/Resources                                 | Resource types/protocols/frames/environment axioms; sequential single-resource→multi-resource→concurrent                                   | P2, P3        | Type errors such as use-after-close; environment contracts are auditable                                         | Concurrency is hardest |
| P7 Domain Library                               | Business (Money/permutations)/systems (resources)/simulation (tensors/units/conservation)                                                  | P4, P6        | One vertical slice per domain; metrics                                                                           | Scope creep            |

### 10.1a Parallel Tracks (Decided)

D10 selects parallelism. Three tracks:

| Track                                                         | Content                                                                                                     | Start/End | Merge Point                                         |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | --------- | --------------------------------------------------- |
| A Π/Σ Core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                              | P0 →      | M2 core MVP                                         |
| B Specification–Implementation Reconciliation/Basic Usability | Comparison matrix; usable generic constraints/record patterns; absorb GAT/conditional types/type families/Σ | P0 →      | M1 matrix; M3 basic usability                       |
| C Verification-Layer Prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype on the existing subset                  | P0 →      | Move track C onto the core after M2/M3; M4 L2 slice |

Merge points:

- M1: the comparison matrix is complete, with data for D2/D3/D6/D7.
- M2: the Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and track C moves onto the core.
- M3: basic usability (generic constraints/record patterns) passes; A/B are aligned.
- M4: the kernel + L2 slice run on the core.

The tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring a
“spec-only feature” into a merge.

P5 has been deleted (no LLM/external-generator framework is introduced); the P6/P7 numbering is
retained.

### 10.2 P0: Contract and Measurement

Deliverables:

- Finalize this document (the design outline);
- Specification–implementation comparison matrix (input to §10.2c);
- RFC-027 revision draft (Γ argument, SMT landing criteria, proof-function trust);
- RFC-011/010/SPEC revision drafts (numeric/path/unknown);
- RFC-011c draft (Π/Σ core);
- RFC-039 phase/obligation revision draft;
- Type-leak audit red-state case list and measured results;
- Conclusions for decision table D1–D12.

Delivered: [P0-04 audit](./type-leak-audit.md), [P0-05 matrix](./spec-implementation-matrix.md),
[P0-06 list](./canonical-legacy-list.md).

Not included: production-code changes; only temporary patches/measurements in a scratch batch tree.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ type representation and checking; activate `DepFn`; `MonoType`/HM migration interface;
2. Universes/cumulativity/`space`/proof irrelevance;
3. Definitional equality (βδι/η/recursive eliminators); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit parameters/error messages;
5. Tests: dependent functions/pairs, universes, defeq; classification of existing-corpus migration.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; existing corpora are not broken (or every change is adjudicated).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursive eliminators/pattern matching (Vec/Eq/Fin/List);
2. Proof terms / `space` / proof irrelevance / erasure;
3. Internalize termination/positivity/universe checking;
4. Interface with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursive eliminators work end to end; proof-term checking;
termination/positivity/erasure criteria; adversarial tests.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every feature of the type-system specification × specification section ×
   implementation location × test × target phase;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps;
3. Record patterns: parser/checker/exhaustiveness; make them work from zero;
4. GAT/conditional types/type families/Σ: absorb them into 011c; explicitly defer/delete anything
   that cannot be absorbed;
5. Rule: 011c adds no spec-only features; every feature has an implementation/acceptance plan.
6. Canonical/legacy/deletion: establish one canonical form for every synonym/alias; delete
   nonessential legacy forms immediately; record deletions as class D.

Acceptance: the matrix is complete; generic constraints/record patterns pass end to end;
GAT/conditional types/type families/Σ have a destination; there are no spec-only features.

### 10.3 P1: Type Precision (on the Π/Σ Core)

Build on the Π/Σ core's defeq/elaboration; do not assume the old HM/MonoType representation.

Tasks:

1. Numeric width: `Int32+Int64` in both orders, `Int32*Int32`, `Mod`, `Float32+Float64`,
   `Int+Float`; make each fail before passing;
2. Implicit conversion: assignment-site Int→Float; explicit `widen`/`narrow`;
3. Path join: after `y = if x > 0 { x } else { -x }`, establish `y >= 0`; use a disjunctive join or
   path split;
4. Unknown: report an error/Unproven for `TypeRef("?")` in validation code; FFI contracts;
5. Nominal types: mix `UserId`/`OrderId`, `Int`/`Count`.

Acceptance: every red-state case fails before passing; valid programs have zero regressions (class-D
changes adjudicated item by item); corpus/IR baselines are regenerated in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. Kernel = dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` as the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environment contracts);
3. Retain `Certificate`/`ProofStep` as a transition form for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/budget overruns; removing the kernel must fail.

Acceptance: proof-term type checking; forged/unregistered axioms are rejected; no bypass to
`Proved`; SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 are updated; class-D behavior
changes are adjudicated.

### 10.5 P3: Path State

Tasks:

1. Unified interpretation of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunctions; kill/barrier rules;
3. Loop-invariant interface (provided by a person/tool; the compiler does not guess);
4. Integration with Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements are preserved after a join; loop invariants are checkable; unknown is not
treated as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimal specification surface (Type families/refinements/proof functions; no new keywords);
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure functions/bounded verification/structural induction;
4. Proof-term/certificate kernel checking;
5. Metrics: specification lines/automatic proof ratio/verification time.

Acceptance: one business-equivalence theorem passes; failures produce counterexample/obligation
diagnostics; nothing is silently accepted.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare logic/frame rules;
3. Environment axiom library/runtime monitoring;
4. Sequential single-resource→multi-resource→concurrent.

Acceptance: use-after-close/double-close/protocol-order violations are rejected by types/proofs;
environment contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- Systems: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Build only one vertical slice per domain; “the complete domain library” is not phase acceptance.

### 10.10 Do Not Do This Now

- Lean's mathematical library/tactic ecosystem/full mathlib (do not build a general-purpose theorem
  prover);
- Complete IO/concurrency Hoare logic (phase 6);
- Core implementations for groups/quotient types/units/physics/simulation (touch these only while
  building domain-library slices);
- Native backends/translation validation (separate system-level design);
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by
  LLMs/tools are merely external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel Soundness

| Test                                                                  | Expected                            |
| --------------------------------------------------------------------- | ----------------------------------- |
| Tamper with a certificate step's conclusion                           | Unproven                            |
| Proof term's type does not match                                      | Unproven                            |
| Unregistered axiom/library entry                                      | Unproven                            |
| Replace `signature_hash`                                              | Unproven                            |
| Unregistered rule                                                     | Unproven                            |
| Certificate carries a fake Γ / Assumption is absent from the actual Γ | Unproven                            |
| Sat model does not satisfy the negated proposition                    | Unproven (must not be Disproved)    |
| Exceeds the replay-step limit                                         | Unproven                            |
| Valid certificate                                                     | Proved, with reproducible `checked` |

Adversarial tests must include “red before green” evidence; removing the kernel must fail (mutation
testing).

### 11.2 Type Precision

- Numeric: both operand orders, widths, mixed types, `Mod`, `Float32/Float64`;
- Path: disjunctions/refinements after a join;
- Unknown: rejected by validation code;
- Nominal: type mixing is rejected/explicitly converted.

### 11.3 End to End

- A business-equivalence theorem (P4) passes;
- Specification lines/automatic proof ratio/verification time/false-positive rate are measured;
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

When changing RFCs, additionally run:

```
python scripts/rfc/check_tracking.py
```

### 11.5 Baselines and Behavior Changes

- P1/P2 behavior changes (width rejection, SMT-only becoming Unproven) are class D: user
  adjudication + baseline regeneration in the same commit + manual diff review;
- Corpus/IR snapshots must not be changed merely because they “turned red”; classify first, then
  change them;
- Do not delete tests to make them green; test retirement goes through three gates
  (clause/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Description                                                                               | Mitigation                                                                                                  |
| -------------------------------------- | ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence cannot be automated for arbitrary programs                          | Restrict the fragment/use bounded verification/properties; report Unproven rather than guessing             |
| Specification bottleneck               | Formalizing business intent is costly; an incorrect specification yields incorrect proofs | External drafting + human confirmation; reference implementations lower the barrier                         |
| Trust chain                            | The kernel is trusted, but the interpreter/backend/environment are not within the proof   | Explicitly register this in phase 1; use proof terms in phase 2; translation validation at the system level |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade   | Phase P0.5/P0.6; begin with Π/Σ/defeq/elaboration; defer inductive families/proof terms                     |
| Performance                            | Certificate generation/replay/caching may slow compilation                                | Budgets/incrementality/caching; begin with small fragments                                                  |
| Errors in external proof generation    | External proofs are outside the TCB by default                                            | The kernel rejects them; diagnostics support repair; no silent acceptance                                   |
| Incorrect axioms                       | Incorrect axioms make proofs meaningless                                                  | Manifest/hash/auditing; small kernel; split axioms by domain                                                |
| Scope creep                            | Business/systems/simulation/groups/units are all desired                                  | One core, many libraries; one vertical slice per phase                                                      |
| Specification–implementation inversion | The specification runs ahead, while basic features are unusable                           | Comparison matrix in §10.2c; parallel basic-usability track; 011c adds no spec-only features                |
| RFC process                            | Reviewing/amending/adding RFCs is costly                                                  | Start with 027c/011c; prioritize modifications                                                              |

### 12.2 Open Questions

1. Should the top-level specification begin with `impl ≡ ref` or pre/post? (D6)
2. What form and level of trust should a bounded-verification “coverage certificate” have?
3. How should the size of disjunctions at path joins be controlled (pruning/abstraction)?
4. How should typed proof terms for proof functions remain compatible with existing `Bool` proof
   functions?
5. Who maintains environment axioms for resources/IO, and how are they versioned?
6. When and through what interface should groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module exports (phase 4)?
9. Should the Π/Σ core be carried by 011c or 040? (D9)
10. What is the phase order of the Π/Σ core and verification layer: core first/parallel
    prototype/migrate later? (D10)
11. What is the SMT trust strategy: small kernel + certificates / verified solver + translation in
    the TCB / hybrid? (D11)

### 12.3 Unverified

- The existing behavior cited in this document (width merging, path joins, `TypeRef("?")`, blind
  trust in SMT, and proof-function execution) comes from repository searches/reading; P0's audit
  must reproduce it on a frozen revision and must not treat this document as measured evidence.
- RFC clause line numbers/section numbers follow the current `dev` body; recheck them before
  revising.
- Performance/coverage numbers have not been measured before P4 and must not be hard-coded as
  targets.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                                 |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | The path condition + refinement + resource assertion at a program point                                                                                                 |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                             |
| Spec               | Pre/post, equation between endpoints, invariant (expressed with Type families/refinements)                                                                              |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                                 |
| Producer           | A component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply that its implementation is unreliable |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                                 |
| CheckedCertificate | A certificate verified by the kernel                                                                                                                                    |
| VC                 | Verification condition                                                                                                                                                  |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                            |
| Γ/Ω/Ρ              | Path condition/refinement map/resource assertion                                                                                                                        |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                                |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                           |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                                     |
| Proof term         | Inhabitant of a proposition; Curry-Howard                                                                                                                               |
| elaboration        | Implicit parameters/metavariables/bidirectional checking                                                                                                                |
| defeq              | Definitional equality after βδι/η/recursive-eliminator reduction                                                                                                        |
| Universe           | Type_n (internal levels); prevents Girard's paradox; propositions and data share universes, distinguished by the `space` reading                                        |
| Erasure            | Proofs/compile-time items do not enter the runtime                                                                                                                      |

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
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four layers/phases/obligations         |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Ownership/borrow proofs                |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Tests/gates                            |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | Type-system specification              |
| [01-architecture](../architecture/01-architecture.md)                                                           | Layers/phases/obligations              |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-correction routing   |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                   |
| [coding-rules](../coding-rules.md)                                                                              | Coding rules                           |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                    |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinements), `layers/equivalence.rs` (equality), `judgement.rs` (judgment points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (phases), `src/driver/obligations.rs`
(obligation ledger).

### 13.4 Change Checklist (Synchronize During Implementation)

| Category           | File/Directory                                                                        | Changes                                                                           |
| ------------------ | ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Π/Σ Core           | Type representation/checker/elaboration                                               | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration |
| Kernel             | `src/frontend/core/sema/kernel/`                                                      | New: signature/certificate/check/rules/tests/README                               |
| Proof Types        | `src/frontend/core/sema/proof/`                                                       | CheckVerdict; certificate/proposition types; Γ argument                           |
| Refinement Layer   | `src/frontend/core/sema/layers/predicate.rs`                                          | Integrate kernel; downgrade SMT; ModelCheck                                       |
| Path State         | `assumptions.rs`、`checker/refinement.rs`                                             | join; State interpretation; loop invariants                                       |
| Basic Usability    | parser/checker/pattern matching                                                       | Generic constraints end to end; record patterns; exhaustiveness                   |
| Numeric Precision  | `operators.rs`、`inference/expressions/mod.rs`、`solver.rs`、`operator_interfaces.rs` | Width as nominal; explicit widening; operator axioms                              |
| Unknown Types      | `types.rs`、`checker/interface.rs`、IR/lower                                          | Tighten `TypeRef("?")`; FFI contracts                                             |
| L2                 | Syntax/frontend/checker                                                               | Type families/refinements/proof functions; vertical slice                         |
| Diagnostics        | `codes/e4xxx.rs`、`locales/*`                                                         | Reuse E4018/E4023; add if necessary                                               |
| Phases/Obligations | `driver/stage.rs`、`driver/obligations.rs`、01-architecture                           | Register new phases/obligations                                                   |
| Tests              | `sema/kernel/tests/`、`layers/tests/`、`tests/integration/`                           | Adversarial/mutation/end-to-end                                                   |
| Baselines          | `tests/baselines/`、`src/middle/ir/tests/snapshots/`                                  | Regenerate class-D changes in the same commit                                     |
| Documentation      | RFC-027/011/010/039, SPEC, this design                                                | Revise/add 027c/011c                                                              |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work units remain outside its scope:

- Complete IO/concurrency/ownership Hoare logic;
- Native backends/translation validation/system level;
- Group/quotient/unit/physics/simulation domain libraries;
- Lean's mathematical library/tactic ecosystem (not a general-purpose theorem prover).

---

## 14. Conclusion

The core of this design can be summarized in one sentence: **programs are state transitions, types
are path-sensitive state predicates, specifications are relations, certificates are checked by a
small kernel, SMT/proof search are outside the TCB by default and their conclusions require
certificates; they may be promoted after verification.** It uses complete Π/Σ as its language
foundation and combines types/proofs/program logic/ownership/automation into an auditable acceptance
compiler. It is not a Lean clone; its differentiation lies in program logic and acceptance
engineering.

Priority: **first the Π/Σ core, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** Engineering-wise, use parallel tracks: A Π/Σ
core, B specification–implementation reconciliation/basic usability, and C verification-layer
prototype; land the M1 matrix first to avoid “specification promises > implementation availability.”
No phase should use “a stronger design” as its selling point; acceptance means “the certificate can
pass the kernel, diagnostics can support repair, and types do not lose information.”

This is a design outline; RFC revisions use Section 9 as the checklist, and implementation follows
the roadmap in Section 10. The next step is P0: finalize this document, produce the RFC revision
drafts, and run the type-leak audit.
