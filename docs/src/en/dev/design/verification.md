---
title:
  'Verification Core Design Outline: Π/Σ, Path-Sensitive Hoare, Certificate Kernel, and Program
  Equivalence'
description:
  'Acceptance-oriented compiler: Π/Σ core, state model, certificate kernel, program equivalence
  specifications, and implementation roadmap'
---

# Verification Core Design Outline

> This document is a design outline, not the body of an RFC or a task ledger. Semantic decisions are
> governed by RFC revisions; task contracts are governed by issues / AgentTeams.
>
> Authority chain: RFC (the basis for decisions) → SPEC / design documents. This document proposes
> revisions to RFC-027, RFC-011, RFC-010, and RFC-039, and carries the new surfaces in sub-RFCs
> 027c/011c; it also provides an implementation roadmap. See §9 for the revision list and §10 for
> the implementation roadmap.

## 0. Abstract

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates programs into
path-sensitive state transitions, automatically generates proof obligations, hands those obligations
to producers outside the TCB (symbolic execution, SMT, proof search) to find certificates, and has a
small kernel, `Kernel::check`, replay them step by step. Specifications are relations between
states: `pre/post`, `impl ≡ ref`, and `invariant`. Ownership, IO, units, and group actions are all
domain libraries over the same set of state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination/erasure.
The verification layer (path-sensitive Hoare, certificate kernel, program equivalence) is built on
this core. It is not a Lean clone: its differentiation lies in program logic and acceptance
engineering, not in the core calculus, but the core calculus is a necessary prerequisite. It
addresses five concrete problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications/proof
   terms;
1. The trust root of proofs is SMT’s `unsat`, not certificates;
2. Types lose information in four places: numeric width, implicit conversions, path joins, and
   unknown types; obligations are silently skipped in six shapes, and SMT translation is
   inconsistent with language evaluation (§1.2.6, §1.2.7);
3. There is only single-program refinement, not equivalence between programs;
4. There is no structured acceptance-diagnostics and repair loop.

Success criterion: a business theorem of the form `impl ≡ ref`, given a specification and axioms, is
proved by a certificate checked by the kernel; SMT/proof-search conclusions do not constitute
`Proved`; type leaks have red-state test cases and classifications; and diagnostics can guide
external repairs.

## 1. Problems

### 1.1 The acceptance gap for automatically generated code

The cost of code generation is falling, while the cost of acceptance is rising. Testing is
probabilistic: it can only establish that “this set of inputs did not trigger an error,” not that
“all inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but
cannot rule out business semantics, units, numeric boundaries, or information loss after path joins.

The typical defects in automatically generated code do not lie in “syntax/method names,” but in six
classes of information-loss points:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and operator
  result types vary with operand position;
- Path insensitivity: refinements within branches are lost after a join, leaving only the declared
  type after an `if`;
- Unknown/dynamic types: IR result types fall back to `TypeRef("?")`, and FFI returns opaque
  handles;
- Proof trust: SMT’s `unsat` is directly treated as `Proved`, with no certificate and no kernel;
- Silently skipped obligations: verification conditions are generated only at some syntactic
  positions, and an entire obligation is skipped when a value is unknown, allowing the program to
  pass without diagnostics;
- Unfaithful translation: operators whose SMT encoding differs from the language’s evaluation
  semantics are translated as “similar operators,” causing a “true” result to be false under the
  language semantics.

These are not abstract complaints that “the types are not strong enough,” but concrete
inconsistencies that can be identified in the repository.

### 1.2 Information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` directly returns the **left operand’s** type for `Int(_) + Int(_)`; it
  likewise returns the left operand’s type for `Float(_) + Float(_)`.
- Built-in scalar matching in the operator interface compares by “variant” and is width-insensitive;
  `Int(32)` and `Int(64)` are treated as the same at dispatch.
- The `unify` operation of `TypeConstraintSolver` in turn requires `n1 == n2` for `Int(n1)` and
  `Int(n2)`.
- The consequence of these three inconsistent criteria is that `Int32 + Int64` is accepted and may
  have result type `Int32`; `Int64 + Int32` may have type `Int64`; and `a + b` may have a different
  type from `b + a`. Mixed `Int + Float` always returns `Float(64)`, losing `Float32`. Assignment
  sites also permit implicit widening from `Int → Float`.

This is direct evidence that “two kinds of int are not one kind” and that “`+-` changed.” It is not
a style issue; the type domain is broader than the business domain.

#### 1.2.2 Refinements are lost at path joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within a branch are removed by depth at `exit_scope`; the state after a join has no representation
of “disjunction.” Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path
```

Path sensitivity exists only within an individual branch and does not cross a join. This is a common
source of automatically generated code that “looks correct but is wrong at boundaries.”

#### 1.2.3 Unknown-type fallback

The `expr_result_types` field of `TypeCheckResult` falls back to the explicit unknown type
`TypeRef("?")` on the IR side when the result type of a call cannot be determined. This is not the
source language’s `Any`, but it is the compiler’s internal “any hole”: after receiving an unknown
type, the IR/backend can only handle it conservatively or dynamically.

`ExternRef`/`LibraryRef` in FFI are opaque handles, and currently have no
contract/ownership/lifetime proofs. If the reflection draft (RFC-033) is adopted, it will open yet
another dynamic surface.

#### 1.2.4 Proof trust

- The failure algebra contains only `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `try_implication` in `layers/predicate.rs` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time into `Bool` (`proof_execution.rs`), rather than being
  proof terms replayed by the kernel.
- The RFC-027 contract is “producer submits proof/certificate → kernel replays → verdict.”

#### 1.2.5 Specification–implementation inversion

The specification already contains GATs (§6.2), conditional types (§8.1), type families (§8.2), and
dependent Σ records (§8.3); however, basic usability has not been aligned:

- Record patterns cannot be found as production implementations under `src/`
  (`Pattern::Record`/record patterns have zero matches); record destructuring in the
  specification/examples cannot be promised as an available feature.
- Generic constraints (`T: Add`) have corpus/test coverage, but coverage is incomplete
  (cross-module/record-field/nested constraints, etc.; the historical scope notes in #511/#519).
- Result: the specification promises more type features than users can actually use. This is a
  credibility problem, not merely a case of “the documentation running ahead.”

The Π/Σ core is to absorb GATs/conditional types/type families/Σ, but it must proceed bottom-up:
first make generic constraints/record patterns available, then add GATs/conditionals/type
families/complete Π/Σ. 011c must no longer specify “spec-only” features; every feature must have an
implementation/acceptance plan (see the comparison matrix in §10.2c).

#### 1.2.6 Obligations are silently skipped

RFC-027 §3.4 and §12.2 require an unproved obligation to be a compilation error. The current
pipeline skips entire obligations in six shapes, allowing programs to pass without diagnostics. The
table below presents results measured on 2026-12-12 at revision `60166139e` using
`yaoxiang-rs check` and `run`; the red-state criteria and minimal sources are in
`tests/integration/type_leak_audit.rs`:

| Shape                   | Minimal program                                                                                                                                                                                                                                              | Measured result                                                                  |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------- |
| Unknown value           | `f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }` (`NonNeg` means `{ n >= 0 }`); control: when `y` is the constant `0 - 5`, E2030 is reported                                                                                                            | Passes; at runtime returns `-5`                                                  |
| Syntactic site          | The function body is written as `{ return divide(x, y) }` or `v: Int = divide(x, y) + 1`, where `divide: (a: Int, b: IsPositive(b)) -> Int`; control: when the function body is directly `divide(x, y)`, E4018 is reported                                   | Passes; the latter encounters division by zero at runtime, E6001                 |
| Multiple free variables | `h(p, p + 1)`, where `h: (x: Int, y: SumUpTo(x, y)) -> Int` and `SumUpTo` means `{ s == n * 2 }`, with `p` a function parameter; control: E4018 is reported when the arguments are the constants `h(3, 4)`                                                   | Passes; returns `4` at runtime, although the type claims `y == 2 * x`            |
| Self-cycle              | After `mut z: NonNeg(z) = 3`, execute `z = 0 - 5`; control: assigning to a dependent variable (`s: Inv(i, s)` followed by `i = 7`) reports E4018                                                                                                             | Passes; returns `-5` at runtime                                                  |
| Loop invariant          | `mut s: Inv(i, s) = 0`, with loop body `s = s + 5; i = i + 1` (`Inv` means `{ s == i }`); control: writing the same two assignments outside the loop reports E4018                                                                                           | Passes; with `n = 3`, returns `15` at runtime, although the type claims `s == i` |
| Termination             | Bind `Terminates(0 - i)` or `Terminates(i)` to `while true { i = i + 1; i }`; use `while i > 0 { if c { i = i - 1 } }` with `i: AtMost(10, i)`. Control: a non-decreasing measure on a bounded loop reports E4022, and unconditional increment reports E4021 | Passes; neither terminates at runtime                                            |

The causes differ:

- **Unknown values and multiple free variables**: when an obligation’s free variables have no known
  value at the current program point, or when call arguments cannot be reduced to constants,
  `checker/refinement.rs` skips the obligation directly, for the same underlying reason as §1.2.2;
- **Syntactic site**: argument obligations are generated only at three statement sites (a binding
  with a type annotation, an assignment whose right-hand side is directly a call, or an expression
  statement that is directly a call). Calls after `return` or nested inside another expression are
  not included;
- **Self-cycle**: when registering dependencies, `proof/dep_graph.rs` excludes the variable itself,
  so assignment to a refined variable does not trigger revalidation;
- **Loop invariant**: assignments in the loop body are not revalidated. Revalidating assignments one
  by one would not be suitable for multivariable invariants in the first place; the correct
  criterion is the exit verification condition in RFC-027 §6;
- **Termination**: when the loop condition is `true`, an explicit measure is not evaluated; measure
  strategies 3 and 4 treat a decrement in a conditional branch as executing on every iteration.
  Failure to establish well-foundedness still passes. This was previously permitted by RFC-027a
  (direction only, without rejection), contradicting RFC-027 §6.8 and §12.2; the clauses in the two
  RFCs have now been unified as hard obligations.

Classification: the first five rows and the path obligations for termination violate existing
clauses and belong to Class A, to be fixed in the normal red-to-green order. Making termination
well-foundedness a hard obligation is a user-visible behavior change in Classes D/F and requires a
user decision before implementation.

#### 1.2.7 SMT translation is inconsistent with language evaluation

`proof/smt/translate.rs` translates integer `/` to SMT-LIB `div` and `%` to `mod`. SMT-LIB integer
division is Euclidean division; in the language, `/` truncates toward zero and `%` yields a
nonnegative remainder (measured on 2026-12-12 at revision `60166139e`: `-1 / 2 = 0`, `-7 / 2 = -3`,
`-7 % 2 = 1`). The two disagree on negative dividends, and the bare trust channel in §1.2.4 turns
this into false acceptance:

| Minimal program                                                                                                                                                                | Measured result                                                                         |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| The predicate `{ a >= a / 2 }` is called under the path condition `-1 <= x <= 0` via `take: (a: HalfGe(a)) -> Int`; control: the constant argument `take(0 - 1)` reports E4018 | Passes; returns `-1` at runtime—under the language, `-1 / 2 = 0`, so `-1 >= 0` is false |

The SPEC does not define the semantics of `/` and `%` for negative operands, and their divisibility
identity does not hold (`(0 - 7) / 2 * 2 + (0 - 7) % 2 = -5`). The semantics are to be decided by
the SPEC (Q9 in the [B1 design draft](./numeric-widths.md)); before the decision, the verification
layer does not translate these two operators, and obligations containing them return `Unproven`
(RFC-027 §8.3). Classification: Class B (silent mismatch).

### 1.3 Coverage and gaps in the existing RFCs

| RFC                                                                                                             | Already covered                                                                                  | Gaps required by this design                                                                                                                                                                                                          |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdicts, certificate/kernel design, SMT outside the TCB by default, Σ, termination | The kernel is not connected to production (the prototype is in `src/middle/verification/`); obligation generation is not exhaustive (§1.2.6); there is no inter-program equivalence; the trust status of proof functions is undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier reading `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ         | There is no complete Π/Σ/inductive family/proof term; there is no numeric/path/unknown precision policy                                                                                                                               |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                             | No expression surface for nominal/unit/quotient types                                                                                                                                                                                 |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                             | No placement for the verification stage/certificate obligations/L2 specification elaboration                                                                                                                                          |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                                 | Resource logic/IO protocol/environment axioms                                                                                                                                                                                         |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                          | No adversarial test form for certificates/the kernel                                                                                                                                                                                  |

Conclusion: the existing RFCs are sufficient to carry the skeleton of a “proof pipeline,” but
insufficient to carry the complete design of “path-sensitive Hoare + program equivalence + type
precision.” The approach must be **primarily modification, with limited additions**: rewrite RFC-027
for the kernel/Γ/SMT degradation/proof-function trust; rewrite RFC-011/010/SPEC for
numeric/path/unknown precision; rewrite RFC-039 for stages/obligations; carry L2 relational
specifications in sub-RFC 027c; and carry the complete Π/Σ core in sub-RFC 011c (see §9.9).

### 1.4 Goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/dependent pairs/inductive families/proof
   terms/universes/defeq/elaboration/termination/erasure; it is the language foundation for the
   verification layer.
1. The kernel is the only exit point for `Proved`; SMT/proof search produces only candidate
   certificates or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins retain
   disjunctive information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence is
   writable and checkable.
4. Type precision is sufficient to support those specifications: numeric, nominal, path, and unknown
   information are all preserved; obligations are not skipped due to syntactic position or unknown
   values (§1.2.6); and the verification layer’s encoding agrees with language semantics (§1.2.7).
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification–implementation consistency: every spec feature of the type system has an
   implementation/acceptance plan; there are no spec-only features.

**Non-goals (this stage)**

- A complete Hoare logic for IO/concurrency/ownership (start with pure functions, sequential
  execution, and a single resource);
- Native backends/translation validation (design these separately at the system level);
- Group/quotient/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works);
- Lean’s mathematical library/tactic ecosystem/full mathlib; this is not a general theorem prover;
- Mathematical formalization not required for program verification.
- No LLM/external generator framework is introduced; LLM/tool-generated code/specifications/proofs
  are merely external inputs.

The Π/Σ core is a necessary investment, but the goal is not “to be stronger”; the goal is program
acceptance.

## 2. Core Model

### 2.0 Dependent-Type Core (Π/Σ): Language Foundation

The verification layer is not built in midair: it requires a language core capable of expressing
“value-dependent propositions/proofs.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Contents                                                                                   | Relationship to existing code                                                          |
| ---------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------- |
| Π type                 | `(x: A) -> B(x)`; dependent function; application; βη                                      | `DepFn` is a dormant seed; `Fn` does not support return-type dependence                |
| Σ type                 | `(x: A, B(x))`; dependent pair; projection; Σ record                                       | Reuses `record_model`/Σ records; extends `Struct`                                      |
| Inductive family       | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursive functions/pattern matching           | `Enum`/`Struct` are subsets of ADTs; inductive families/recursive functions are needed |
| Universe               | `Type_n` (internal levels); cumulativity; proof irrelevance                                | `UniverseLevel` is a seed; complete checking is needed                                 |
| Definitional equality  | βδι, η, recursive-function computation; normalization/convertibility                       | `defeq`/`normalize` are seeds; complete type-level support is needed                   |
| Proof term             | Proposition = type; proof = inhabitant; erasure                                            | RFC-027’s `Certificate` is transitional; the target is a proof term                    |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, errors             | Existing HM inference must be migrated or coexist                                      |
| Termination/positivity | Structural recursion/well-foundedness; positivity of inductive families; universe checking | The termination layer exists; it must be moved into the kernel                         |
| Erasure                | Proofs/compile-time items do not enter the runtime layout                                  | Σ witness erasure exists; full-kernel support is needed                                |

**Why completeness is required**:

- L2 specifications need value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which the
  restricted subset cannot express;
- Proposition = type and proof = term are required for the kernel to check proof terms rather than
  merely trusting solver steps;
- Resource/protocol/unit/group actions need dependent types to carry them (such as file-handle
  state, currency units, and vector lengths); the Π/Σ core must be able to express these, while the
  concrete domain-library rules belong to L4 and the core does not implement domain theory.
- A unified term world (RFC-027 §4) requires types/propositions/proofs/programs/resources to share
  one term language.

**Costs**:

- Replacing/extending HM inference, monomorphization, and the `MonoType` representation; activating
  `DepFn` and reusing Σ records;
- Elaboration/defeq/termination/universes/inductive families are research-grade engineering;
  performance and diagnostics will require long-term work;
- Existing corpora/tests require migration and classification; this is not “adding a feature,” but
  replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core supplies the **language/proof terms**; the verification layer supplies the **program
  logic** (State/Hoare/specifications/certificates);
- The kernel is a dependent type checker; `LogicSignature` is the axiom/library interface; SMT/proof
  search produces proof terms/lemmas;
- Path-sensitive Hoare can be encoded as a logic within dependent types (proposition = type), or as
  an independent judgment + proof term; either way, the kernel checks it.

### 2.1 Four Concepts

| Concept     | Semantics                                                             | Carrier                                                                |
| ----------- | --------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| State       | Path condition + refinements + resource assertions at a program point | `Γ`, `Ω`, `Ρ`                                                          |
| Transition  | `{P} stmt {Q}`; composition of sequencing/branching/loops/calls/IO    | Hoare rules                                                            |
| Spec        | Relation between initial/final states, or between two programs        | `pre/post`, two-sided equality, invariants (Type families/refinements) |
| Certificate | Proof term/derivation sequence (a proof term under Π/Σ)               | `Kernel::check` type checking                                          |

There are two engines: the **Producer** (symbolic execution/SMT/proof search, outside the TCB) and
the **Kernel** (the sole trusted component). The loop is: **diagnosis → repair → re-acceptance**.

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
       Compile passes Compile error Supplement evidence/repair
```

### 2.2 State: Path Condition + Refinements + Resource Assertions

The semantic definition of State is:

```
State = (Γ, Ω, Ρ)
Γ : Path condition (conjunction of Boolean propositions)
Ω : Refinement map (variables/fields/items → constraints)
Ρ : Resource assertions (ownership/handles/protocol states)
```

- `Γ` contains facts established on the current control-flow path; its sources are branch guards,
  `assert`, `match` patterns, and audited injections at evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` is the resource/IO-layer extension; it may be empty before Stage 6.
- State is a semantic object; an implementation need not materialize one object per line. The
  symbolic executor maintains `(Γ, symbolic state)`, and State is a way of reading it.

**Join**: the exit state of a branch `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = Merge by variable: retain constraints common to both branches; retain differing constraints as a disjunction
Ρ_out = Resource assertions must agree on both sides; disagreement is an error (a resource cannot “sometimes exist and sometimes not”)
```

**Path splitting**: when disjunctive expressiveness is insufficient (for example, when exact integer
intervals are required), split the state by branch/guard and prove the same goal separately. Path
splitting is a precision fallback, not the default; by default, disjunctive joins control state
size.

**Evidence barrier**: function bodies/closure bodies/`spawn` bodies are barriers; facts from outside
do not enter the body, and facts from inside die when they leave it. The current
`FlowSensitiveGamma` already has a barrier concept; this design promotes it to an explicit State
rule.

**Kill set**: when assigning to a `mut` variable, kill all Γ facts that refer to that variable; this
is conservative but sound. Path sensitivity does not mean “remember every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of every statement is a state transition:

| Statement                       | Rule (summary)                                                                                                                                                                                   |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Assignment `x = e`              | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts that depend on `x`                                                                                                                         |
| Sequencing `s1; s2`             | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                                                                                                    |
| Branching `if c {s1} else {s2}` | Prove both branches separately; use the join from §2.2 at the exit                                                                                                                               |
| Loop `while c {s}`              | Requires an invariant `I`: one obligation each for the back edge and the `break` exit, `I ∧ c ⇒ wp(path to that exit, I)`, plus `I ∧ ¬c ⇒ Q`; termination is proved separately (variant/measure) |
| Call `f(a)`                     | Use `f`’s `pre/post` contract; arguments satisfy `pre`, and the return value satisfies `post`                                                                                                    |
| IO `read(f)`                    | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (Stage 6)                                                                                                            |
| `unsafe`/FFI                    | Boundary contract + runtime checking; validation code must not silently cross it (Stage 6)                                                                                                       |

**Forward vs. backward**: by default, use **strongest postconditions (SP)** for path-sensitive
inference because they directly produce State; when the target specification is a postcondition, use
**weakest preconditions (WP)** to generate obligations. The two are equivalent, and the choice
depends on which side is easier to automate; there is no second semantics.

**Obligation generation**: every transition point generates a verification condition (VC); a VC is a
proposition handed to a producer to search for a certificate; if the producer cannot produce one,
the result is `Unproven`, and it must not be silently accepted. Loop invariants/call
contracts/resource protocols are VC inputs; when they are missing, a person/tool must supply
them—the compiler does not guess.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimum specification surface (current RFC-027 syntax: propositions are types, proofs are
functions; pre/postconditions use refinement types) is:

```
# Proposition/proof (RFC-027 §4.3)
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# Precondition: argument refinement (RFC-027 §10)
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# Postcondition: return-value-dependent refinement (RFC-027 §10)
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

The proposition body of `CheckoutOptEquiv` contains business-function calls and therefore belongs to
a 027c relational proposition; current RFC-027 covers only data refinements such as
`Positive`/`Sorted`. The decision has been made **not to add new keywords**: specifications use
`Type` families/refinements/proof functions; under Π/Σ, propositions are types and proofs are terms.

**Scopes**:

| Form                    | Meaning                                                                                          | Automation                                                                      |
| ----------------------- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------- |
| Universal               | Prove `impl ≡ ref` for all inputs                                                                | Requires induction/invariants; hardest                                          |
| Bounded/business domain | Validate within a domain (for example, a cart with at most N items), with a coverage certificate | Symbolic execution/enumeration is usable; often sufficient in business practice |
| Property                | Prove only an invariant (inventory is nonnegative, total equals the sum of line items)           | Cheapest; possible at L1                                                        |

**Equivalence kinds**:

- **Observational equivalence**: identical inputs produce identical outputs (pure functions);
- **Trace equivalence**: identical sequences of external interactions (IO/protocols);
- **Refinement**: the set of behaviors allowed by the implementation is a subset of the set allowed
  by the specification;
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: the compiler can accept correctness only “relative to a specification,” not
whether that specification matches the intended meaning. A person confirms specifications; external
parties may draft them, but cannot replace confirmation. This step cannot be eliminated.

### 2.5 Certificate: Proof Term/Derivation, Γ

A certificate is the compile-time representation of a “proof term”: a set of derivation steps
arranged according to signature rules, meaningful only relative to a `LogicSignature`. See §4.2 and
§4.3 for its structure and the kernel’s checking rules; only one boundary is defined here.

**Γ as an input is mandatory**: the input to `Kernel::check` is
`(Γ, proof, proposition, signature)`, and every `Assumption` step must match an entry in the
incoming Γ. Certificates do not carry assumptions (RFC-027 §4; revision-list items R-01 and R-02).
When the producer is outside the TCB, a certificate capable of carrying its own assumptions could
carry `[P]` and then prove `P` in a single `Assumption` step.

Under Π/Σ, the structure above is replaced by proof terms; the step form is retained for external
lemma/axiom libraries (§4.9).

**Certificate lifecycle**: in Stage 1, it is discarded after kernel checking (the checking itself is
the purpose); in Stage 4, cross-module caching/incremental reuse is added (invalidated by
`signature_hash`). Do not create a dead “certificate store” field in Stage 1.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, and proof search; produces candidate
  certificates/hints/counterexamples; **outside the TCB (by default)**: its conclusions require
  certificate/model verification; this does not imply poor implementation quality.
- **Kernel**: deterministic replay; does not search, guess, or fill in certificates; the sole exit
  point for `Proved`.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs must likewise be accepted or
  rejected by the kernel; diagnostics must guide repair.

### 2.7 An Example That Spans the Design

Business function: shopping-cart total, including discounts. Types/functions use the current syntax
from RFC-011, RFC-010, and RFC-027:

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # Reference implementation: sum items - discount
total_opt: (cart: Cart) -> Money = { ... }   # Optimized implementation: formula/cache

# RFC-027 §4.3: propositions are types, proofs are functions
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> Note: the proposition body of `TotalOptEquiv` contains business-function calls and therefore
> belongs to a 027c relational proposition; the current RFC-027 predicate pipeline covers only data
> refinements such as `Positive`/`Sorted`, not arbitrary function calls. The decision has been made
> **not to add new keywords**: when a named specification is needed, use a `Type` family + proof
> function, and do not introduce `theorem`/`≡`.

Acceptance path:

1. Type/unit checks for `total_ref`/`total_opt`: `Money` uses the same currency; `+` does not mix
   widths;
2. Path-sensitive obligations: `cart` is nonempty/the discount is in range/the amount is
   nonnegative;
3. Equivalence proof: structural induction over `Cart` (or bounded validation over the business
   domain); the State at each branch is merged with a join;
4. The proof term/certificate is checked by the kernel; SMT provides only hints;
5. Repair: if a branch’s total differs, diagnostics provide a counterexample/obligation, and the
   code or specification is corrected externally.

This example covers four aspects at once: type precision, path sensitivity, equivalence, and the
acceptance loop; it is a candidate for the Stage 4 vertical slice.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current syntax of RFC-011/010/027 (records, type families,
refinements, proof functions). Propositions involving business-function calls/cross-function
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

# Reference: analytical/small-step; numerical: semi-implicit Euler (only the interface is shown here)
step_ref: (s: Oscillator, dt: Float) -> Oscillator = { ... }
step_num: (s: Oscillator, dt: Float) -> Oscillator = { ... }

# Single-step energy-error bound (027c relational proposition)
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

Acceptance points: single-step error bound; extend to a drift bound over N steps with
induction/invariants; SMT/interval arithmetic provides only hints, while the certificate is checked
by the kernel.

#### 2.8.2 Physics: Projectile Motion and Conservation of Horizontal Momentum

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

Acceptance points: with no horizontal external force, `vel.x` is exactly invariant; the vertical `g`
affects only `vel.y`; unit conversion is handled by the P7 domain library; cross-function equations
belong to 027c.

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
implementation; Kahan’s bound depends on input conditions (the example shows only the form).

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
`dt > 0` is guaranteed by refinement; the proportional/derivative terms do not alter the integral
bound; timing jitter/overflow requires a separate resource/numeric contract.

| Domain                  | Type/function | Proposition                         | Automation                                   |
| ----------------------- | ------------- | ----------------------------------- | -------------------------------------------- |
| Numerical simulation    | Oscillator    | Single-step energy-error bound      | Interval/error analysis; inductive extension |
| Physics                 | Projectile    | Conservation of horizontal momentum | Symbolic simplification; exact equation      |
| High-precision numerics | Kahan         | Relative error bound                | Error analysis; reference implementation     |
| High-precision control  | PID           | Integral bound                      | Interval/linear arithmetic                   |

## 3. Changes to the Type System

### 3.1 Integration of Path-Sensitive State

Existing foundations:

- `MonoType::Refined { base, constraint }` expresses refinements;
- `FlowSensitiveGamma` expresses path conditions;
- `record_model` / Σ expresses record-field dependencies;
- `layers/ownership` expresses Move/Dup/borrowing.

Required integration:

1. **A unified reading of State**: elevate the four levels of `check_predicate` (direct eval / Γ /
   SMT / proof function) into “deciding a proposition over State”; `Γ`, `Ω`, and `Ρ` are three
   projections of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; preserve disjunctions at branch exits; when merging
   `Ω`, retain common constraints and store differing constraints as a disjunction.
3. **Loop invariants**: the loop’s `I` is provided by a person/tool (a small number, not one per
   line), or inferred from templates; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` enter State transitions; call sites do not repeatedly inline the
   callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction sites/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending decision)**:

| Option                      | Rules                                                                                                 | Advantages                                                       | Costs                                                      |
| --------------------------- | ----------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------- |
| A Strict nominal types      | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` is required                            | Consistent with “two kinds of int are not one kind”; easy proofs | Existing mixed-width code becomes erroneous (Class D)      |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type and carries an overflow contract | Less disruption; still provable                                  | Requires a lattice/axioms; result-type rules must be fixed |
| C Maintain the status quo   | Left-operand typing + width insensitivity                                                             | No changes                                                       | Exactly the bug in §1.2.1                                  |

**Recommendation**: use A in verification code; use B as an explicit `widen` library. The reason is
not “the size of the change,” but correctness: the type of `a + b` cannot depend on operand order;
losing width produces silently incorrect types.

**Operator types**: each operator’s domain/codomain/overflow/failure behavior is written into axioms
rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: implemented as L4 domain libraries, not in the kernel; the type layer supplies
tags/dimension parameters, and the axiom layer supplies group/monoid laws. Two currencies/two units
are not one.

### 3.3 Isolation of unknown / any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole. When
  verification code encounters an unknown type, it must report `Unproven`/an error and must not
  silently continue.
- FFI’s `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  modes; runtime validation occurs at the boundary.
- If the reflection draft (RFC-033) is adopted, it must define a separate dynamic boundary;
  verification code is disabled there by default.
- Principle: **unknown values may occur only at boundaries and may not cross verification code**.

### 3.4 Resource/IO Types (Stage 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprints.
- Linear/affine: a resource with `q=1` cannot be copied; `ref` is a shared resource; `q=0` is erased
  at compile time.
- Protocols: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  use-after-close is a type error.
- Hoare extension: frame rules for resource assertions; disjoint resources may be composed in
  parallel.
- Environment axioms: filesystem/network/DB semantics are an explicit axiom library; proofs are
  relative to those axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Stage 4)

- New semantic surface: two-sided relations/proof obligations; the surface uses existing `Type`
  families/refinements/proof functions and adds no keywords.
- Reference implementation: `ref` is an executable function; a theorem asserts `impl ≡ ref`.
- Scope: universal/bounded/property; bounded validation includes a coverage certificate.
- Semantics: relational Hoare/trace equivalence based on State; observational equivalence for pure
  functions and trace equivalence for IO.
- Under the Π/Σ core, proposition = type and proof = term; two-sided equations can be identity
  types/inductive families; the return type of a proof function is the proposition.
- This is a new language surface and has been assigned to sub-RFC-027c (see §9.7).

### 3.6 Boundary Between the Type System and Proof System

- `defeq`/`normalize` are **trusted direct-decision rules** (a trusted normalizer), not producers;
- SMT is a **producer outside the TCB** (not trusted by default; it may be promoted after
  validation); `unsat` is only a hint;
- `Bool` proof functions are migration-time compatibility only (interpreter execution is a known
  trust assumption); under Π/Σ, one should write a proof term returning a proposition and have the
  kernel check it;
- Axiom libraries are a **trust surface**: registered, hashed, and auditable; the more axioms there
  are, the smaller the kernel must remain;
- Environment axioms are not hidden in the compiler; “the compiler thinks it is correct” is not
  written into the rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as one valid derivation step.” Fields are pruned according to
“implement only what has a consumer”; no empty shells are created.

| Field     | Purpose                                             | Stage 1                                   | Later                               |
| --------- | --------------------------------------------------- | ----------------------------------------- | ----------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Built-in Bool/Int/Type                    | Resource/unit/quotient extensions   |
| rules     | Rules the kernel can replay                         | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules  |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom library/environment contracts |
| libraries | Axiom/proof library manifests + hashes              | Empty                                     | User/project libraries              |
| hash      | Covers sorts/rules/axioms/libraries                 | Required                                  | Cross-module/cache key              |

**Boundary of sorts**: `Bool`/`Int` provide only the categories of terms/propositions; arithmetic
theories and widening rules belong in `libraries`/`axioms`, not in the core.

**Not done**: Stage 1 does not implement a complete manifest for `LibraryRef` or consume the `space`
classification of `sorts`. Fields without consumers are not implemented and are registered for later
stages; this is more honest than creating an empty shell and forgetting it later.

**Signatures are replaceable**: the same kernel replays under arithmetic/resource/constructivist
signatures; certificates carry a `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translated terms/bridge axioms/reproofing); no implicit transfer is
performed.

### 4.2 Certificate and ProofStep

The minimum certificate is:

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
  conclusion: Proposition,
  subst: Substitution,
}
```

Stage 1 rules:

| Rule       | Meaning                                          | Kernel check                                                                       |
| ---------- | ------------------------------------------------ | ---------------------------------------------------------------------------------- |
| Eval       | The proposition normalizes to true under Γ       | Rerun normalization; do not use the producer’s Boolean value                       |
| Assumption | The proposition is a member of the incoming Γ    | Reconcile each entry with the incoming Γ; certificates carry no assumptions (R-02) |
| ModelCheck | A counterexample model falsifies the proposition | Substitute the model and evaluate; only a false evaluation counts as Disproved     |
| DefEq      | Type equality A ≡ B                              | Invoke the trusted normalizer; failure yields Unproven                             |
| AndIntro   | Derive P ∧ Q from P and Q                        | Validate the structure of the premises and conclusion                              |

`EvidenceRef` is not implemented in Stage 1 (evidence = proof functions/axiom libraries/library
proofs). Proof functions follow an independent path in Stage 1 (§4.6) and do not masquerade as
kernel evidence.

### 4.3 Kernel::check

Inputs:

```
check(Γ, proof, proposition, signature) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `proof` is a proof term; the `ProofStep` form is retained for external
lemma/axiom libraries (§4.9). The prototype entry point in `src/middle/verification/kernel.rs` is
`check(&Obligation, &Certificate)`: Γ is passed with the `Obligation`, and the certificate does not
carry Γ.

Checking order (every failed step returns `Unproven`; there must be no panic or ICE):

1. The certificate’s `signature_hash == signature.hash`; reject immediately if they differ.
2. The certificate’s conclusion `== proposition`; reject if they differ.
3. `steps.len()` does not exceed the hard replay-step limit; otherwise return
   `Unproven{BudgetExceeded}`.
4. Replay each step:
   - `rule` is present in `signature.rules`;
   - `premises` point to earlier steps/axioms/the actual Γ/evidence;
   - the result after applying `subst` is identical to `conclusion`;
   - the proposition of an `Assumption` step is present in the actual Γ;
   - `Eval`/`DefEq` rerun normalization in the kernel and do not read the producer’s conclusion;
   - `ModelCheck` evaluates the substituted model in the kernel and does not read the producer’s
     “sat”;
5. The final `conclusion == proposition`.
6. Return `Proved(checked)`; in Stage 1, `checked` may be discarded, and Stage 4 caches it.

`check` is a pure function: the same signature, certificate, proposition, and Γ return the same
result; it does not read the clock or files and does not call solvers. Budgets constrain only
producer search; kernel replay has an independent step limit.

### 4.4 Counterexample Verification

`SMTResult::Sat { model }` is not sufficient to establish `Disproved`. The process is:

1. The producer provides `sat + model`;
2. The kernel substitutes the model’s assignments into the proposition;
3. Normalizing evaluation proceeds:
   - `false` ⇒ generate `Disproved(model)` (and optionally attach the counterexample);
   - `true`/evaluation failure/unbound symbol ⇒ `Unproven` (do not fabricate a counterexample).

This eliminates the category of “false rejection of valid programs due to translation distortion”
(the lesson of historical issue 561). Counterexample verification is a kernel direct-decision rule
and does not depend on the producer’s model explanation.

### 4.5 SMT Degradation

- `unsat` is only a `ProducerHint` (for example, an SMT-LIB script or unsat core), not `Proved`.
- Before a proof-producing adapter is available, arithmetic fragments use the kernel’s
  direct-decision rules (structural equivalence, constant folding, βδι reduction) and registered
  proof-library entries; SMT `unsat` must not independently trigger `Proved`.
- `sat` is verified under §4.4; verification failure yields `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; it must not be downgraded to an internal error.

**Behavior change**: programs that currently pass by relying on bare `unsat` will become `Unproven`
(E4023). This is a Class D behavior change requiring a user decision, baseline regeneration in the
same commit, and item-by-item corpus classification. This is the cost of trustworthiness, not a
defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted and return `Bool`; they are not
proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is retained only as
**migration-time compatibility**:

- Legacy code/migration: `Bool` proof functions are registered as known trust assumptions (the
  interpreter/IR/code generator is in the trust surface), and this is stated explicitly in the
  RFC/documentation;
- New code: proof functions return propositions rather than `Bool`, and the kernel checks the proof
  term; the interpreter is not in the trust base;
- Migration interface: `Bool` functions can be bridged at the boundary into proof terms using
  `decide`/reflection, but the bridge itself must be audited;
- There is no silent path where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in a library `manifest` with a content hash; certificates reference
  `(LibraryId, AxiomId)`;
- Built-in libraries (integer linear arithmetic, units, protocols) are ordinary `LibraryRef`s and do
  not hardcode trust roots;
- Environment axioms (filesystem/network/DB) are explicit “contracts with the world”; proofs are
  relative to those contracts; runtime monitoring/contract tests provide a fallback;
- More axioms mean a larger trust surface; keep the kernel small and split, audit, and replace axiom
  libraries by domain.

### 4.8 Trust-Base Inventory

The Stage 1 trust base:

| Item                              | Trust status                     | Explanation                                                                                                                     |
| --------------------------------- | -------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Kernel `check`                    | Trusted                          | Must be small, pure, and auditable                                                                                              |
| Normalizer/evaluator (defeq/eval) | Trusted                          | Part of the kernel’s direct-decision rules                                                                                      |
| Construction of Γ/State           | Trusted                          | Comes from type checking; boundary injections require auditing                                                                  |
| Proof-function interpreter        | **Known trust assumption**       | Removed in Stage 2                                                                                                              |
| SMT solver                        | **Outside the TCB (by default)** | Produces only hints/candidates; it may be promoted after its implementation, translation, and assumptions are validated/audited |
| Backend/runtime                   | Outside the proof scope          | Requires translation validation at the system level (another design)                                                            |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass of the form
`SMTResult::Unsat => Ok(())` by grep fails the audit; trust assumptions for proof functions must be
explicitly recorded in documentation/code comments.

**Trust is relative**: being outside the TCB does not mean “unreliable.” A producer can be promoted
to trusted if its implementation, the translation from program obligations to its logic, and the
assumptions it relies upon are all validated/audited and incorporated into the TCB. The default is
not to promote it because the cost of validating Z3 + translation +
quantifiers/floats/arrays/nonlinear assumptions is far greater than checking certificates; this is a
trade-off in TCB size, not a denial of SMT’s strength. Code authors/generators, specification
authors, and producers represent three different claims: code vs. specification, specification vs.
intent, and producer vs. certificate; the kernel is responsible only for the last category. Code
authors/generators are the primary source of bugs, specification authors are the source of intent
deviations, and producers are the source of automation errors; these are blocked respectively by
verification, human confirmation, and kernel-checked certificates. Saying that a producer is outside
the TCB does not mean that symbolic reasoning itself is untrustworthy—if its implementation,
translation, and assumptions are validated, it can enter the TCB; the default is a cost trade-off.

### 4.9 Kernel Form Under Π/Σ

Complete Π/Σ changes the form of the kernel: it is no longer merely a “step replayer,” but a
**dependent type checker**.

- Proposition = type; proof = term; `Kernel::check(Γ, term, type, signature)` performs type checking
  (parameter order follows RFC-011c §5.8).
- `LogicSignature` remains the **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, environment contracts; not the entire type theory.
- `Certificate`/`ProofStep` are **transitional forms**: used to replay steps for external
  lemma/axiom libraries; proofs internal to Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic: encode propositions and proofs with dependent types, or use an
  independent judgment + proof term; both are checked by the kernel.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; make `Refined` the predicate/refinement layer;
  reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

The decision has been made: **no new keywords**. Specifications use only existing constructs; see
§5.1a for the three rules, two general conventions, and review gate.

### 5.1a Intuition and Rule Budget

**Intuition = rule compression + predictable composition + explainable errors.** This means learning
a small number of rules and then predicting previously unseen combinations, not “sounding like
natural language” or “writing less.”

The basic specification surface has only three rules and two general conventions:

| Category     | Contents                                                                                                                                                                                                | Form                                                                                                 |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family whose body is a type expression; records and propositions are both type expressions, unified by `Type`            | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function whose return type is a proposition                                                                                                                                                | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = parameter type; postcondition = return type                                                                                                                                              | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Uppercase types, lowercase functions (the mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                                  | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept, one form; retain only the canonical form. Synonyms/aliases are marked `legacy`; unnecessary ones are removed directly in the implementation and compatibility is not retained indefinitely | The concrete list is defined by the P0.7 matrix in §10.2c                                            |

“Necessary” includes only published contracts/ABIs, existing-corpus migration, and external
toolchains; everything else is removed directly. Removal is registered as a Class D/breaking change,
and baselines are regenerated in the same commit.

There is no specification-specific syntax: no `theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by`
keywords (see §9.8 D12); loop invariants use refined variables; proofs are functions, not a separate
proof language.

**Advanced rules are isolated** (business-specification authors do not need to remember them):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general-purpose runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading inferred by the compiler; the basic specification does not
  require it to be written manually.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule was added? Which old rule was removed? Adding without removing is rejected.
2. Is it merely a local desugaring of an existing rule? Introducing new semantics is not a syntax
   optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After a new user learns one page of rules + three examples, can they write a fourth domain? What
   is the syntax/semantics pass rate after giving an AI three to five in-context examples?
5. Can an error message state the violated general rule + minimal counterexample + fix in one
   sentence?

**Known costs**:

- Every named specification takes two lines: proposition type + proof function; tooling
  (snippets/formatters) may hide the boilerplate, but does not change the syntax.
- The body of `Type = { ... }` is a record or proposition depending on its contents
  (fields/expressions); these are two forms of a type expression, not two rules; canonical
  formatting aids readability.
- Refined parameters repeat value names (`PositiveFloat(dt)`); this is the general rule “refinement
  = applying a type family to a value,” not a special case; library aliases/diagnostics can reduce
  the burden.

**Metrics**: time to write a specification for the first time, accuracy in predicting a fourth
domain, number of help queries, error rate; AI syntax/semantics pass rate, tokens, and repair
rounds. “Good-looking” is not an acceptance criterion.

### 5.2 Equivalence Kinds and Scopes

| Kind                      | Specification                                             | Automation                         |
| ------------------------- | --------------------------------------------------------- | ---------------------------------- |
| Observational equivalence | Pure functions produce the same output for the same input | Symbolic execution/SMT/induction   |
| Trace equivalence         | Same/refined IO interaction sequences                     | Session logic/coinduction; Stage 6 |
| Refinement                | impl behavior ⊆ spec behavior                             | Relational Hoare; Stage 4          |
| Translation validation    | source ≡ IR ≡ machine                                     | Compiler backend; system level     |

Choose one of three scopes: universal / bounded (business domain) / property. Stage 4 begins with
**pure functions + bounded/structural induction**; universal equivalence is added after induction
templates mature.

### 5.3 Business Templates

| Business              | Specification                                                   | Type-level leverage                                  |
| --------------------- | --------------------------------------------------------------- | ---------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`         | Permutation-group action/quotient types; Money units |
| Discount/pricing      | `discount` is monotone and nonnegative; total remains unchanged | Refinements/intervals; units                         |
| Inventory             | Inventory ≥ 0; deductions do not exceed the quantity            | Refinements/boundaries; DB transaction protocols     |
| Reconciliation        | Sum of details = summary; order-independent                     | Permutation invariants; Σ records                    |
| Permissions/protocols | Operation sequences conform to protocols                        | Resource/protocol types (Stage 6)                    |

### 5.4 Specification Cost

- Top-level specifications cannot be omitted: a reference implementation, pre/postconditions, or
  properties; external parties may draft them, but a person confirms them;
- Do not annotate every line of code; add only a small number of **loop invariants/call
  contracts/resource protocols**;
- Specification line count, automatic-proof ratio, and verification time are product metrics;
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logical formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specification can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement makes the backend trusted; translation validation moves the
backend out of the trust base (by validating compilation incrementally rather than proving all of
LLVM). This is the second use of L2 and a prerequisite for the system-level design.

## 6. IO and Resources (Stage 6)

### 6.1 Resource Types

IO is not “flattening interactions into values.” Types carry state/protocols/footprints:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` is not merely “returns a String”; it declares resource state, the next protocol
step, and the payload’s domain. A value is only a projection of one protocol step.

### 6.2 Resource Hoare

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources can be composed
```

- Linear/affine: `File` is `q=1`; it cannot be copied; `ref` is a shared resource;
- Protocols: use-after-close, double-close, and read-after-close are type errors;
- Σ/records: dependencies/witness erasure for resource fields follow RFC-027 §14.

### 6.3 Environment Axioms and Monitoring

- Filesystem/network/DB semantics do not reside in the kernel; they are registered as axioms in
  `libraries`;
- A proof concludes: “if the environment obeys the contract, the program trace satisfies the
  specification”;
- Unprovable environmental assumptions are covered by runtime monitoring/contract tests; proof and
  monitoring complement each other;
- Axioms are not hidden in the compiler; every environment contract has a hash, is replaceable, and
  is auditable.

### 6.4 Concurrency

- `spawn`/`ref` require session types/dependent guarantees (rely-guarantee)/separation-logic
  extensions;
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; they come
  last in Stage 6;
- Start with sequential execution, a single resource, and finite state; then add multi-resource
  frame rules; finally add concurrency.

§7 has been removed (no LLM/external generator framework is introduced); its number is retained to
avoid cross-document reference drift.

## 8. Compiler Architecture and Stages

### 8.1 New Stages

The stage table in RFC-039 is exhaustively enumerable. This design requires:

| Stage                   | Purpose                                                                         | Ownership           |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates in the kernel; produce Proved/Disproved/Unproven            | L2 semantics        |
| ProofExecution          | Execute proof functions (Stage 1); merge into the kernel in Stage 2             | L1/L2 orchestration |

Whether to add `Stage` variants depends on the topology of `Stage::ALL`/`ProgramKind::stages()` and
the obligation ledger; manual wiring is forbidden (RFC-039, stage contracts). Stage 1 may place
certificate checking after TypeCheck and before ProofExecution; Stage 2 enumerates it.

### 8.2 Obligation Ledger

- Determine by inventorying `TypeCheckResult` fields whether certificates/obligations are
  cross-stage products or in-tree facts;
- New fields must be synchronized with `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table, or `check-obligations.py` will fail;
- Stage 1 does not put certificates in `TypeCheckResult` (there are no cross-stage consumers);
  certificate checking is performed within the sema tree to avoid ledger growth;
- Register Stage 4 caching/cross-module exports as obligations.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps;
- Support navigation for “why does this branch not pass?”;
- Do not display tactic state;
- Diagnostics use the same source as E4018/E4023 rather than creating a separate system;
  diagnostics/obligations/proof state are compiler UX, not an LLM/external generator framework. CI
  accepts them by sha; failures cannot be merged.

### 8.4 Caching and Incremental Processing

- Cache certificates by `signature_hash` + proposition + Γ hash;
- Add this in Stage 4; Stage 1 only guarantees kernel checking and does not cache;
- Cache invalidation must be conspicuous; “roughly compatible” is not acceptable.

## 9. RFC Revision Package

### 9.1 Principles: Primarily Modification, with Limited Additions

- If something can be corrected in place in an existing RFC, amend that RFC;
- Add an RFC only for a “new language surface/new semantic object”;
- Prefer a **sub-RFC** (027c/011c) for additions rather than opening another top-level RFC;
- RFC revisions must provide a rationale, counterexamples, and status; the SPEC is not the basis
  (RFCs are upstream of the SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Degradation, Proof Functions

| Clause                               | Current state                                                    | Revision                                                                                                                                                   |
| ------------------------------------ | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check` input             | Three parameters (signature, certificate, proposition)           | Four parameters `check(Γ, proof, proposition, signature)`; `Assumption` may reference only variables in Γ                                                  |
| §4.2 `ProofStep.context`             | Certificate carries Γ, which is not reconciled with the actual Γ | Remove the field; `GammaVar` must match the incoming Γ; certificates provide no assumptions                                                                |
| §4.1 `CheckVerdict`                  | Risk of coexistence with the current `ProofResult`               | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; one failure-side algebra                                                    |
| §8.1 Prohibition of `Unsat ⇒ Proved` | Already specified                                                | Retain; acceptance is covered in §8.7                                                                                                                      |
| §8.3 Proof-producing adapter         | Design                                                           | Implement in Stage 2; in Stage 1, `unsat` is only a `ProducerHint`, and a missing certificate yields Unproven (B approved)                                 |
| §4.3 Proof functions                 | One kind of proof item                                           | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is migration-time compatibility, with the trust assumption explicitly registered |
| §8.4 Budget/replay                   | Design                                                           | The kernel replay-step hard limit is independent of the producer budget; exceeding it yields Unproven                                                      |
| §4.1 `SortSpace`                     | Binary Proof/Data                                                | Three-valued Data/Proof/TypeLevel + space templates; unresolved cases produce an error                                                                     |
| §13/§14 Erasure/Σ                    | Certificate/q=0/witness; per-family space                        | Proof-term/TypeLevel erasure; space templates + TypeLevel fields                                                                                           |

**Itemized list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved B; the body of RFC-027 has been updated according to the list; code
fixes belong to P2 (P2-05) and the parallel Track D.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Clause                 | Current state                                                               | Revision                                                                                                                                                                                          |
| ---------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numeric width          | `Int(w)` exists, but arithmetic/dispatch is width-insensitive               | The core recognizes only `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules come from the numeric-library signature/axioms; verification code uses explicit widening by default |
| Implicit conversion    | Assignment sites allow Int→Float; mixed arithmetic widens to Float(64)      | Verification code forbids implicit conversion; use explicit `widen`/`to_float`; narrowing must be checked                                                                                         |
| Operator types         | Whitelisted fast path + interface table                                     | Write each operator’s domain/codomain/overflow into axioms; the type checker uses axioms rather than a hardcoded widening table                                                                   |
| Path join              | `FlowSensitiveGamma` has no join                                            | Add join/disjunctive refinement to RFC-027 §12; or define the path-splitting criterion                                                                                                            |
| Unknown types          | `TypeRef("?")` fallback                                                     | Unknown types in verification code produce an error/Unproven; define contracts at boundaries (FFI/reflection)                                                                                     |
| Exhaustive obligations | Obligations are selectively generated by syntactic position and known value | RFC-027 §3.4: shapes that cannot be handled yield `Unproven`; they must not be skipped                                                                                                            |
| SMT translation        | `/` and `%` are translated to SMT-LIB `div` and `mod`                       | RFC-027 §8.3: preserve each operator faithfully; do not translate inconsistent operators                                                                                                          |
| Units/quotient types   | None                                                                        | Implement as L4 domain libraries, outside the RFC-011 core; the type layer supplies tags/dimension parameters                                                                                     |

**Note**: the A/B choice for numeric policy (strict nominal types vs. an explicit widening lattice)
is a Class D decision requiring user adjudication; first run a type-leak audit to obtain red-state
data.

The coordinated design of the width lattice and conversions is in the
[B1 design draft](./numeric-widths.md); pending decisions are concentrated in its §16.

### 9.4 RFC-039: Stages, Obligations, Architecture

| Clause                 | Current state                         | Revision                                                                                                                                            |
| ---------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage table            | 12 stages; no certificate checking    | Add candidate `VerificationElaboration`/`CertificateCheck` stages; or explicitly place certificate checking within TypeCheck                        |
| Obligation ledger      | Inventory of `TypeCheckResult` fields | If certificates/obligations cross stages, register `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep them in-tree in Stage 1 where possible |
| LSP capability routing | Existing semantic index               | Add surfaces for reading obligations/counterexamples/failed certificate steps; test registration-to-consumption                                     |
| ProgramKind/Stage::ALL | Exhaustive enumeration                | New stages must add variants and update topology/skip reasons; manual wiring is forbidden                                                           |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Clause          | Current state                          | Revision                                                                             |
| --------------- | -------------------------------------- | ------------------------------------------------------------------------------------ |
| Ownership model | Move/Dup/borrow tokens, SMT back edges | Add resource logic/protocol types (Stage 6); treat ownership as a resource predicate |
| IO/FFI          | No resource protocols                  | Handles/protocols/environment axioms; `unsafe` boundary contracts                    |
| Concurrency     | High-level spawn/ref semantics         | Session types/dependent guarantees; handled last in Stage 6                          |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add forms for adversarial certificate/kernel tests, mutation testing, and coverage
  certificates to the test specification;
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses the `UnprovenReason::BeyondKernel` message and does not add a
  code-table entry;
- If a code is added, `locales/zh.json`/`locales/en.json` and the generator must be updated
  synchronously; this is not done in this design stage.

### 9.7 Sub-RFC-027c: L2 Relational Specifications

**Why it is needed**: L2 needs a new **semantic object** (inter-program relations/proof
obligations), but **no new keywords**; the surface uses existing `Type` families/refinements/proof
functions and is not inserted into the body of RFC-027’s “compile-time predicates.” The sub-RFC
keeps RFC-027’s contract stable.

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

| #   | Decision                                               | Options                                                                             | Recommendation                                                                                                                        | User adjudication required                |
| --- | ------------------------------------------------------ | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| D1  | Whether `Kernel::check` accepts Γ                      | Accept/reject                                                                       | Accept                                                                                                                                | Yes (RFC semantic revision)               |
| D2  | Numeric-width policy (P1/numeric library)              | A strict nominal/B explicit lattice/C status quo                                    | A (verification code) + B library; the core provides only type constructors; see the [B1 design draft](./numeric-widths.md)           | Yes (B1 §16 pending; does not block A-01) |
| D3  | Path join                                              | Disjunctive join/path split                                                         | Disjunctive join by default, path split as fallback                                                                                   | Yes (design choice)                       |
| D4  | Stage 1 trust of proof functions                       | `Bool` execution/mandatory proof term                                               | Migration-time `Bool` compatibility + explicit registration; new code uses proof terms                                                | Yes (trust assumption)                    |
| D5  | L2 carrier                                             | 027c/merge into 027                                                                 | **Decided: B (027c)**                                                                                                                 | Decided                                   |
| D6  | Top-level specification form                           | Two-sided equation/parameter + return refinement/both                               | Two-sided equation + postcondition refinement                                                                                         | Yes (semantic choice)                     |
| D7  | SMT degradation                                        | Degrade immediately/wait for adapter                                                | Measure first (P2-09), then degrade                                                                                                   | Yes (Class D)                             |
| D8  | Whether certificates cross stages/are cached           | In-tree in Stage 1/direct cross-stage                                               | In-tree in Stage 1, cached in Stage 4                                                                                                 | No (engineering)                          |
| D9  | Π/Σ core carrier                                       | 011c/040/merge into 011                                                             | **Decided: A (011c)**                                                                                                                 | Decided                                   |
| D10 | Order of Π/Σ and verification layer                    | Core first/parallel prototype/migrate later                                         | **Decided: parallel (A/B/C)**                                                                                                         | Decided                                   |
| D11 | SMT trust strategy                                     | Small kernel + certificates/validated solver + translation/hybrid                   | A small kernel + certificates (default); B/C later                                                                                    | Yes (TCB trade-off)                       |
| D12 | Whether the specification surface adds keywords        | Add theorem/requires/ensures/Prop/by / use only existing constructs                 | **Decided: no new keywords** (Type families/refinements/proof functions)                                                              | Decided                                   |
| D13 | Semantics of integer `/` and `%` for negative operands | Both truncate toward zero/both floor/preserve status quo and specify it in the SPEC | Preserve status quo and specify it in the SPEC; the verification layer explicitly rewrites and translates according to each semantics | Yes (SPEC unspecified)                    |
| D14 | Diagnostic code for termination well-foundedness       | Reuse E4021/generic `Unproven` code/new code                                        | Reuse E4021                                                                                                                           | Yes (implementation round)                |
| D15 | Whether to retain RFC-027 §11 automatic dispatch       | Retain as a design goal/delete and unify under §3.4                                 | Delete automatic dispatch; runtime checks are carried by explicit constructs                                                          | Yes (Class F)                             |

**Boundary of D2**: the Π/Σ core treats `Int(w)`/`Float(w)` only as distinct type constructors and
provides reducible `Nat`/`Int` and `add`/`mul` terms to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules come from the numeric library’s `LibraryRef`/axioms;
the core does not implement an arithmetic decision procedure. D2 belongs to P1 type precision and
does not block A-01.

### 9.9 Sub-RFC-011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011’s existing “generics/value
dependence” body; merging it would make 011 harder to read and review.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activate `DepFn`; reuse Σ records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                         | Evaluation                                                                                                                 |
| ------ | -------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| A      | Amend RFC-011 + add sub-RFC-011c | Recommended; follows the same logic as 027c; 011 retains the generics/value-dependence body, and 011c carries the Π/Σ core |
| B      | Add top-level RFC-040            | Cleaner, but another top-level RFC; overlaps with the authority of 011                                                     |
| C      | Merge everything into RFC-011    | Overloads 011; difficult to review                                                                                         |

**Decision**: A (011c). This follows the same logic as 027c: 011 retains the
generics/value-dependence body, and 011c carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution List)

Usage: one declarative sentence per item; check off when complete; numbers are used for
commits/issues; design rationale is in §1–§9 and stage details in §10.1–§10.10. Completion =
deliverable + corresponding tests/documentation + passing gates; acceptance details are not repeated
here. Progress: 29/76 (P0-00 through P0-03, A-01 through A-10, B-01 through B-05, C-01 through C-04,
D-01, D-02, D-03, M1, M2, and M3 are complete).

#### P0 Contracts and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The decision boundaries for D1–D12 are in §9.8.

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
- [ ] A-11 Connect the core to production: route a source-level subset through elaboration into the
      core and back into the IR; define the production positions of the three prototype modules
      `src/middle/dep_core`, `dep_bridge`, and `verification` according to the 01-architecture
      responsibility table.
- [ ] A-12 Decide on and implement the core integer representation (RFC-011c Q13).
- [ ] A-13 Migrate and remove legacy paths (RFC-011c §5.10).

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [x] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [x] B-02 Implement record patterns and exhaustiveness.
- [x] B-03 Bring GATs/conditional types/type families/Σ under 011c.
- [x] B-04 Remove unnecessary legacy aliases.
  - The remaining C5/C7/C8/C11 are semantic migrations rather than aliases and are tracked in #632;
    functionality takes priority and migration proceeds by stage.
- [x] B-05 Establish a canonical format and example corpus.

#### Milestone M3

- [x] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [x] C-01 Run an obligation-generation/kernel-skeleton prototype over the existing subset.
  - The prototype is in `src/middle/verification/`: specification → obligation → producer candidate
    → kernel check → three-valued verdict; proof-term checking reuses `dep_core::Kernel` and does
    not connect to the production decision path.
- [x] C-02 Validate the three-rule specifications in the prototype.
  - The three rules are validated using core-term shapes (record/type family, proposition-typed
    proof function, precondition/postcondition as parameter/return types); elaboration from surface
    syntax to core terms belongs to P1/P2, and the prototype does not pretend to be connected.
- [x] C-03 Build red-state type-leak test cases.
  - Four classes of leak (width/join/unknown/proof trust) are kept permanently in manual mode in
    `tests/integration/type_leak_audit.rs`; red-state data supports Class D decisions and P1/P2
    fixes and does not affect the default suite.
  - Numeric policy (§9.3) and unknown boundaries (§3.3) are Class D decision points; this item
    provides decision data only and does not change the production decision path.
- [x] C-04 Build a diagnostic/proof-state interface prototype.
  - `ProofState`/`ObligationView` reuse E4023/E4018 and introduce no new codes; failure diagnostics
    include the proposition, reason, and location.

#### D Exhaustive Obligations (Current Pipeline, Parallel)

The track number is unrelated to the letter of the error class. This track changes only obligation
generation and decisions in the current pipeline and does not depend on the Π/Σ core.

- [x] D-01 Build red-state test cases for lost obligations.
  - The six shapes in §1.2.6 and the translation infidelity in §1.2.7 are recorded in
    `tests/integration/type_leak_audit.rs`; unrepaired shapes remain permanently in manual mode and
    move into the default channel after turning green; this item provides criteria only and does not
    change the production decision path.
- [x] D-02 Cover all expression positions when generating obligations; shapes that cannot be handled
      yield `Unproven` and must not be skipped.
  - Unified expression traversal covers control flow and compound expressions; arguments that cannot
    be formalized report E2031, and syntactic-position auditing has moved into the default channel.
- [x] D-03 Obligations with unknown values or multiple free variables must not be skipped: if they
      cannot be decided, the result is `Unproven`.
  - Unknown values and multivariable symbolic constraints continue into three-valued decisions; when
    curried outer layers or imported calls cannot be aligned, E2031 is conservatively reported,
    while legitimate refinement evidence continues to pass; loop-exit validation is still handled by
    D-05.
- [ ] D-04 Refined-variable self-cycles: after assignment, revalidate the variable’s own type
      constraint.
- [ ] D-05 Validate loop invariants as a whole at the exit (back edge, `break`); do not assume the
      invariant inside the loop body.
- [ ] D-06 Make termination obligations fail closed: an explicit measure on `while true` is
      evaluated as usual, and both well-foundedness and decrement must be `Proved`; measures are
      decided by path.
  - The hard well-foundedness obligation is a user-visible behavior change (Class D/F) and requires
    a user decision before implementation; `explicit_termination_measure.yx` is rewritten
    accordingly.
- [ ] D-07 Add per-operator fidelity dual tests for SMT translation; do not translate operators that
      are not faithful.
- [ ] D-08 Regenerate corpus/IR baselines and register behavior changes according to
      semantic-correction routing.

#### P1 Type Precision

- [ ] P1-01 Fix numeric width and arithmetic result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path-join/disjunction support.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type test cases and proceed red-to-green.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interface.
- [ ] P2-02 Connect proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Connect LogicSignature axioms/libraries.
- [ ] P2-04 Connect Γ/Assumption/ModelCheck.
- [ ] P2-05 Degrade SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forged/tampered/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.
- [ ] P2-08 Proof-producing adapter: register rules such as `linarith` in the signature and expand
      `unsat` into replayable steps.
- [ ] P2-09 Measure the impact of SMT degradation: list obligations in the current corpus that pass
      only through SMT implication (the “measure first” part of D7).

#### P3 Path State

- [ ] P3-01 Connect the three State projections.
- [ ] P3-02 Add branch joins/disjunctions.
- [ ] P3-03 Connect loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classification tests over the corpus.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface, including quantified forms in predicate
      bodies and bound-variable forms (the implementation status of RFC-027 “Syntax”).
- [ ] P4-02 Write the reference/optimized implementations.
- [ ] P4-03 Perform pure-function/bounded/structural-induction checking.
- [ ] P4-04 Pass one business-equivalence theorem.
- [ ] P4-05 Measure specification line count/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice work on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare/frame rules.
- [ ] P6-03 Build environment axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource → multi-resource → concurrency.
- [ ] P6-05 Build rejection cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a system-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build a canonical formatter.
- [ ] X-02 Add LSP/diagnostics/proof state.
- [ ] X-03 Build example corpora and toolchain examples.
- [ ] X-04 Connect CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review the rule budget after every stage.

### 10.1 Stage Summary

| Stage                                           | Tasks                                                                                                                                                                                               | Dependencies  | Acceptance                                                                                                                                       | Risks                |
| ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------- |
| P0 Contracts and measurement                    | Finalize this document; type-leak audit red-state cases; RFC-027c/011c revision drafts                                                                                                              | —             | Decision table D1–D15 has conclusions; audit has a failure list/classification                                                                   | Decision delays      |
| P0.5 Π/Σ core skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interface                                                                                                                 | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus migration classification                                                 | Largest work unit    |
| P0.6 Inductive families/proof terms/termination | Inductive families/recursive functions/proof terms/termination/positivity/erasure                                                                                                                   | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                               | Research-grade       |
| P0.8 Exhaustive obligations (parallel Track D)  | Current pipeline fail-closed: obligation positions, unknown values, multiple free variables, self-cycles, loop-exit verification conditions, hard termination obligations, faithful SMT translation | —             | Red-state cases turn green; valid programs have zero regressions (or item-by-item Class D decisions); baselines regenerated in the same commit   | Destructive          |
| P1 Type precision (on the Π/Σ core)             | Numeric width/implicit conversion/path join/unknown; red→green; baselines                                                                                                                           | P0.5, D2/D3   | Red-state cases turn green; valid programs have zero regressions (or item-by-item Class D decisions); numeric widths follow the library strategy | Destructive          |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom library; SMT degradation; adversarial tests                                                        | P0.5/P0.6, P1 | Proof-term type checking; forged/unregistered axioms are rejected; no bypass to Proved                                                           | Larger trust surface |
| P3 Path state                                   | State/join; branch disjunction; loop-invariant interface; connection to P1/P2                                                                                                                       | P1, P2        | Refinements are retained after joins; loop invariants can be checked; corpus has zero drift or classified items                                  | State explosion      |
| P4 L2 slice                                     | Type families/refinements/proof functions; ref/opt; pure functions + bounded/structural induction; certificate kernel; metrics                                                                      | P2, P3        | One business-equivalence theorem passes; specification line count/automatic-proof ratio/verification time are measured                           | Specification cost   |
| P6 IO/resources                                 | Resource types/protocols/frames/environment axioms; sequential single-resource → multi-resource → concurrency                                                                                       | P2, P3        | Type/proof rejects errors such as use-after-close; environment contracts are auditable                                                           | Concurrency hardest  |
| P7 Domain libraries                             | Business (Money/permutations)/system (resources)/simulation (tensors/units/conservation)                                                                                                            | P4, P6        | One vertical slice per domain; metrics                                                                                                           | Scope creep          |

### 10.1a Parallel Tracks (Decided)

D10 selects parallel execution. The tracks are as follows (Track D was added after the
obligation-loss audit on 2026-12-12):

| Track                                                         | Contents                                                                                                                                                               | Start/End | Merge point                                        |
| ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | -------------------------------------------------- |
| A Π/Σ core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                                                                                         | P0 →      | M2 core MVP                                        |
| B Specification–implementation reconciliation/basic usability | Generic constraints/record patterns available; bring GATs/conditionals/type families/Σ under control                                                                   | P0 →      | M1 boundary; M3 basic usability                    |
| C Verification-layer prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype over the existing subset                                                                           | P0 →      | Move to the kernel after M2/M3; M4 L2 slice        |
| D Exhaustive obligations                                      | Current pipeline fail-closed: exhaustive obligation generation, self-cycles, loop-exit verification conditions, hard termination obligations, faithful SMT translation | P0 →      | Does not depend on A/B/C and may land before P1/P2 |

Merge points:

- M1: The decision boundaries for D1–D12 are in §9.8; D2 belongs to the P1 numeric-library strategy;
- M2: The Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and Track C moves to the core;
- M3: Basic usability (generic constraints/record patterns) passes; A/B are aligned;
- M4: The kernel + L2 slice work on the core.
- Track D has no milestone: each item is merged directly into the current pipeline, and categories 5
  and 6 in `tests/integration/type_leak_audit.rs` subsequently turn green.

The tracks do not block one another; interfaces/contracts are aligned at M1. No track may introduce
a “spec-only feature” into a merge.

P5 has been removed (no LLM/external generator framework is introduced); the P6/P7 numbers are
retained.

### 10.2 P0: Contracts and Measurement

Deliverables:

- Finalize this document (design outline);
- RFC-027 revision list (Γ input, SMT acceptance criteria, proof-function trust);
- RFC-011/010/SPEC revision drafts (numeric/path/unknown);
- RFC-011c draft (Π/Σ core);
- RFC-039 stage/obligation revision draft;
- Conclusions for decision table D1–D12.

Not done: production-code changes; only temporary patches/measurements in scratch batch trees.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ type representation and checking; activate `DepFn`; `MonoType`/HM migration interface;
2. Universes/cumulativity/`space`/proof irrelevance;
3. Definitional equality (βδι/η/recursive functions); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit arguments/diagnostics;
5. Tests: dependent functions/pairs, universes, defeq; classify migration of the existing corpus.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; no breakage of the existing corpus (or item-by-item decisions).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursive functions/pattern matching (Vec/Eq/Fin/List);
2. Proof term / `space` / proof irrelevance / erasure;
3. Move termination/positivity/universe checking into the kernel;
4. Interface with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursive functions work end to end; proof terms are checked;
termination/positivity/erasure criteria are established; adversarial tests.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every type-system spec feature × specification section × implementation
   location × test × target stage;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); repair gaps;
3. Record patterns: parser/checker/exhaustiveness; make usable from scratch;
4. GATs/conditional types/type families/Σ: bring under 011c; explicitly defer/delete anything that
   cannot be brought under control;
5. Rules: 011c adds no spec-only features; every feature has an implementation/acceptance plan.
6. Canonical/legacy/deletion: choose a canonical form for every synonym/alias; delete unnecessary
   legacy forms immediately; register removals as Class D.

Acceptance: the matrix is complete; generic constraints/record patterns pass end to end;
GATs/conditionals/type families/Σ have destinations; there are no spec-only features.

### 10.2d P0.8: Exhaustive Obligations (Parallel Track D)

Before the kernel lands, the current pipeline must report an error for “obligations it cannot
handle.” This track changes only obligation generation and decisions in the current pipeline and
does not depend on the Π/Σ core.

Tasks:

1. Obligation generation covers all expression positions; shapes that cannot be handled yield
   `Unproven`;
2. Obligations with unknown values or multiple free variables must not be skipped;
3. Refined-variable self-cycles: revalidate after assignment;
4. Validate loop invariants as a whole at the exit (back edge, `break`), without assuming the
   invariant inside the loop body;
5. Termination obligations fail closed: an explicit measure on `while true` is evaluated as usual,
   and both well-foundedness and decrement must be `Proved`; measures are decided by path;
6. Add per-operator fidelity dual tests for SMT translation; do not translate operators that are not
   faithful;
7. Regenerate corpus and IR baselines, and register behavior changes according to
   semantic-correction routing.

Acceptance: categories 2, 5, and 6 in `type_leak_audit.rs` turn green with unchanged assertions;
control programs still report their original diagnostic codes; programs that previously conformed to
the specification have zero regressions (corpus that passed because obligations were skipped is
classified item by item, with Class A implementation fixes and Class D/F decisions first); the hard
termination obligation lands after a user decision, and `explicit_termination_measure.yx` is
rewritten as a positive example with a lower-bound refinement and supplemented with negative
examples.

### 10.3 P1: Type Precision (on the Π/Σ Core)

The implementation locations for numeric width and implicit conversion follow the
[B1 design draft](./numeric-widths.md); the core treats `Int(w)`/`Float(w)` only as distinct type
constructors (the D2 boundary in §9.8) and does not implement an arithmetic decision procedure.

Tasks:

1. Numeric width: both orders of `Int32+Int64`, `Int32*Int32`, `Mod`, `Float32+Float64`, and
   `Int+Float`; proceed red-to-green;
2. Implicit conversion: Int→Float at assignment sites; explicit `widen`/`narrow`;
3. Path join: after `y = if x > 0 { x } else { -x }`, prove `y >= 0`; use a disjunctive join or path
   split;
4. Unknown: report an error/Unproven for `TypeRef("?")` in verification code; FFI contracts;
5. Nominal types: reject mixed use of `UserId`/`OrderId` and `Int`/`Count`.

Acceptance: every red-state case proceeds red-to-green; valid programs have zero regressions
(item-by-item Class D decisions); corpus/IR baselines are regenerated in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. The kernel is a dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` serves as the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environment contracts);
3. `Certificate`/`ProofStep` are retained as a transition form for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/over-budget; removing the kernel must cause failure.

6. Proof-producing adapter (P2-08) and SMT-degradation impact measurement (P2-09).

Acceptance: proof-term type checking; forged/unregistered axioms are rejected; no bypass to
`Proved`; SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 are updated; Class D behavior
changes are adjudicated.

### 10.5 P3: Path State

Tasks:

1. A unified reading of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunctions; kill/barrier rules;
3. Loop-invariant interface (provided by a person/tool; the compiler does not guess);
4. Connection to Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements are retained after joins; obligation generation is exhaustive and unhandled
shapes yield `Unproven`; loop invariants can be checked; unknown is not treated as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimum specification surface (Type families/refinements/proof functions; no new keywords),
   including quantified forms in predicate bodies and bound-variable forms;
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure functions/bounded/structural induction;
4. Proof-term/certificate kernel checking;
5. Metrics: specification line count/automatic-proof ratio/verification time.

Acceptance: one business-equivalence theorem passes; failures produce counterexample/obligation
diagnostics; nothing is silently accepted.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare/frame rules;
3. Environment axiom library/runtime monitoring;
4. Sequential single-resource → multi-resource → concurrency.

Acceptance: types/proofs reject use-after-close/double-close/protocol-order violations; environment
contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- System: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Build only one vertical slice per domain; “the complete domain library” is not a stage acceptance
criterion.

### 10.10 Do Not Do This Now

- Lean’s mathematical library/tactic ecosystem/full mathlib (this is not a general theorem prover);
- Complete IO/concurrency Hoare logic (Stage 6);
- Core implementations for groups/quotient types/units/physics/simulation (touch them only while
  building domain-library slices);
- Native backends/translation validation (design these separately at the system level);
- Mathematical formalization not required for program verification.
- No LLM/external generator framework is introduced; LLM/tool-generated code/specifications/proofs
  are merely external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel soundness

| Test                                                             | Expected result                     |
| ---------------------------------------------------------------- | ----------------------------------- |
| Tampered certificate-step conclusion                             | Unproven                            |
| Proof term has the wrong type                                    | Unproven                            |
| Unregistered axiom/library entry                                 | Unproven                            |
| Replaced signature_hash                                          | Unproven                            |
| Unregistered rule                                                | Unproven                            |
| Certificate carries a fake Γ / Assumption is not in the actual Γ | Unproven                            |
| Sat model does not satisfy the negated proposition               | Unproven (must not be Disproved)    |
| Exceeds the replay-step limit                                    | Unproven                            |
| Valid certificate                                                | Proved, with reproducible `checked` |

Adversarial tests must include red-to-green evidence; removing the kernel must cause failure
(mutation testing).

### 11.2 Type Precision

- Numeric: both operand orders, widths, mixed types, `Mod`, and `Float32/Float64`;
- Path: disjunctions/refinements after a join;
- Unknown: rejected by verification code;
- Nominal: mixed type use is rejected or explicitly converted.
- Obligations: all six shapes in §1.2.6 report errors (parallel Track D);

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

- P1/P2 behavior changes (width rejection, SMT-only becoming Unproven) are Class D: user
  adjudication + baseline regeneration in the same commit + manual diff review;
- Behavior changes in parallel Track D fall into two classes: those violating existing clauses
  (§1.2.6, first five rows and termination path obligations) are Class A and proceed red-to-green;
  termination well-foundedness as a hard obligation is Class D/F and requires a decision first.
- Corpus/IR snapshots must not be changed merely because they “turn red”; classify them first;
- Do not delete tests to make them green; test retirement passes three gates (clause/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Description                                                                                 | Mitigation                                                                                          |
| -------------------------------------- | ------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence cannot be automated for arbitrary programs                            | Restrict to fragments/bounded/property; return Unproven rather than guessing                        |
| Specification bottleneck               | Formalizing business intent is costly; an incorrect specification yields an incorrect proof | External drafting + human confirmation; reference implementation lowers the threshold               |
| Trust chain                            | The kernel is trusted, but interpreters/backends/environments are not proven                | Explicitly register them in Stage 1; proof terms in Stage 2; system-level translation validation    |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade     | P0.5/P0.6 in stages; start with Π/Σ/defeq/elaboration; put inductive families/proof terms later     |
| Performance                            | Certificate generation/replay/caching may slow compilation                                  | Budgets/incremental processing/caching; start with small fragments                                  |
| External proof-generation errors       | External proofs are outside the TCB by default                                              | The kernel rejects them; diagnostics/repair; no silent acceptance                                   |
| Incorrect axioms                       | An incorrect axiom makes a proof meaningless                                                | Manifest/hash/audit; small kernel; split axioms by domain                                           |
| Scope creep                            | Business/system/simulation/groups/units are all desired                                     | One core, many libraries; one vertical slice per stage                                              |
| Specification–implementation inversion | The specification runs ahead, and basic features are unavailable                            | §10.2c comparison matrix; basic usability runs in a parallel track; 011c adds no spec-only features |
| RFC process                            | Reviewing/amending/adding RFCs is costly                                                    | Start with 027c/011c; prioritize modifications                                                      |

### 12.2 Open Questions

1. Should the top-level specification begin with `impl ≡ ref` or pre/postconditions? (D6)
2. What is the form and trust level of a “coverage certificate” for bounded validation?
3. How is the size of disjunctions in path joins controlled (pruning/abstraction)?
4. How are typed proof terms for proof functions made compatible with existing `Bool` proof
   functions?
5. Who maintains environment axioms for resources/IO, and how are they versioned?
6. When and through which interface do groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module export (Stage 4)?
9. SMT trust strategy: small kernel + certificates / validated solver + translation in the TCB /
   hybrid? (D11)
10. Semantics of integer `/` and `%` for negative operands (D13): unspecified by the SPEC; the
    current `/` truncates toward zero and `%` yields a nonnegative remainder;
11. Diagnostic code for the hard termination well-foundedness obligation (D14);
12. Whether to retain RFC-027 §11 automatic dispatch (D15);
13. How to decide the core integer representation and q (RFC-011c Q13, Q14);
14. The current behavior under wasm when a termination obligation is undecided has not been
    measured; the target behavior is to report an error when it cannot be proved (RFC-027, “Open
    Questions”).

### 12.3 Unverified Items

- The existing behaviors cited in §1.2.1–§1.2.5 come from repository searches/reading, with the
  red-state cases in `tests/integration/type_leak_audit.rs` as the authority; §1.2.6 and §1.2.7 are
  measurements taken on 2026-12-12 at revision `60166139e`.
- RFC clause line/section numbers follow the current body on `dev`; recheck them before revising.
- Performance/coverage figures have not been measured before P4, and target values must not be
  hardcoded.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                        |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | Path condition + refinements + resource assertions at a program point                                                                                          |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                    |
| Spec               | pre/post, two-sided equality, invariants (expressed with Type families/refinements)                                                                            |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                        |
| Producer           | A component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply an unreliable implementation |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                        |
| CheckedCertificate | A certificate validated by the kernel                                                                                                                          |
| VC                 | Verification condition                                                                                                                                         |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                   |
| Γ/Ω/Ρ              | Path condition/refinement map/resource assertions                                                                                                              |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                       |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                  |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                            |
| Proof term         | Inhabitant of a proposition; Curry-Howard                                                                                                                      |
| elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                        |
| defeq              | Definitional equality after βδι/η/recursive-function reduction                                                                                                 |
| Universe           | Type_n (internal levels); prevents Girard’s paradox; propositions and data share universes, distinguished by the `space` reading                               |
| Erasure            | Proofs/compile-time items do not enter the runtime                                                                                                             |

Code, specifications, and proofs written by LLMs/tools/people are external inputs, not compiler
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

> It has been decided not to add keywords: specifications use `Type` families + proof functions; the
> current syntax follows RFC-027 §4.3.

### 13.3 Document Map

| Document                                                                                                        | Purpose                                                          |
| --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Proof pipeline/kernel/Σ/termination                              |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings/value dependence/Σ                           |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax/universes                                    |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four layers/stages/obligations                                   |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Ownership/borrowing proofs                                       |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Testing/gates                                                    |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | Type-system specification                                        |
| [01-architecture](../architecture/01-architecture.md)                                                           | Layers/stages/obligations                                        |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-correction routing                             |
| [rfc-027-revisions.md](./rfc-027-revisions.md)                                                                  | Itemized RFC-027 revisions and acceptance mapping                |
| [B1 Numeric Width and Conversion Design](./numeric-widths.md)                                                   | Width lattice/conversions/overflow; pending decisions in its §16 |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                                             |
| [coding-rules](../coding-rules.md)                                                                              | Code rules                                                       |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                                              |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinement), `layers/equivalence.rs` (equivalence), `judgement.rs` (decision points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (stages), `src/driver/obligations.rs`
(obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category               | File/Directory                                                                                                                                   | Change                                                                                                                               |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| Π/Σ core               | `src/middle/dep_core/`, `src/middle/dep_bridge/` (prototypes, no production call sites)                                                          | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration                                                    |
| Kernel                 | `src/middle/verification/` (prototype, no production call sites); the production integration point is determined during P2-01                    | Obligations, `LogicSignature`, certificates, producer candidates, kernel checking; integrate `predicate.rs`                          |
| Proof types            | `src/frontend/core/sema/proof/`                                                                                                                  | CheckVerdict; certificate/proposition types; Γ input                                                                                 |
| Refinement layer       | `src/frontend/core/sema/layers/predicate.rs`                                                                                                     | Integrate the kernel; SMT degradation; ModelCheck                                                                                    |
| Exhaustive obligations | `sema/checker/refinement.rs`, `sema/proof/dep_graph.rs`, `sema/proof/smt/translate.rs`, `sema/layers/predicate.rs`, `sema/layers/termination.rs` | Exhaustive obligation generation; self-cycles; loop-exit verification conditions; hard termination obligations; faithful translation |
| Path state             | `assumptions.rs`, `checker/refinement.rs`                                                                                                        | Join; State reading; loop invariants                                                                                                 |
| Basic usability        | parser/checker/pattern matching                                                                                                                  | Generic constraints end to end; record patterns; exhaustiveness                                                                      |
| Numeric precision      | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs`                                                            | Nominal widths; explicit widening; operator axioms                                                                                   |
| Unknown types          | `types.rs`, `checker/interface.rs`, IR/lowering                                                                                                  | Tighten `TypeRef("?")`; FFI contracts                                                                                                |
| L2                     | Syntax/frontend/checker                                                                                                                          | Type families/refinements/proof functions; vertical slice                                                                            |
| Diagnostics            | `codes/e4xxx.rs`, `locales/*`                                                                                                                    | Reuse E4018/E4023; add only if necessary                                                                                             |
| Stages/obligations     | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                                                                                      | Register new stages/obligations                                                                                                      |
| Tests                  | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                                                                                      | Adversarial/mutation/end-to-end                                                                                                      |
| Baselines              | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                                                                             | Regenerate Class D changes in the same commit                                                                                        |
| Documentation          | RFC-027/011/010/039, SPEC, this design                                                                                                           | Revise/add 027c/011c                                                                                                                 |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work units remain outside its scope:

- Complete Hoare logic for IO/concurrency/ownership;
- Native backends/translation validation/system-level work;
- Group/quotient/unit/physics/simulation domain libraries;
- Lean’s mathematical library/tactic ecosystem (not a general theorem prover).

---

## 14. Conclusion

The core of this design can be stated in one sentence: **programs are state transitions, types are
path-sensitive state predicates, specifications are relations, certificates are checked by a small
kernel, SMT/proof search are outside the TCB by default, and conclusions require certificates; they
may be promoted after verification.** It uses complete Π/Σ as its language foundation and combines
types/proofs/program logic/ownership/automation into an auditable acceptance compiler. It is not a
Lean clone; its differentiation lies in program logic and acceptance engineering.

Priority: **the Π/Σ core first, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** Engineering proceeds through parallel tracks: A
Π/Σ core, B specification–implementation reconciliation/basic usability, and C verification-layer
prototype; the M1 boundaries are implemented first to avoid “specification promises > implementation
availability.” No stage uses “a stronger design” as its selling point; acceptance requires
certificates to pass the kernel, diagnostics to support repair, and types not to lose information.

This document is a design outline; RFC revisions are listed in §9, and implementation follows the
roadmap in §10. The next step is parallel Track D (from D-04 in §10.0, exhaustive obligations in the
current pipeline) and connecting the core to production (from A-11, RFC-011c).
