---
title:
  'Core Verification Design Outline: Π/Σ, Path-Sensitive Hoare, Certificate Kernel, and Program
  Equivalence'
description:
  'An acceptance-oriented compiler: Π/Σ core, state model, certificate kernel, program-equivalence
  specifications, and implementation roadmap'
---

# Core Verification Design Outline

> This document is a design outline, not an RFC body or a task ledger. Semantic decisions are
> governed by RFC revisions; task contracts are governed by issues / AgentTeams.
>
> Authority chain: RFC (basis) → SPEC / design documents. This document proposes revisions to
> RFC-027, RFC-011, RFC-010, and RFC-039, and uses sub-RFCs 027c/011c to carry new surface area; it
> provides an implementation roadmap. See Section 9 for the revision list and Section 10 for the
> roadmap.

## 0. Summary

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates programs into
path-sensitive state transitions, automatically generates proof obligations, hands those obligations
to a producer outside the TCB (symbolic execution, SMT, proof search) to find certificates, and has
a small kernel, `Kernel::check`, replay them step by step. A specification is a relation between
states: `pre/post`, `impl ≡ ref`, or `invariant`. Ownership, IO, units, and group actions are domain
libraries over the same set of state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination/erasure.
The verification layer (path-sensitive Hoare, certificate kernel, program equivalence) is built on
this core. It is not a Lean clone: its differentiation lies in program logic and acceptance
engineering, not in the core calculus, although the core calculus is a necessary prerequisite. It
addresses five specific problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications/proof
   terms.
1. The trust root for proofs is SMT’s `unsat`, not a certificate.
2. Types lose information in four places: numeric width, implicit conversion, path joins, and
   unknown types; obligations are silently skipped in six shapes, and SMT translation is
   inconsistent with language evaluation (§1.2.6, §1.2.7).
3. There is only single-program refinement, not equivalence between programs.
4. There is no structured acceptance-diagnostics and repair loop.

Success criterion: a business theorem of the form `impl ≡ ref` is proved, under a given
specification and axioms, by a certificate checked by the kernel; an SMT/proof-search conclusion
does not constitute `Proved`; type leaks have red-state test cases and classifications; diagnostics
can guide external repairs.

## 1. Problems

### 1.1 The acceptance gap for automatically generated code

The cost of code generation is decreasing, while the cost of acceptance is increasing. Testing is
probabilistic: it can show only that “this set of inputs did not trigger an error,” not that “all
inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but cannot
rule out business semantics, units, numeric boundaries, or information loss after path joins.

The typical defects in automatically generated code are not in “syntax/method names,” but in six
classes of information loss:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and an
  operator’s result type varies with operand position.
- Path insensitivity: refinements within branches are lost after the join, leaving only the declared
  type after an `if`.
- Unknown/dynamic: an IR result type falls back to `TypeRef("?")`, and FFI returns opaque handles.
- Proof trust: SMT `unsat` is directly treated as `Proved`, with no certificate or kernel.
- Silently skipped obligations: verification conditions are generated only at some syntactic
  positions; when a value is unknown, the entire obligation is skipped and the program passes
  without diagnostics.
- Unfaithful translation: operators whose SMT encoding differs from language evaluation semantics
  are translated as “nearby operators,” yielding a “true” result that is false under the language
  semantics.

These are not abstract complaints that “the types are not strong enough”; they are concrete
inconsistencies that can be identified in the repository.

### 1.2 Information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` directly returns the **left operand’s** type for `Int(_) + Int(_)`; it does
  the same for `Float(_) + Float(_)`.
- The operator interface’s builtin scalar matching compares “variants” and is width-insensitive;
  `Int(32)` and `Int(64)` are treated as the same kind at dispatch.
- `TypeConstraintSolver`’s `unify` in turn requires `Int(n1)` and `Int(n2)` to satisfy `n1 == n2`.
- The result of these three inconsistent criteria is that `Int32 + Int64` is accepted and may have
  result type `Int32`; `Int64 + Int32` may have result type `Int64`; and `a + b` and `b + a` may
  have different types. Mixed `Int + Float` always returns `Float(64)`, losing `Float32`. The
  assignment site also permits implicit widening from `Int → Float`.

This is direct evidence that “two kinds of int are not one kind” and that “`+-` changed.” It is not
a style issue; the type domain is broader than the business domain.

#### 1.2.2 Refinements are lost at path joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within a branch are removed by depth at `exit_scope`; the state after the join has no representation
for “disjunction.” Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path.
```

Path sensitivity exists only inside an individual branch and does not cross a join. This is a common
source of code that “looks correct but gets the boundary wrong.”

#### 1.2.3 Unknown-type fallback

When the result type of a call cannot be determined, the IR side of `TypeCheckResult`’s
`expr_result_types` explicitly falls back to the unknown type `TypeRef("?")`. This is not the source
language’s `Any`, but it is the compiler’s internal “any hole”: once the IR/backend receives an
unknown type, it can only handle it conservatively or dynamically.

FFI’s `ExternRef`/`LibraryRef` are opaque handles, and there are currently no
contract/ownership/lifetime proofs. If reflection (RFC-033 draft) is implemented, it will open
another dynamic surface.

#### 1.2.4 Proof trust

- The failure algebra only has `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `layers/predicate.rs`’s `try_implication` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time into a `Bool` (`proof_execution.rs`), rather than
  being proof terms replayed by a kernel.
- RFC-027’s contract is “producer submits proof/certificate → kernel replays → verdict.”

#### 1.2.5 Specification–implementation inversion

The specification already contains GATs (§6.2), conditional types (§8.1), type families (§8.2), and
dependent record Σ (§8.3); however, basic usability has not been aligned:

- No production implementation of record patterns can be found in `src/` (`Pattern::Record`/record
  pattern have zero matches); record destructuring in the specification/examples cannot be promised
  as a usable feature.
- Generic constraints (`T: Add`) have corpora/tests, but coverage is incomplete (cross-module/record
  fields/nested constraints, etc.; the historical scope notes in #511/#519).
- Result: the specification promises more type features than users can actually use; this is a
  credibility problem, not merely a case of “the documentation being ahead.”

The Π/Σ core is to absorb GATs/conditional types/type families/Σ, but it must proceed bottom-up:
first make generic constraints/record patterns usable, then add GATs/conditionals/type
families/complete Π/Σ. 011c must no longer introduce “spec-only” features; every feature must have
an implementation/acceptance plan (see the comparison matrix in §10.2c).

#### 1.2.6 Obligations are silently skipped

RFC-027 §3.4 and §12.2 require inability to prove an obligation to be a compilation error. The
current pipeline skips entire obligations in six shapes, allowing programs to pass without
diagnostics. The following table records results measured on 2026-12-12 at revision `60166139e`
using `yaoxiang-rs check` and `run`; the red-state criteria and minimal source are in
`tests/integration/type_leak_audit.rs`:

| Shape                   | Minimal program                                                                                                                                                                                                                                            | Observed                                                                   |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Unknown value           | `f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }` (`NonNeg` means `{ n >= 0 }`); control: when `y` is the constant `0 - 5`, E2030 is reported                                                                                                          | Passes; runtime returns `-5`                                               |
| Syntactic position      | The function body is written as `{ return divide(x, y) }`, or `v: Int = divide(x, y) + 1`, where `divide: (a: Int, b: IsPositive(b)) -> Int`; control: when the function body is directly `divide(x, y)`, E4018 is reported                                | Passes; the latter then causes a division-by-zero E6001 at runtime         |
| Multiple free variables | `h(p, p + 1)`, `h: (x: Int, y: SumUpTo(x, y)) -> Int`, where `SumUpTo` means `{ s == n * 2 }`, and `p` is a function parameter; control: with constant arguments `h(3, 4)`, E4018 is reported                                                              | Passes; runtime returns `4`, while the type claims `y == 2 * x`            |
| Self-loop               | After `mut z: NonNeg(z) = 3`, assign `z = 0 - 5`; control: assigning to a dependent variable (`s: Inv(i, s)` followed by `i = 7`) reports E4018                                                                                                            | Passes; runtime returns `-5`                                               |
| Loop invariant          | `mut s: Inv(i, s) = 0`, with loop body `s = s + 5; i = i + 1` (`Inv` means `{ s == i }`); control: writing the same two assignments outside the loop reports E4018                                                                                         | Passes; when `n = 3`, runtime returns `15`, while the type claims `s == i` |
| Termination             | `while true { i = i + 1; i }` binds `Terminates(0 - i)` or `Terminates(i)`; `while i > 0 { if c { i = i - 1 } }` with `i: AtMost(10, i)`. Control: a bounded loop whose measure does not decrease reports E4022, and unconditional increment reports E4021 | Passes; neither terminates at runtime                                      |

The causes differ:

- **Unknown value and multiple free variables**: when an obligation’s free variables have no known
  values at the current program point, or call arguments cannot be reduced to constants,
  `checker/refinement.rs` skips the obligation directly; this has the same root cause as §1.2.2.
- **Syntactic position**: argument obligations are generated only in three statement positions (a
  binding with a type annotation, an assignment whose right-hand side is directly a call, or an
  expression statement that is directly a call). A call after `return` or nested inside another
  expression is not among them.
- **Self-loop**: `proof/dep_graph.rs` excludes a variable itself when registering dependencies, so
  assigning to a refined variable does not trigger re-verification.
- **Loop invariant**: assignments inside a loop body are not re-verified. Re-verifying each
  assignment is not suitable for a multi-variable invariant in the first place; the correct
  criterion is the exit verification condition in RFC-027 §6.
- **Termination**: when the loop condition is `true`, the explicit measure is not decided. Measure
  strategies 3 and 4 treat a decreasing assignment in a conditional branch as though it executes on
  every iteration. Failure to prove well-foundedness still passes. This was originally permitted by
  RFC-027a (direction only, without rejection), contradicting RFC-027 §6.8 and §12.2; the two RFCs’
  provisions have now been unified into hard obligations.

Classification: the first five rows and the path obligation for termination violate already-written
provisions and belong to class A, to be fixed directly after red-to-green conversion; making
termination well-foundedness a hard obligation is a user-visible behavior change of class D/F and
requires user adjudication before implementation.

#### 1.2.7 SMT translation is inconsistent with language evaluation

`proof/smt/translate.rs` translates integer `/` to SMT-LIB `div` and `%` to `mod`. SMT-LIB integer
division is Euclidean division; in the language, `/` truncates toward zero and `%` produces a
nonnegative remainder (measured on 2026-12-12 at revision `60166139e`: `-1 / 2 = 0`, `-7 / 2 = -3`,
`-7 % 2 = 1`). The two disagree for a negative dividend, and §1.2.4’s bare trust channel turns this
into false acceptance:

| Minimal program                                                                                                                                                   | Observed                                                                          |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| Predicate `{ a >= a / 2 }`, with `take: (a: HalfGe(a)) -> Int` called under path condition `-1 <= x <= 0`; control: constant argument `take(0 - 1)` reports E4018 | Passes; runtime returns `-1`—in the language, `-1 / 2 = 0`, so `-1 >= 0` is false |

The SPEC does not define the semantics of `/` and `%` for negative operands, and their division
identity does not hold (`(0 - 7) / 2 * 2 + (0 - 7) % 2 = -5`). The semantics are decided by the SPEC
([B1 design draft](./numeric-widths.md), Q9); until that decision is made, the verification layer
does not translate these two operators, and obligations containing them return `Unproven` (RFC-027
§8.3). Classification: class B (silent mismatch).

### 1.3 Coverage and gaps in the existing RFCs

| RFC                                                                                                             | Already covered                                                                                  | Gaps required by this design                                                                                                                                                                   |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdicts, certificate/kernel design, SMT outside the TCB by default, Σ, termination | Kernel is not connected to production (prototype in `src/middle/verification/`); obligation generation is incomplete (§1.2.6); no inter-program equivalence; proof-function trust is undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings `q ∈ {0,1,ω}`, compile-time value arguments, single-value pinning, Σ         | No complete Π/Σ/inductive families/proof terms; no numeric/path/unknown precision policy                                                                                                       |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                             | No surface for numeric nominal types/units/quotient types                                                                                                                                      |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                             | Placement of verification stage/certificate obligations/L2 specification elaboration                                                                                                           |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                                 | Resource logic/IO protocols/environment axioms                                                                                                                                                 |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                          | Adversarial test forms for certificates/kernel                                                                                                                                                 |

Conclusion: the existing RFCs are sufficient for the skeleton of a “proof pipeline,” but not for the
complete design of “path-sensitive Hoare + program equivalence + type precision.” The approach must
be **primarily modification, secondarily addition**: rewrite RFC-027 for the kernel/Γ/SMT
downgrade/proof-function trust; rewrite RFC-011/010/SPEC for numeric/path/unknown precision; rewrite
RFC-039 for stages/obligations; use sub-RFC-027c for L2 relational specifications; use sub-RFC-011c
for the complete Π/Σ core (see §9.9).

### 1.4 Design goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/pairs, inductive families, proof terms, universes,
   defeq, elaboration, termination, and erasure; it is the language foundation for the verification
   layer.
1. The kernel is the sole exit point for `Proved`; SMT/proof search produces only candidate
   certificates or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins preserve
   disjunction information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence is
   writable and checkable.
4. Type precision is sufficient for the above specifications: numeric, nominal, path, and unknown
   information are all preserved; obligations are not skipped because of syntactic position or
   unknown values (§1.2.6); and the verification layer’s encoding agrees with language semantics
   (§1.2.7).
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification–implementation consistency: every spec feature in the type system has an
   implementation/acceptance plan; there are no spec-only features.

**Non-goals (this phase)**

- Complete Hoare logic for IO/concurrency/ownership (start with pure functions, sequential
  execution, and a single resource).
- Native backends/translation validation (designed separately at the system level).
- Group/quotient/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works).
- Lean’s mathematical library/tactic ecosystem/full mathlib; this is not a general theorem prover.
- Mathematical formalization not required for program verification.
- No LLM/external generator framework; code/specifications/proofs generated by LLMs/tools are merely
  external inputs.

The Π/Σ core is a necessary investment, but “stronger” is not the goal; the goal is program
acceptance.

## 2. Core Model

### 2.0 Dependent Type Core (Π/Σ): Language Foundation

The verification layer is not built in the air: it needs a language core capable of expressing
“propositions/proofs that depend on values.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Contents                                                                                   | Relationship to existing code                                                        |
| ---------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| Π type                 | `(x: A) -> B(x)`; dependent functions; application; βη                                     | `DepFn` is a dormant seed; `Fn` does not support dependent return types              |
| Σ type                 | `(x: A, B(x))`; dependent pairs; projections; Σ records                                    | Reuses `record_model`/Σ records; extends `Struct`                                    |
| Inductive family       | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursive functions/pattern matching           | `Enum`/`Struct` are an ADT subset; inductive families/recursive functions are needed |
| Universe               | `Type_n` (internal levels); cumulativity; proof irrelevance                                | `UniverseLevel` is a seed; complete checking is needed                               |
| Definitional equality  | βδι, η, recursive-function computation; normalization/convertibility                       | `defeq`/`normalize` are seeds; complete type-level support is needed                 |
| Proof term             | Proposition=type; proof=resident; erasure                                                  | RFC-027’s `Certificate` is transitional; target=proof term                           |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, error messages     | Existing HM inference must be migrated/coexist                                       |
| Termination/positivity | Structural recursion/well-foundedness; positivity of inductive families; universe checking | Termination layer exists; must be moved into the kernel                              |
| Erasure                | Proofs/compile-time terms do not enter the runtime layout                                  | Σ witness erasure already exists; must cover the whole core                          |

**Why completeness is necessary**:

- L2 specifications need value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which the
  restricted subset cannot express.
- Proposition=type and proof=term are necessary for the kernel to check proof terms rather than
  merely trusting steps or a solver.
- Resources/protocols/units/group actions need dependent types (e.g., file-handle state, currency
  units, vector lengths). These are what the Π/Σ core must express; the concrete domain-library
  rules are L4, and the core does not implement domain theory.
- A unified term world (RFC-027 §4) requires types/propositions/proofs/programs/resources to share
  one term language.

**Costs**:

- Replace/extend HM inference, monomorphization, and the `MonoType` representation; activate
  `DepFn`; reuse Σ records.
- Elaboration/defeq/termination/universes/inductive families are research-grade engineering;
  performance and error messages are long-term work.
- Existing corpora/tests must be migrated and classified; this is not “adding a feature,” but
  replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core supplies the **language/proof terms**; the verification layer supplies **program
  logic** (State/Hoare/specifications/certificates).
- The kernel is a dependent type checker; `LogicSignature` is the axiom/library interface; SMT/proof
  search produces proof terms/lemmas.
- Path-sensitive Hoare can be a logic encoded in dependent types (proposition=type), or an
  independent judgment + proof term; either way, the kernel checks it.

### 2.1 Four Concepts

| Concept     | Semantics                                                              | Carrier                                                                |
| ----------- | ---------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| State       | Path conditions + refinements + resource assertions at a program point | `Γ`, `Ω`, `Ρ`                                                          |
| Transition  | `{P} stmt {Q}`; composition for sequencing/branches/loops/calls/IO     | Hoare rules                                                            |
| Spec        | A relation between initial/final states, or between two programs       | `pre/post`, two-sided equality, invariants (Type families/refinements) |
| Certificate | A proof term/derivation sequence (a proof term under Π/Σ)              | `Kernel::check` type checking                                          |

Two engines: **Producer** (symbolic execution/SMT/proof search, outside the TCB) and **Kernel** (the
sole trust component). One loop: **diagnose → repair → re-accept**.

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
      Compile passes  Compile error  Supply evidence/repair
```

### 2.2 State: Path Conditions + Refinements + Resource Assertions

The semantic definition of State is:

```
State = (Γ, Ω, Ρ)
Γ : Path conditions (conjunction of Boolean propositions)
Ω : Refinement map (variables/fields/terms → constraints)
Ρ : Resource assertions (ownership/handles/protocol state)
```

- `Γ` contains facts established on the current control-flow path; they come from branch guards,
  `assert`, `match` patterns, and audited injection at evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` extends resources/IO; it may be empty before stage 6.
- State is a semantic object; the implementation need not materialize one object per line. A
  symbolic executor maintains `(Γ, symbolic state)`, and State is a way of reading it.

**Join**: the exit state of branch `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = Merge by variable: retain constraints common to both branches; preserve differing constraints as a disjunction
Ρ_out = Resource assertions must agree on both sides; any mismatch is an error (a resource cannot “sometimes exist and sometimes not”)
```

**Path split**: when disjunctive representation is insufficient (e.g., exact integer intervals),
split the state by branch/guard and prove the same goal separately. Path splitting is a precision
fallback, not the default; by default, use disjunctive joins to control state size.

**Evidence barrier**: function bodies/closure bodies/`spawn` bodies are barriers; facts outside the
body do not enter it, and facts inside it die on exit. The current `FlowSensitiveGamma` already has
a barrier concept; this design elevates it to an explicit State rule.

**Kill set**: when assigning to a `mut` variable, kill all Γ facts that reference that variable;
this is conservative but sound. Path sensitivity does not mean “remember every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of each statement is a state transition:

| Statement                    | Rule (summary)                                                                                                                                                           |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Assignment `x = e`           | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts that depend on `x`                                                                                                 |
| Sequencing `s1; s2`          | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                                                                            |
| Branch `if c {s1} else {s2}` | Prove each branch separately; use the join in §2.2 at the exit                                                                                                           |
| Loop `while c {s}`           | Requires invariant `I`: one `I ∧ c ⇒ wp(path to that exit, I)` for the back edge and each `break` exit, and `I ∧ ¬c ⇒ Q`; prove termination separately (variant/measure) |
| Call `f(a)`                  | Use `f`’s `pre/post` contract; arguments satisfy `pre`, and the return value satisfies `post`                                                                            |
| IO `read(f)`                 | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (stage 6)                                                                                    |
| `unsafe`/FFI                 | Boundary contract + runtime checking; verification code must not silently pass through it (stage 6)                                                                      |

**Forward vs. backward**: by default, use **strongest postconditions (SP)** for path-sensitive
inference because it directly produces State; when the target specification is a postcondition, use
**weakest preconditions (WP)** to generate obligations. The two are equivalent; choose whichever is
easier to automate rather than inventing a second semantics.

**Obligation generation**: every transition point produces a verification condition (VC); a VC is a
proposition handed to a producer to find a certificate. If the producer cannot produce one, the
result is `Unproven`, and silent acceptance is forbidden. Loop invariants/call contracts/resource
protocols are VC inputs; when one is missing, a person/tool supplies it, and the compiler does not
guess.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimum specification surface (current RFC-027 syntax: propositions are types, proofs are
functions; pre/post use refinement types) is:

```
# Proposition/proof (RFC-027 §4.3)
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# Precondition: argument refinement (RFC-027 §10)
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# Postcondition: return value depends on a refinement (RFC-027 §10)
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

The proposition body of `CheckoutOptEquiv` contains business-function calls and is therefore a 027c
relational proposition; current RFC-027 only covers data refinements such as `Positive`/`Sorted`. It
has been decided **not to add keywords**: specifications use `Type` families/refinements/proof
functions; under Π/Σ, propositions are types and proofs are terms.

**Scope**:

| Form                    | Meaning                                                                             | Automation                                                   |
| ----------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| Universal               | Prove `impl ≡ ref` for all inputs                                                   | Requires induction/invariants; hardest                       |
| Bounded/business domain | Verify within a domain (e.g., shopping cart ≤ N items), with a coverage certificate | Symbolic execution/enumeration; often sufficient in practice |
| Property                | Prove only invariants (inventory is nonnegative, total equals line-item sum)        | Cheapest; possible at L1                                     |

**Equivalence kinds**:

- **Observational equivalence**: identical inputs produce identical outputs (pure functions).
- **Trace equivalence**: identical sequences of external interactions (IO/protocols).
- **Refinement**: the implementation’s permitted behavior set ⊆ the specification’s permitted
  behavior set.
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: a compiler can accept correctness only “relative to a specification,” not
whether the specification reflects the intended behavior. A person confirms the specification;
external parties may draft it but cannot replace confirmation. This step cannot be eliminated.

### 2.5 Certificate: Proof Terms/Derivations, Γ

A certificate is the compile-time representation of a “proof term”: a set of derivation steps
arranged according to signature rules and meaningful only relative to a `LogicSignature`. The
structure and kernel checking rules appear in §4.2 and §4.3; only one boundary is established here.

**Γ as an argument is mandatory**: the input to `Kernel::check` is
`(Γ, proof, proposition, signature)`, and an `Assumption` step must match an entry in the initial Γ.
The certificate does not carry assumptions (RFC-027 §4; revision-list items R-01 and R-02). If the
producer is outside the TCB and a certificate could carry its own assumptions, it could simply carry
`[P]` and prove `P` with one `Assumption` step.

Under Π/Σ, proof terms replace this step structure; the step form remains for external lemmas/axiom
libraries (§4.9).

**Certificate lifecycle**: in stage 1, the kernel checks and then discards it (checking itself is
the purpose); in stage 4, add cross-module caching/incremental reuse (invalidated by
`signature_hash`). Do not create a dead “certificate store” field in stage 1.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, and proof search; produces candidate
  certificates/hints/counterexamples. **Outside the TCB by default**: its conclusions require
  certificate/model verification; this does not imply that its implementation quality is poor.
- **Kernel**: deterministic replay; it does not search, guess, or fill in certificates; it is the
  sole `Proved` exit point.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs must likewise be accepted or
  rejected by the kernel; diagnostics must be actionable.

### 2.7 An Example Used Throughout

Business function: shopping-cart total, including discounts. Types/functions use the current syntax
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

> Note: the proposition body of `TotalOptEquiv` contains business-function calls and is therefore a
> 027c relational proposition; current RFC-027’s predicate pipeline only covers data refinements
> such as `Positive`/`Sorted`, not arbitrary function calls. It has been decided **not to add
> keywords**: use a `Type` family + proof function when a named specification is needed, and do not
> introduce `theorem`/`≡`.

Acceptance path:

1. Type/unit checking for `total_ref`/`total_opt`: `Money` uses the same currency; `+` does not mix
   widths.
2. Path-sensitive obligations: `cart` is nonempty/discount is in range/amounts are nonnegative.
3. Equivalence proof: structural induction over `Cart` (or bounded verification in the business
   domain); the State for each branch is combined by join.
4. The kernel checks the proof term/certificate; SMT provides only hints.
5. Repair: if a branch’s total differs, diagnostics provide a counterexample/obligation, and
   external code or specifications are repaired.

This example covers all four dimensions—type precision, path sensitivity, equivalence, and the
acceptance loop—and is a candidate vertical slice for stage 4.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current syntax of RFC-011/010/027 (records, type families,
refinements, proof functions). Propositions involving business-function calls/cross-function
relations belong to 027c; units/dimensions belong to the P7 domain library. Comments mark these
points so that unimplemented syntax is not presented as current syntax. These examples are
acceptance slices and do not define the core; numeric/unit/physics libraries are in P7, while the
core supplies only dependent types and proof terms.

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

# Single-step energy error bound (027c relational proposition)
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

Acceptance points: single-step error bound; extend to an N-step drift bound with
induction/invariants; SMT/interval arithmetic provides only hints, while the kernel checks the
certificate.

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

Acceptance points: with no horizontal external force, `vel.x` is exactly invariant; `g` in the
vertical direction affects only `vel.y`; unit conversion is handled by the P7 domain library;
cross-function equations belong to 027c.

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
`sum_ref` is a reference implementation/high-precision oracle and cannot be treated as a runtime
implementation; Kahan’s bound depends on input conditions (the example shows only the shape).

#### 2.8.4 High-Precision Control: PID with Integral Anti-Windup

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
`dt > 0` is guaranteed by a refinement; proportional/derivative terms do not change the integral
bound; time jitter/overflow requires a separate resource/numeric contract.

| Domain                  | Type/function | Proposition                         | Automation                                   |
| ----------------------- | ------------- | ----------------------------------- | -------------------------------------------- |
| Numerical simulation    | Oscillator    | Single-step energy error bound      | Interval/error analysis; inductive extension |
| Physics                 | Projectile    | Conservation of horizontal momentum | Symbolic simplification; exact equality      |
| High-precision numerics | Kahan         | Relative error bound                | Error analysis; reference implementation     |
| High-precision control  | PID           | Integral bound                      | Interval/linear arithmetic                   |

## 3. Type-System Changes

### 3.1 Integration of Path-Sensitive State

Existing foundations:

- `MonoType::Refined { base, constraint }` expresses refinements.
- `FlowSensitiveGamma` expresses path conditions.
- `record_model` / Σ express dependent record fields.
- `layers/ownership` expresses Move/Dup/borrowing.

Required integration:

1. **Unified reading of State**: elevate the four levels of `check_predicate` (direct eval / Γ / SMT
   / proof function) to “decide a proposition over State”; `Γ`, `Ω`, and `Ρ` are three projections
   of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; preserve the disjunction at branch exits; when
   merging `Ω`, retain common constraints and store differing constraints as a disjunction.
3. **Loop invariants**: the loop’s `I` is provided by a person/tool (a small number, not one per
   line), or inferred from templates; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` enters the State transition; call sites do not repeatedly inline
   the callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction points/protocol
   steps produce obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending adjudication)**:

| Option                      | Rule                                                                                                  | Advantages                                                         | Costs                                                      |
| --------------------------- | ----------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ---------------------------------------------------------- |
| A Strict nominal types      | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` is required                            | Consistent with “two kinds of int are not one kind”; simple proofs | Existing mixed-width code becomes invalid (class D)        |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type and carries an overflow contract | Less breakage; remains provable                                    | Requires a lattice/axioms; result-type rules must be fixed |
| C Preserve current behavior | Fix result type from the left operand + width-insensitive                                             | No changes                                                         | This is the bug in §1.2.1                                  |

**Recommendation**: use A in verification code; provide B as a library for explicit `widen`. The
reason is not the “change surface,” but correctness: the type of `a + b` cannot depend on operand
order; losing width produces silent mistyping.

**Operator types**: each operator’s domain/codomain/overflow/failure behavior goes into axioms
instead of hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: an L4 domain library, not part of the kernel; the type layer supplies
labels/dimension parameters, and the axiom layer supplies group/monoid laws. Two currencies/two
units are not one kind.

### 3.3 Isolation of unknown / any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole. When
  verification code encounters an unknown type, it must report `Unproven`/an error and must not
  continue silently.
- FFI’s `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  modes; perform runtime checks at the boundary.
- If reflection (RFC-033 draft) is implemented, define a separate dynamic boundary; verification
  code disables it by default.
- Principle: **unknown types may exist only at boundaries and must not pass through verification
  code**.

### 3.4 Resource/IO Types (Stage 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprints.
- Linear/affine: a resource with `q=1` cannot be copied; `ref` is a shared resource; `q=0` is
  compile-time erasure.
- Protocols: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extension: frame rule for resource assertions; disjoint resources can be composed in
  parallel.
- Environment axioms: file system/network/DB semantics are an explicit axiom library; proofs are
  relative to axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Stage 4)

- New semantic surface: two-sided relations/proof obligations; the surface uses existing `Type`
  families/refinements/proof functions and adds no keywords.
- Reference implementation: `ref` is an executable function; a theorem asserts `impl ≡ ref`.
- Scope: universal/bounded/property; bounded verification includes a coverage certificate.
- Semantics: State-based relational Hoare/trace equivalence; observational equivalence for pure
  functions, trace equivalence for IO.
- Under the Π/Σ core, proposition=type and proof=term; two-sided equality can be an identity
  type/inductive family; the return type of a proof function is the proposition.
- This is a new language surface, and it has been decided to carry it in sub-RFC-027c (see §9.7).

### 3.6 Boundary Between the Type System and Proof System

- `defeq`/`normalize` are **trusted direct-decision rules** (a trusted normalizer), not producers.
- SMT is an **outside-the-TCB producer** (not trusted by default; it may be promoted after
  verification); `unsat` is only a hint.
- `Bool` proof functions are compatibility-only during migration (interpreter execution is a known
  trust assumption); under Π/Σ, write a proof term whose return type is a proposition and have the
  kernel check it.
- The axiom library is a **trust surface**: it is registered, hashed, and auditable; the more axioms
  there are, the smaller the kernel must remain.
- Do not hide environment axioms inside the compiler; do not write “the compiler believes it is
  correct” into rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as a valid derivation step.” Fields are pruned according to
the rule “implement only when there is a consumer”; do not create empty shells.

| Field     | Purpose                                             | Stage 1                                   | Later                                  |
| --------- | --------------------------------------------------- | ----------------------------------------- | -------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Built-in Bool/Int/Type                    | Resource/unit/quotient type extensions |
| rules     | Rules replayable by the kernel                      | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules     |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom library/environment contracts    |
| libraries | Manifest + hash for axiom/proof libraries           | Empty                                     | User/project libraries                 |
| hash      | Covers sorts/rules/axioms/libraries                 | Required                                  | Cross-module/cache key                 |

**Boundary of sorts**: `Bool`/`Int` provide only the categories of terms/propositions; arithmetic
theories and widening rules belong in `libraries`/`axioms`, not the core.

**Not done**: stage 1 does not implement a complete manifest for `LibraryRef` or consumers of
`sorts`’ `space` classification. Do not implement fields without consumers; register them for a
later stage. This is more honest than creating an empty shell and forgetting it.

**Replaceable signatures**: the same kernel replays under arithmetic/resource/constructivist
signatures; certificates carry `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translated terms/bridging axioms/reproofing); no implicit transfer is
performed.

### 4.2 Certificate and ProofStep

The minimal certificate is:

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
  conclusion: Proposition,
  subst: Substitution,
}
```

Stage 1 rules:

| Rule       | Semantics                                      | Kernel checking                                                                        |
| ---------- | ---------------------------------------------- | -------------------------------------------------------------------------------------- |
| Eval       | Proposition normalizes to true under Γ         | Rerun normalization; do not use the producer’s Boolean value                           |
| Assumption | Proposition is a member of the initial Γ       | Reconcile one by one with the initial Γ; the certificate carries no assumptions (R-02) |
| ModelCheck | Counterexample model falsifies the proposition | Substitute the model and evaluate; only a false evaluation counts as Disproved         |
| DefEq      | Type equality A ≡ B                            | Invoke the trusted normalizer; failure means Unproven                                  |
| AndIntro   | Derive P ∧ Q from P and Q                      | Structurally validate premises and conclusion                                          |

`EvidenceRef` is not implemented in stage 1 (evidence consists of proof functions/axiom
libraries/library proofs). Proof functions take an independent path in stage 1 (§4.6) and do not
masquerade as kernel evidence.

### 4.3 Kernel::check

Input:

```
check(Γ, proof, proposition, signature) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `proof` is a proof term; the `ProofStep` form remains for external
lemmas/axiom libraries (§4.9). The prototype (`src/middle/verification/kernel.rs`) entry point is
`check(&Obligation, &Certificate)`: Γ is supplied through `Obligation`, and the certificate does not
carry Γ.

Checking order (every failed step returns `Unproven`; no panic or ICE):

1. The certificate’s `signature_hash == signature.hash`; reject immediately if it does not match.
2. The certificate’s conclusion `== proposition`; reject if it does not match.
3. `steps.len()` does not exceed the hard replay-step limit; exceeding it yields
   `Unproven{BudgetExceeded}`.
4. Replay each step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the real Γ/evidence;
   - `subst` is applied and is identical to `conclusion`;
   - the proposition in an `Assumption` step is in the real Γ;
   - `Eval`/`DefEq` rerun normalization in the kernel and do not read the producer’s conclusion;
   - `ModelCheck` substitutes and evaluates in the kernel and does not read the producer’s “sat”
     result;
5. The final step’s `conclusion == proposition`.
6. Return `Proved(checked)`; `checked` may be discarded in stage 1 and cached in stage 4.

`check` is a pure function: the same signature, certificate, proposition, and Γ always produce the
same result; it does not read the clock, read files, or call solvers. Budgets constrain only the
producer’s search; kernel replay has an independent step limit.

### 4.4 Counterexample Verification

`SMTResult::Sat { model }` is not sufficient for `Disproved`. The process is:

1. The producer supplies `sat + model`.
2. The kernel substitutes the model’s assignments into the proposition.
3. Normalize and evaluate:
   - `false` ⇒ generate `Disproved(model)` (a counterexample may be attached);
   - `true`/evaluation failure/unbound symbols ⇒ `Unproven` (do not fabricate a counterexample).

This eliminates the class of “translation distortion causing false rejection of valid programs” (the
lesson of historical issue 561). Counterexample verification is a direct kernel decision rule and
does not depend on the producer’s model explanation.

### 4.5 SMT Downgrade

- `unsat` is only a `ProducerHint` (e.g., an SMT-LIB script or unsat core), not `Proved`.
- Before proof-producing adapters are available, arithmetic fragments use the kernel’s direct
  decision rules (structural equivalence, constant folding, βδι reduction) and registered
  proof-library entries. SMT `unsat` must not independently trigger `Proved`.
- `sat` is verified through §4.4; if verification fails, the result is `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; it must not be downgraded to an internal error.

**Behavior change**: programs that currently pass by relying on bare `unsat` will become `Unproven`
(E4023). This is a class D behavior change and requires user adjudication, regeneration of the
baseline in the same commit, and item-by-item classification of the corpus. This is the cost of
trustworthiness, not a defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted and return `Bool`; they are not
proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is only **migration
compatibility**:

- Legacy code/migration period: `Bool` proof functions are registered as known trust assumptions
  (interpreter/IR/code generation are in the trust surface) and are explicitly stated in the
  RFC/documentation.
- New code: a proof function returns a proposition (rather than `Bool`), and the kernel checks the
  proof term; the interpreter is not in the trust base.
- Migration interface: a `Bool` function can be bridged at the boundary into a proof term with
  `decide`/reflection, but the bridge itself must be audited.
- Do not provide a silent path where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in a library’s `libraries` manifest and carry a content hash;
  certificates reference `(LibraryId, AxiomId)`.
- Built-in libraries (Int linear arithmetic, units, protocols) are ordinary `LibraryRef`s; do not
  hardcode trust roots.
- Environment axioms (file system/network/DB) are explicit “contracts with the world”; proofs are
  relative to contracts; runtime monitoring/contract tests provide a fallback.
- More axioms mean a larger trust surface; keep the kernel small and split, audit, and replace axiom
  libraries by domain.

### 4.8 Trust-Base Inventory

Stage 1 trust base:

| Item                              | Trust status                   | Explanation                                                                                                              |
| --------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                       |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel’s direct decision rules                                                                               |
| Construction of Γ/State           | Trusted                        | Comes from type checking; boundary injection must be audited                                                             |
| Proof-function interpreter        | **Known trust assumption**     | Removed in stage 2                                                                                                       |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; it may be promoted after its implementation/translation/assumptions are verified/audited |
| Backend/runtime                   | Outside the proof scope        | System-level translation validation is a separate design                                                                 |

Audit requirement: every `Proved` path must trace back to `check`; finding any bypass of the form
`SMTResult::Unsat => Ok(())` is a failure; proof-function trust assumptions must be explicitly
registered in documentation/code comments.

**Trust is relative**: being **outside the TCB** does not mean “unreliable.” A producer can be
promoted to trusted if its implementation, its translation from program obligations to its logic,
and its assumptions are verified/audited and included in the TCB. The default is not to promote it
because the cost of verifying Z3 + translation + assumptions about
quantifiers/floats/arrays/nonlinearity is much greater than checking certificates. This is a
tradeoff in TCB size, not a denial of SMT’s strength. Code authors/generators, specification
authors, and producers make three different claims: code versus specification, specification versus
intent, and producer versus certificate; the kernel is responsible only for the last category. Code
authors/generators are the primary source of bugs, specification authors are the source of intent
drift, and producers are the source of automated errors; these are blocked respectively by
verification, human confirmation, and kernel certificates. Saying a producer is `outside the TCB`
does not mean symbolic reasoning itself is untrustworthy—if its implementation, translation, and
assumptions are verified, it can enter the TCB; the default is a cost tradeoff.

### 4.9 Kernel Shape Under Π/Σ

Complete Π/Σ changes the shape of the kernel: it is no longer merely a “step replayer,” but a
**dependent type checker**.

- Proposition = type; proof = term; `Kernel::check(Γ, term, type, signature)` performs type checking
  (the parameter order follows RFC-011c §5.8).
- `LogicSignature` remains the **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, environment contracts; it is not the entire type theory.
- `Certificate`/`ProofStep` are **transitional forms**: used to replay external lemma/axiom-library
  steps; proofs internal to Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic: encode propositions and proofs with dependent types, or use an
  independent judgment + proof term; the kernel checks either form.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; make `Refined` the predicate/refinement layer;
  reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

It has been decided: **do not add keywords**. Specifications use only existing constructs; see §5.1a
for three rules, two general conventions, and review gates.

### 5.1a Intuition and Rule Budget

**Intuition = rule compression + predictable composition + explainable errors.** It is not “looking
like natural language” or “writing less”; after learning a few rules, users should be able to
predict combinations they have not seen.

The basic specification surface has only three rules and two general conventions:

| Category     | Content                                                                                                                                                                                                | Form                                                                                                 |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family, whose body is a type expression; records and propositions are both type expressions, and `Type` unifies the two | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function whose return type is a proposition                                                                                                                                               | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = parameter type; postcondition = return type                                                                                                                                             | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Capitalized types, lowercase functions (the mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                               | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept, one form; retain only the canonical form. Mark synonyms/aliases as `legacy`; delete unnecessary ones directly in the implementation rather than retaining indefinite compatibility        | The concrete list is determined by the P0.7 matrix in §10.2c                                         |

“Necessary” includes only: published contracts/ABIs, existing-corpus migration, and external
toolchains; delete everything else directly. Deletions are recorded as class D/breaking changes, and
the baseline is regenerated in the same commit.

There is otherwise no specification-specific syntax: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see §9.8 D12); loop invariants use
refinement variables; a proof is a function, not a separate proof language.

**Advanced rules are isolated** (business-specification authors do not need to remember them):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading; the compiler infers it, and the basic specification does
  not require it to be written by hand.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule was added? Which old rule was removed? Adding without removing = rejection.
2. Is it merely a local desugaring of an existing rule? Introducing new semantics = not a syntax
   optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After a new user learns one page of rules + three examples, can they write a fourth domain? After
   being given 3–5 in-context examples, what is the AI’s syntax/semantics pass rate?
5. Can the error message state the violated general rule + minimal counterexample + remedy in one
   sentence?

**Known costs**:

- Every named specification takes two lines: proposition type + proof function; tool support
  (snippets/formatters) can hide the boilerplate, but the syntax does not change.
- The body of `Type = { ... }` is a record or a proposition depending on its contents
  (fields/expressions); these are two forms of a type expression, not two rules. A canonical format
  aids readability.
- Refinement parameters repeat value names (`PositiveFloat(dt)`); this is the general rule
  “refinement = type family applied to a value,” not a special case. Library aliases/diagnostics can
  reduce the burden.

**Metrics**: time to write a specification for the first time, accuracy in predicting a fourth
domain, number of help queries, error rate; AI syntax/semantics pass rate, tokens, and number of
repair rounds. Do not use “looks good” as an acceptance criterion.

### 5.2 Equivalence Kinds and Scope

| Kind                      | Specification                            | Automation                         |
| ------------------------- | ---------------------------------------- | ---------------------------------- |
| Observational equivalence | Same input and output for pure functions | Symbolic execution/SMT/induction   |
| Trace equivalence         | Same/refined IO interaction sequences    | Session logic/coinduction; stage 6 |
| Refinement                | impl behavior ⊆ spec behavior            | Relational Hoare; stage 4          |
| Translation validation    | source ≡ IR ≡ machine                    | Compiler backend; system level     |

Choose one of three scopes: universal / bounded (business domain) / property. Stage 4 starts with
**pure functions + bounded/structural induction**; universal equivalence is added after induction
templates mature.

### 5.3 Business Templates

| Business area         | Specification                                                        | Type-system hook                                      |
| --------------------- | -------------------------------------------------------------------- | ----------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`              | Permutation-group actions/quotient types; Money units |
| Discounts/pricing     | `discount` is monotone and nonnegative; total invariant is unchanged | Refinements/intervals; units                          |
| Inventory             | Inventory ≥ 0; deductions do not exceed the available amount         | Refinements/boundaries; DB transaction protocols      |
| Reconciliation        | Sum of line items = summary total; order-independent                 | Permutation invariants; Σ records                     |
| Permissions/protocols | Operation sequence conforms to the protocol                          | Resource/protocol types (stage 6)                     |

### 5.4 Specification Cost

- A top-level specification cannot be omitted: a reference implementation, pre/post, or properties;
  external parties may draft it, but a person confirms it.
- Do not annotate every line of code; add only a small number of annotations at **loop
  invariants/call contracts/resource protocols**.
- Specification line count, automatic-proof ratio, and verification time are product metrics.
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logical formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specification can serve two goals:

1. Business equivalence: `impl ≡ ref`.
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement makes the backend trusted; translation validation moves the
backend out of the trust base (by validating each compilation step rather than proving all of LLVM).
This is the second use of L2 and a prerequisite for system-level design.

## 6. IO and Resources (Stage 6)

### 6.1 Resource Types

IO is not “flattening interaction into a value.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` is not merely “returns String”; it declares the resource state, the next protocol
step, and the payload’s domain. A value is only a projection of one protocol step.

### 6.2 Resource Hoare

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources can be composed
```

- Linear/affine: `File` is `q=1`; it cannot be copied; `ref` is a shared resource.
- Protocols: `use-after-close`, `double-close`, and `read-after-close` are type errors.
- Σ/records: dependent fields/resource witnesses are erased according to RFC-027 §14.

### 6.3 Environment Axioms and Monitoring

- File system/network/DB semantics are not in the kernel; they are registered as axioms in
  `libraries`.
- A proof conclusion is “if the environment obeys the contract, the program trace satisfies the
  specification.”
- Environment assumptions that cannot be proved use runtime monitoring/contract tests as a fallback;
  proof and monitoring complement each other.
- Do not hide axioms in the compiler; every environment contract is hashed, replaceable, and
  auditable.

### 6.4 Concurrency

- `spawn`/`ref` require session types/dependent rely-guarantee/separation-logic extensions.
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; do them last
  in stage 6.
- Start with sequential execution, a single resource, and finite state; then add multi-resource
  frame rules; finally add concurrency.

§7 has been deleted (no LLM/external generator framework is introduced); its numbering is retained
to avoid reference drift across documents.

## 8. Compiler Architecture and Stages

### 8.1 New Stages

RFC-039’s stage table is exhaustively enumerable. This design needs:

| Stage                   | Purpose                                                                         | Ownership           |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates in the kernel; produce Proved/Disproved/Unproven            | L2 semantics        |
| ProofExecution          | Execute proof functions (stage 1); merge into the kernel in stage 2             | L1/L2 orchestration |

Whether to add a `Stage` variant depends on the topology and obligation ledger of
`Stage::ALL`/`ProgramKind::stages()`; manual wiring is forbidden (RFC-039 §stage contracts). Stage 1
may place certificate checking after TypeCheck and before ProofExecution; stage 2 makes it an
enumerated stage.

### 8.2 Obligation Ledger

- Register whether certificates/obligations are cross-stage products or in-tree facts by surveying
  `TypeCheckResult` fields.
- New fields must be synchronized with `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table; otherwise `check-obligations.py` fails.
- Stage 1 does not put certificates in `TypeCheckResult` (there is no cross-stage consumer);
  certificate checking is completed within the sema tree to avoid obligation-ledger bloat.
- Stage 4’s caching/cross-module export is then registered as an obligation.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps.
- “Why does this branch not pass?” is navigable.
- Do not display tactic state.
- Diagnostics have the same source as E4018/E4023; do not create a separate system.
  Diagnostics/obligations/proof status are compiler UX, not an LLM/external generator framework. CI
  accepts them by sha, and failures cannot be merged.

### 8.4 Caching and Incremental Processing

- Cache certificates by `signature_hash` + proposition + Γ hash.
- Do this in stage 4; stage 1 only guarantees kernel checking and does no caching.
- Cache invalidation must be conspicuous; “roughly compatible” is forbidden.

## 9. RFC Revision Package

### 9.1 Principle: Primarily Modify, Secondarily Add

- If a correction can be made in place within an existing RFC, modify that RFC.
- Add an RFC only for a “new language surface/new semantic object.”
- Prefer **sub-RFCs** (027c/011c) rather than opening a new top-level RFC.
- An RFC revision must provide its basis, counterexamples, and status; it may not use SPEC as its
  basis (RFCs are upstream of SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Downgrade, Proof Functions

| Provision                            | Current state                                                 | Revision                                                                                                                                                   |
| ------------------------------------ | ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check` input             | Three arguments (signature, certificate, proposition)         | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` references only Γ variables                                                         |
| §4.2 `ProofStep.context`             | Certificate carries Γ, without reconciling it with the real Γ | Remove the field; `GammaVar` must match an initial Γ entry; the certificate supplies no assumptions                                                        |
| §4.1 `CheckVerdict`                  | Risk of coexistence with current `ProofResult`                | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; a single failure-side algebra                                               |
| §8.1 prohibition of `Unsat ⇒ Proved` | Already written                                               | Preserve it; acceptance is covered by §8.7                                                                                                                 |
| §8.3 proof-producing adapter         | Design                                                        | Implement in stage 2; in stage 1, `unsat` is only a `ProducerHint`, and a missing certificate yields Unproven (approved B)                                 |
| §4.3 proof functions                 | One kind of proof term                                        | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is migration compatibility only, with the trust assumption explicitly registered |
| §8.4 budget/replay                   | Design                                                        | A hard kernel replay-step limit independent of the producer budget; exceeding it yields Unproven                                                           |
| §4.1 `SortSpace`                     | Binary Proof/Data                                             | Three-valued Data/Proof/TypeLevel + space templates; unresolved cases produce an error                                                                     |
| §13/§14 erasure/Σ                    | Certificate/q=0/witness; per-family space                     | proof term/TypeLevel erasure; space template + TypeLevel field                                                                                             |

**Itemized list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved B, and the RFC-027 body has been updated according to the list; code
fixes belong to P2 (P2-05) and the parallel track D.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Provision              | Current state                                                               | Revision                                                                                                                                                                                         |
| ---------------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Numeric width          | `Int(w)` exists, but arithmetic/dispatch is width-insensitive               | The core recognizes only the `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules come from the numeric library signature/axioms; verification code widens explicitly by default |
| Implicit conversion    | Assignment sites allow Int→Float; mixed arithmetic widens to Float(64)      | Verification code forbids implicit conversions; use explicit `widen`/`to_float`; narrowing requires checking                                                                                     |
| Operator types         | Whitelist fast path + interface table                                       | Operator domain/codomain/overflow go into axioms; the type checker uses axioms rather than hardcoding a widening table                                                                           |
| Path join              | `FlowSensitiveGamma` has no join                                            | RFC-027 §12 adds join/disjunctive refinements, or the path-split criterion                                                                                                                       |
| Unknown types          | `TypeRef("?")` fallback                                                     | Unknown types produce an error/Unproven in verification code; boundaries (FFI/reflection) have defined contracts                                                                                 |
| Exhaustive obligations | Obligations are selectively generated by syntactic position and known value | RFC-027 §3.4: shapes that cannot be handled report `Unproven`; skipping is forbidden                                                                                                             |
| SMT translation        | `/` and `%` are translated to SMT-LIB `div` and `mod`                       | RFC-027 §8.3: preserve each operator’s semantics; do not translate inconsistent operators                                                                                                        |
| Units/quotient types   | None                                                                        | An L4 domain library, not part of the RFC-011 core; the type layer supplies labels/dimension parameters                                                                                          |

**Note**: choosing numeric policy A or B (strict nominal types vs. an explicit widening lattice) is
a class D decision and requires user adjudication; first produce red-state data with a type-leak
audit.

The coordinated design of the width lattice and conversions is in the
[B1 design draft](./numeric-widths.md), with pending decisions concentrated in its §16.

### 9.4 RFC-039: Stages, Obligations, Architecture

| Provision              | Current state                      | Revision                                                                                                                                                    |
| ---------------------- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage table            | 12 stages; no certificate checking | Add candidates for `VerificationElaboration`/`CertificateCheck`; or explicitly locate certificate checking within TypeCheck                                 |
| Obligation ledger      | Survey of `TypeCheckResult` fields | If certificates/obligations cross stages, register them in `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep them in-tree in stage 1 where possible |
| LSP capability routing | Existing semantic index            | Add a read surface for obligations/counterexamples/failed certificate steps; use registration-consumption tests                                             |
| ProgramKind/Stage::ALL | Exhaustive enumeration             | New stages must add variants and update topology/skip reasons; manual wiring is forbidden                                                                   |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Provision       | Current state                          | Revision                                                                            |
| --------------- | -------------------------------------- | ----------------------------------------------------------------------------------- |
| Ownership model | Move/Dup/borrow tokens, SMT back edges | Add resource logic/protocol types (stage 6); ownership becomes a resource predicate |
| IO/FFI          | No resource protocol                   | Handles/protocols/environment axioms; `unsafe` boundary contracts                   |
| Concurrency     | High-level spawn/ref semantics         | Session types/dependent rely-guarantee; do this last in stage 6                     |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add adversarial certificate/kernel tests, mutation testing, and test forms for coverage
  certificates to the testing specification.
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses `UnprovenReason::BeyondKernel` wording and adds no code-table entry.
- If a new code is needed, synchronize `locales/zh.json`/`locales/en.json` and the generator; this
  is not done in this design phase.

### 9.7 Sub-RFC-027c: L2 Relational Specifications

**Why it is needed**: L2 needs a new **semantic object** (inter-program relations/proof
obligations), but **does not need new keywords**; the surface uses existing `Type`
families/refinements/proof functions and is not inserted into RFC-027’s “compile-time predicates”
body; the sub-RFC preserves 027’s stable contract.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords).
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation).
- Universal vs. bounded vs. property.
- Interfaces with State/Hoare/certificate kernel.
- Relationship to translation validation/backend (interfaces only; no backend implementation).

**Decision**: the user selected B (modification + sub-RFC-027c). **Alternative A** (adding a chapter
to RFC-027) was discussed and rejected.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                                             | Options                                                                               | Recommendation                                                                                                              | User adjudication required?               |
| --- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| D1  | Should `Kernel::check` accept Γ?                                     | Accept/reject                                                                         | Accept                                                                                                                      | Yes (RFC semantic revision)               |
| D2  | Numeric width policy (P1/numeric library)                            | A Strict nominal/B Explicit lattice/C Current behavior                                | A (verification code) + B library; the core provides only type constructors; see the [B1 design draft](./numeric-widths.md) | Yes (B1 §16 pending; does not block A-01) |
| D3  | Path join                                                            | Disjunctive join/path split                                                           | Disjunctive join by default, path split as fallback                                                                         | Yes (design choice)                       |
| D4  | Proof-function trust in stage 1                                      | Bool execution/must use proof term                                                    | Migration-period Bool compatibility + explicit registration; new code uses proof terms                                      | Yes (trust assumption)                    |
| D5  | L2 carrier                                                           | 027c/merge into 027                                                                   | **Decided: B (027c)**                                                                                                       | Decided                                   |
| D6  | Top-level specification form                                         | Two-sided equality/parameter + return refinement/both                                 | Start with two-sided equality + postcondition refinement                                                                    | Yes (semantic choice)                     |
| D7  | SMT downgrade                                                        | Immediate downgrade/wait for adapter                                                  | Measure first (P2-09), then downgrade                                                                                       | Yes (class D)                             |
| D8  | Cross-stage certificates/caching                                     | Stage 1 in-tree/directly cross-stage                                                  | Stage 1 in-tree, stage 4 caching                                                                                            | No (engineering)                          |
| D9  | Π/Σ core carrier                                                     | 011c/040/merge into 011                                                               | **Decided: A (011c)**                                                                                                       | Decided                                   |
| D10 | Order of Π/Σ core and verification layer                             | Core first/parallel prototype/migrate later                                           | **Decided: parallel (A/B/C)**                                                                                               | Decided                                   |
| D11 | SMT trust strategy                                                   | Small kernel + certificates/verified solver + translation/hybrid                      | A small kernel + certificates (default); B/C later                                                                          | Yes (TCB tradeoff)                        |
| D12 | Add keywords to the specification surface?                           | Add theorem/requires/ensures/Prop/by/use only existing constructs                     | **Decided: no new keywords** (Type families/refinements/proof functions)                                                    | Decided                                   |
| D13 | Semantics of integer `/` and `%` with negative operands              | Both truncate toward zero/both floor/preserve current behavior and specify it in SPEC | Preserve current behavior and specify it in SPEC; the verification layer rewrites and translates each semantics explicitly  | Yes (not specified in SPEC)               |
| D14 | Diagnostic code for the termination well-foundedness hard obligation | Reuse E4021/general `Unproven` code/new code                                          | Reuse E4021                                                                                                                 | Yes (implementation round)                |
| D15 | Whether to retain RFC-027 §11 automatic dispatch                     | Retain as a design goal/remove and unify under §3.4                                   | Remove automatic dispatch; runtime checking is the responsibility of explicit constructs                                    | Yes (class F)                             |

**Boundary of D2**: the Π/Σ core treats only `Int(w)`/`Float(w)` as distinct type constructors and
provides reducible `Nat`/`Int` and `add`/`mul` terms to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules come from the numeric library’s `LibraryRef`/axioms;
the core does not implement an arithmetic decision procedure. D2 belongs to P1 type precision and
does not block A-01.

### 9.9 Sub-RFC-011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011’s existing “generics/value
dependence” body; merging them would make 011 less readable/reviewable.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, and erasure.
- Migration interfaces with `MonoType`/HM/monomorphization; activation of `DepFn`; reuse of Σ
  records.
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                          | Assessment                                                                                            |
| ------ | --------------------------------- | ----------------------------------------------------------------------------------------------------- |
| A      | Revise RFC-011 + add sub-RFC-011c | Recommended; same logic as 027c; 011 retains generics/value dependence, and 011c carries the Π/Σ core |
| B      | New top-level RFC-040             | Clean but creates another top-level RFC and overlaps 011’s authority                                  |
| C      | Merge everything into RFC-011     | Overloads 011 and makes review difficult                                                              |

**Decision**: A (011c). Same logic as 027c: 011 retains the generics/value-dependence body, and 011c
carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: one declarative sentence per item; check when complete; IDs are used for commits/issues;
design rationale is in §1–§9, and stage details are in §10.1–§10.10. Completion = deliverable +
corresponding tests/documentation + passing gates; acceptance details are not repeated here.
Progress: 28/76 (P0-00 through P0-03, A-01 through A-10, B-01 through B-05, C-01 through C-04, D-01,
D-02, M1, M2, and M3 are complete).

#### P0 Contract and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The tradeoff boundaries for D1–D12 appear in §9.8.

#### A Π/Σ Core (P0.5/P0.6)

- [x] A-01 Define the core Term/Type/Context/Proof representations.
- [x] A-02 Implement Π/Σ/universes/cumulativity checking.
- [x] A-03 Implement defeq (βδι/η/recursive functions).
- [x] A-04 Implement bidirectional elaboration/metavariables/implicit arguments.
- [x] A-05 Connect the `DepFn`/`MonoType`/HM migration interface.
- [x] A-06 Build the Π/Σ core test suite and corpus.
- [x] A-07 Implement inductive families/recursive functions/pattern matching.
- [x] A-08 Implement proof terms/`space`/erasure.
- [x] A-09 Move termination/positivity/universe checking into the kernel.
- [x] A-10 Run adversarial/mutation tests.
- [ ] A-11 Connect the core to production: elaborate a source-level subset into the core and return
      to IR; determine the production roles of the `src/middle/dep_core`, `dep_bridge`, and
      `verification` prototype modules according to the 01-architecture responsibility table.
- [ ] A-12 Decide and implement the core integer representation (RFC-011c Q13).
- [ ] A-13 Migrate and remove the legacy path (RFC-011c §5.10).

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [x] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [x] B-02 Implement record patterns and exhaustiveness.
- [x] B-03 Absorb GATs/conditional types/type families/Σ into 011c.
- [x] B-04 Delete unnecessary legacy aliases.
  - The remaining C5/C7/C8/C11 are semantic migrations rather than aliases; tracked in #632;
    functionality takes priority, with staged migration.
- [x] B-05 Establish the canonical format and example corpus.

#### Milestone M3

- [x] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [x] C-01 Run an obligation-generation/kernel-skeleton prototype on the existing subset.
  - The prototype is in `src/middle/verification/`: specification → obligation → producer candidate
    → kernel checking → three-valued verdict; proof-term checking reuses `dep_core::Kernel` and does
    not connect to the production decision path.
- [x] C-02 Validate specifications under the three rules in the prototype.
  - The three rules are validated as core-term shapes (record/type family, proposition-typed proof
    function, precondition/postcondition as parameter/return types); elaboration from surface syntax
    to core terms belongs to P1/P2, and the prototype does not pretend to be connected.
- [x] C-03 Establish red-state type-leak test cases.
  - Four leak classes (width/join/unknown/proof trust) are permanently registered in
    `tests/integration/type_leak_audit.rs` at the manual tier; red-state data supports class D
    adjudication and P1/P2 fixes, and the default suite is unaffected.
  - The numeric policy (§9.3) and unknown boundary (§3.3) are class D decision points; this item
    supplies decision data only and does not change the production decision path.
- [x] C-04 Establish a diagnostic/proof-status interface prototype.
  - `ProofState`/`ObligationView` reuse E4023/E4018 and add no diagnostic codes; failed diagnostics
    include the proposition, reason, and location.

#### D Exhaustive Obligations (Current Pipeline, Parallel)

The track letter is unrelated to error classes. This track changes only obligation generation and
decision-making in the current pipeline and does not depend on the Π/Σ core.

- [x] D-01 Establish red-state test cases for lost obligations.
  - The six shapes in §1.2.6 and the translation infidelity in §1.2.7 are registered in
    `tests/integration/type_leak_audit.rs`; unfixed shapes remain at the manual tier and move to the
    default channel after turning green; this item supplies criteria only and does not change the
    production decision path.
- [x] D-02 Generate obligations at every expression position; report `Unproven` for shapes that
      cannot be handled, never skip them.
  - A unified expression walk covers control flow and compound expressions; unformulable arguments
    report E2031, and syntactic-position auditing has moved into the default channel.
- [ ] D-03 Do not skip obligations with unknown values or multiple free variables: report `Unproven`
      when they cannot be decided.
- [ ] D-04 Refined-variable self-loop: re-verify a variable’s own type constraints after assignment.
- [ ] D-05 Verify loop invariants as a whole at the exit (back edge, `break`); do not assume the
      invariant inside the loop body.
- [ ] D-06 Make termination obligations fail-closed: explicitly decide measures on `while true`;
      both well-foundedness and decrease must be `Proved`, and measures are decided per path.
  - The well-foundedness hard obligation is a user-visible behavior change (class D/F) and requires
    user adjudication before implementation; `explicit_termination_measure.yx` is rewritten
    accordingly.
- [ ] D-07 Run fidelity dual tests for every SMT operator translation; do not translate an operator
      whose semantics are not preserved.
- [ ] D-08 Regenerate corpus/IR baselines and register behavior changes by semantic-correction
      category.

#### P1 Type Precision

- [ ] P1-01 Fix numeric width and operator result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path-join/disjunctive joins.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type test cases and convert them from red to green.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interface.
- [ ] P2-02 Connect proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Connect LogicSignature axioms/libraries.
- [ ] P2-04 Connect Γ/Assumption/ModelCheck.
- [ ] P2-05 Downgrade SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forged/tampered/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.
- [ ] P2-08 Proof-producing adapter: register rules such as `linarith` in the signature and expand
      `unsat` into replayable steps.
- [ ] P2-09 Measure the impact of the SMT downgrade: list obligations in the current corpus that
      pass only through SMT implication (D7’s “measure first”).

#### P3 Path State

- [ ] P3-01 Connect the three State projections.
- [ ] P3-02 Add branch join/disjunction.
- [ ] P3-03 Connect loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classified corpus tests.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface (including quantified and bound-variable
      forms in predicate bodies, the implementation status of RFC-027 “syntax”).
- [ ] P4-02 Write reference/optimized implementations.
- [ ] P4-03 Check pure functions/bounded verification/structural induction.
- [ ] P4-04 Pass one business-equivalence theorem.
- [ ] P4-05 Measure specification line count/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice runs on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare/frame rules.
- [ ] P6-03 Establish environment axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource → multi-resource → concurrency.
- [ ] P6-05 Establish rejection cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a system-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build the canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof status.
- [ ] X-03 Build an example corpus and toolchain examples.
- [ ] X-04 Connect CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review the rule budget after every stage.

### 10.1 Stage Summary

| Stage                                           | Tasks                                                                                                                                                                                            | Dependencies  | Acceptance                                                                                                                                    | Risk                 |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| P0 Contract and Measurement                     | Finalize this document; type-leak audit red-state cases; RFC-027c/011c revision drafts                                                                                                           | —             | Decision table D1–D15 has conclusions; audit has a failure list/classification                                                                | Decision delays      |
| P0.5 Π/Σ Core Skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interface                                                                                                              | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus migration classification                                              | Largest work unit    |
| P0.6 Inductive Families/Proof Terms/Termination | Inductive families/recursive functions/proof terms/termination/positivity/erasure                                                                                                                | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                            | Research-grade       |
| P0.8 Exhaustive Obligations (parallel track D)  | Current-pipeline fail-closed: obligation position, unknown values, multiple free variables, self-loop, loop exit verification conditions, termination hard obligations, SMT translation fidelity | —             | Red-state cases turn green; no regressions in valid programs (or item-by-item class D adjudication); baseline regenerated in the same commit  | Destructive          |
| P1 Type Precision (on the Π/Σ core)             | Numeric width/implicit conversion/path join/unknown; red → green; baseline                                                                                                                       | P0.5, D2/D3   | Red-state cases turn green; no regressions in valid programs (or item-by-item class D adjudication); numeric widths follow the library policy | Destructive          |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom libraries; SMT downgrade; adversarial tests                                                     | P0.5/P0.6, P1 | Proof terms type-check; forged/unregistered axioms are rejected; no bypass to Proved                                                          | Larger trust surface |
| P3 Path State                                   | State/join; branch disjunction; loop-invariant interface; connection to P1/P2                                                                                                                    | P1, P2        | Refinements survive after `if`; loop invariants are checkable; corpus has zero drift or classification                                        | State explosion      |
| P4 L2 Slice                                     | Type families/refinements/proof functions; ref/opt; pure functions + bounded/structural induction; certificate kernel; metrics                                                                   | P2, P3        | One business-equivalence theorem passes; specification line count/automatic-proof rate/verification time are measured                         | Specification cost   |
| P6 IO/Resources                                 | Resource types/protocols/frames/environment axioms; sequential single-resource → multi-resource → concurrency                                                                                    | P2, P3        | Type errors such as use-after-close; environment contracts are auditable                                                                      | Concurrency hardest  |
| P7 Domain Libraries                             | Business (Money/permutations)/system (resources)/simulation (tensors/units/conservation)                                                                                                         | P4, P6        | One vertical slice per domain; metrics measured                                                                                               | Scope creep          |

### 10.1a Parallel Tracks (Decided)

D10 selects parallel execution. The tracks are as follows (track D was added after the 2026-12-12
lost-obligation audit):

| Track                                                         | Contents                                                                                                                                                             | Start–end | Merge point                                    |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | ---------------------------------------------- |
| A Π/Σ Core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                                                                                       | P0 →      | M2 core MVP                                    |
| B Specification–Implementation Reconciliation/Basic Usability | Generic constraints/record patterns usable; absorb GATs/conditionals/type families/Σ                                                                                 | P0 →      | M1 boundaries; M3 basic usability              |
| C Verification-Layer Prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype on the existing subset                                                                           | P0 →      | Move to core after M2/M3; M4 L2 slice          |
| D Exhaustive Obligations                                      | Current-pipeline fail-closed: exhaustive obligation generation, self-loop, loop exit verification conditions, termination hard obligations, SMT translation fidelity | P0 →      | Independent of A/B/C and may land before P1/P2 |

Merge points:

- M1: The tradeoff boundaries for D1–D12 appear in §9.8; D2 belongs to the P1 numeric-library
  strategy.
- M2: The Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and track C moves to the core.
- M3: Basic usability (generic constraints/record patterns) passes; A/B are aligned.
- M4: The kernel + L2 slice runs on the core.
- Track D has no milestone: each item is merged directly into the current pipeline, and categories 5
  and 6 in `tests/integration/type_leak_audit.rs` turn green accordingly.

Tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring a
“spec-only feature” into a merge.

P5 has been deleted (no LLM/external generator framework is introduced); the P6/P7 numbering is
retained.

### 10.2 P0: Contract and Measurement

Deliverables:

- This document (design outline) finalized.
- RFC-027 revision list (Γ argument, SMT landing criteria, proof-function trust).
- RFC-011/010/SPEC revision drafts (numeric/path/unknown).
- RFC-011c draft (Π/Σ core).
- RFC-039 stage/obligation revision draft.
- Conclusions for decision table D1–D12.

Not done: production-code changes; only temporary patches/measurements in the scratch batch tree.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ type representation and checking; activate `DepFn`; `MonoType`/HM migration interface.
2. Universes/cumulativity/`space`/proof irrelevance.
3. Definitional equality (βδι/η/recursive functions); normalization/convertibility.
4. Elaboration: bidirectional checking/metavariables/implicit arguments/error messages.
5. Tests: dependent functions/pairs, universes, defeq; classify existing-corpus migration.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; no existing-corpus breakage (or item-by-item adjudication).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursive functions/pattern matching (Vec/Eq/Fin/List).
2. Proof terms / `space` / proof irrelevance / erasure.
3. Move termination/positivity/universe checking into the kernel.
4. Interface with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursive functions work end to end; proof terms are checked;
termination/positivity/erasure criteria are defined; adversarial tests.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every feature in the type-system spec × specification section × implementation
   location × test × target stage.
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps.
3. Record patterns: parser/checker/exhaustiveness; build from zero to usable.
4. GATs/conditional types/type families/Σ: absorb into 011c; explicitly defer/delete what cannot be
   absorbed.
5. Rules: 011c adds no spec-only features; every feature has an implementation/acceptance plan.
6. Canonical/legacy/deletion: choose a canonical form for every synonym/alias; delete unnecessary
   legacy forms directly; record deletions as class D.

Acceptance: the matrix is complete; generic constraints/record patterns pass end to end;
GATs/conditional types/type families/Σ have a destination; there are no spec-only features.

### 10.2d P0.8: Exhaustive Obligations (Parallel Track D)

Before the kernel lands, the current pipeline must report an error for every obligation it cannot
handle. This track changes only obligation generation and decision-making in the current pipeline
and does not depend on the Π/Σ core.

Tasks:

1. Generate obligations at every expression position; report `Unproven` for shapes that cannot be
   handled.
2. Do not skip obligations with unknown values or multiple free variables.
3. Refined-variable self-loop: re-verify after assignment.
4. Verify loop invariants as a whole at the exit (back edge, `break`); do not assume the invariant
   inside the loop body.
5. Make termination obligations fail-closed: explicitly decide measures on `while true`; both
   well-foundedness and decrease must be `Proved`, and measures are decided per path.
6. Run fidelity dual tests for every SMT operator translation; do not translate an operator whose
   semantics are not preserved.
7. Regenerate corpus and IR baselines and register behavior changes by semantic-correction category.

Acceptance: categories 2, 5, and 6 in `type_leak_audit.rs` turn green without changing assertions;
control programs still report their original diagnostic codes; programs that previously conformed to
the specification have zero regressions (classify corpus items that passed only because obligations
were skipped; class A fixes the implementation, while class D/F requires adjudication first); after
the termination hard obligation is adjudicated by the user, `explicit_termination_measure.yx` is
rewritten as a positive example with a lower-bound refinement, and negative examples are added.

### 10.3 P1: Type Precision (on the Π/Σ Core)

The implementation locations for numeric width and implicit conversion follow the
[B1 design draft](./numeric-widths.md); the core treats only `Int(w)`/`Float(w)` as distinct type
constructors (§9.8’s D2 boundary) and does not implement an arithmetic decision procedure.

Tasks:

1. Numeric width: both orders of `Int32+Int64`, `Int32*Int32`, `Mod`, `Float32+Float64`, and
   `Int+Float`; convert from red to green.
2. Implicit conversion: assignment-site Int→Float; explicit `widen`/`narrow`.
3. Path join: `y >= 0` after `y = if x > 0 { x } else { -x }`; disjunctive join or path split.
4. Unknown: `TypeRef("?")` produces an error/Unproven in verification code; FFI contracts.
5. Nominal types: reject mixing `UserId`/`OrderId` and `Int`/`Count`.

Acceptance: every red-state test case converts from red to green; valid programs have zero
regressions (item-by-item class D adjudication); corpus/IR baselines are regenerated in the same
commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. The kernel is a dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure.
2. `LogicSignature` is the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environment contracts).
3. `Certificate`/`ProofStep` remain transitional forms for external lemmas.
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel.
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/over-budget; removal of the kernel must cause failure.

6. Proof-producing adapter (P2-08) and measurement of the SMT-downgrade impact (P2-09).

Acceptance: proof terms type-check; forged/unregistered axioms are rejected; there is no bypass to
`Proved`; SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 are updated; class D behavior
changes are adjudicated.

### 10.5 P3: Path State

Tasks:

1. Unified reading of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`.
2. `FlowSensitiveGamma::join`; branch disjunction; kill/barrier rules.
3. Loop-invariant interface (provided by a person/tool; the compiler does not guess).
4. Connection to Σ/resource assertions.
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements survive a join; obligation generation is exhaustive and reports `Unproven`
for shapes that cannot be handled; loop invariants are checkable; unknown is not treated as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimum specification surface (Type families/refinements/proof functions; no new keywords),
   including quantified and bound-variable forms in predicate bodies.
2. Reference implementation + optimized implementation + theorem.
3. Checker for pure functions/bounded verification/structural induction.
4. Proof-term/certificate kernel checking.
5. Metrics: specification line count/automatic-proof ratio/verification time.

Acceptance: one business-equivalence theorem passes; failures produce counterexample/obligation
diagnostics; there is no silent acceptance.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine resources.
2. Resource Hoare/frame rules.
3. Environment axiom libraries/runtime monitoring.
4. Sequential single-resource → multi-resource → concurrency.

Acceptance: use-after-close/double-close/protocol-order violations are rejected by types/proofs;
environment contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation.
- System: resources/protocols/FFI contracts/concurrency.
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Build only one vertical slice per domain; do not use “the complete domain library” as stage
acceptance.

### 10.10 Do Not Do This Now

- Lean’s mathematical library/tactic ecosystem/full mathlib (this is not a general theorem prover).
- Complete IO/concurrency Hoare (stage 6).
- Core implementations of groups/quotient types/units/physics/simulation (touch them only when
  building domain-library slices).
- Native backends/translation validation (separate system-level design).
- Mathematical formalization not required for program verification.
- No LLM/external generator framework; code/specifications/proofs generated by LLMs/tools are merely
  external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel Soundness

| Test                                                           | Expected result                     |
| -------------------------------------------------------------- | ----------------------------------- |
| Tamper with a certificate step’s conclusion                    | Unproven                            |
| Proof term’s type does not match                               | Unproven                            |
| Unregistered axiom/library entry                               | Unproven                            |
| Replace signature_hash                                         | Unproven                            |
| Unregistered rule                                              | Unproven                            |
| Certificate carries a fake Γ / Assumption is not in the real Γ | Unproven                            |
| Sat model does not satisfy the negated proposition             | Unproven (not Disproved)            |
| Exceeds the replay-step limit                                  | Unproven                            |
| Valid certificate                                              | Proved, with reproducible `checked` |

Adversarial tests must include red-to-green evidence; removing the kernel must cause failure
(mutation testing).

### 11.2 Type Precision

- Numeric: operand order, width, mixed types, `Mod`, and `Float32/Float64`.
- Path: disjunction/refinement after a join.
- Unknown: rejected by verification code.
- Nominal: mixed-type use is rejected or requires an explicit conversion.
- Obligations: all six shapes in §1.2.6 report errors (parallel track D).

### 11.3 End to End

- A business-equivalence theorem (P4) passes.
- Specification line count/automatic-proof ratio/verification time/false-positive rate are measured.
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

- P1/P2 behavior changes (width rejection, SMT-only becoming Unproven) are class D: user
  adjudication + baseline regeneration in the same commit + manual diff review.
- Parallel track D’s behavior changes fall into two classes: those violating existing provisions
  (§1.2.6’s first five rows and termination path obligations) are class A and are fixed directly
  after red-to-green conversion; termination well-foundedness as a hard obligation requires class
  D/F adjudication first.
- Do not change corpus/IR snapshots merely because they “went red”; classify them first.
- Do not delete tests to turn them green; test retirement passes three gates
  (provisions/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Explanation                                                                                 | Mitigation                                                                                           |
| -------------------------------------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence for arbitrary programs cannot be automated                            | Restrict fragments/use bounded/property verification; report Unproven rather than guessing           |
| Specification bottleneck               | Formalizing business intent is costly; an incorrect specification yields an incorrect proof | External drafting + human confirmation; reference implementations lower the barrier                  |
| Trust chain                            | The kernel is trusted, but interpreters/backends/environments are outside the proof         | Register them explicitly in stage 1; use proof terms in stage 2; system-level translation validation |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade     | Stage them in P0.5/P0.6; start with Π/Σ/defeq/elaboration; add inductive families/proof terms later  |
| Performance                            | Certificate generation/replay/caching may slow compilation                                  | Budgets/incremental processing/caching; start with small fragments                                   |
| External proof-generation errors       | External proofs are outside the TCB by default                                              | The kernel rejects them; diagnostics support repair; no silent acceptance                            |
| Incorrect axioms                       | An incorrect axiom makes a proof meaningless                                                | manifest/hash/audit; keep the kernel small; split axioms by domain                                   |
| Scope creep                            | Business/system/simulation/groups/units are all desired                                     | One core, multiple libraries; one vertical slice per stage                                           |
| Specification–implementation inversion | The specification is ahead, and basic features are unusable                                 | §10.2c comparison matrix; basic-usability parallel track; 011c adds no spec-only features            |
| RFC process                            | Reviewing/amending and adding RFCs is costly                                                | Start with 027c/011c; prioritize modification                                                        |

### 12.2 Open Questions

1. Should the top-level specification begin with `impl ≡ ref` or pre/post? (D6)
2. What is the form and trustworthiness of a “coverage certificate” for bounded verification?
3. How is disjunctive size controlled at path joins (pruning/abstraction)?
4. How do typed proof terms interoperate with existing `Bool` proof functions?
5. Who maintains and versions environment axioms for resources/IO?
6. When and through what interface do groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module export (stage 4)?
9. SMT trust strategy: small kernel + certificates / verified solver + translation in TCB / hybrid?
   (D11)
10. Semantics of integer `/` and `%` for negative operands (D13): the SPEC does not specify them;
    current `/` truncates toward zero and `%` takes a nonnegative remainder.
11. Diagnostic code for the termination well-foundedness hard obligation (D14).
12. Whether to retain RFC-027 §11 automatic dispatch (D15).
13. How to decide the core integer representation and q (RFC-011c Q13, Q14).
14. Current behavior when a termination obligation remains undecided under wasm is untested; the
    target behavior is to report an error when it cannot be proved (RFC-027 “Open Questions”).

### 12.3 Unverified

- The existing behavior cited in §1.2.1–§1.2.5 comes from repository searches/reading and is
  governed by the red-state test cases in `tests/integration/type_leak_audit.rs`; §1.2.6 and §1.2.7
  are measurements taken on 2026-12-12 at revision `60166139e`.
- RFC provision line/section numbers follow the current `dev` body; recheck them before revising.
- Performance/coverage numbers have not been measured before P4 and must not be hard-coded as
  targets.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                               |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | Path conditions + refinements + resource assertions at a program point                                                                                                |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                           |
| Spec               | pre/post, two-sided equality, invariants (expressed with Type families/refinements)                                                                                   |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                               |
| Producer           | Component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply that its implementation is unreliable |
| Kernel             | Sole trusted proof checker/replayer                                                                                                                                   |
| CheckedCertificate | Certificate verified by the kernel                                                                                                                                    |
| VC                 | Verification condition                                                                                                                                                |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                          |
| Γ/Ω/Ρ              | Path conditions/refinement map/resource assertions                                                                                                                    |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                              |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                         |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                                   |
| Proof term         | Resident of a proposition; Curry-Howard                                                                                                                               |
| elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                               |
| defeq              | Definitional equality after βδι/η/recursive-function reduction                                                                                                        |
| Universe           | Type_n (internal levels); prevents Girard’s paradox; propositions and data share universes, distinguished by a `space` reading                                        |
| Erasure            | Proofs/compile-time terms do not enter the runtime                                                                                                                    |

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

> It has been decided not to add keywords: specifications use `Type` families + proof functions; the
> current syntax follows RFC-027 §4.3.

### 13.3 Document Map

| Document                                                                                                        | Purpose                                                         |
| --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Proof pipeline/kernel/Σ/termination                             |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings/value dependence/Σ                          |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax/universes                                   |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four layers/stages/obligations                                  |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Ownership/borrowing proofs                                      |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Testing/gates                                                   |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | Type-system specification                                       |
| [01-architecture](../architecture/01-architecture.md)                                                           | Layering/stages/obligations                                     |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-correction categories                         |
| [rfc-027-revisions.md](./rfc-027-revisions.md)                                                                  | Itemized RFC-027 revisions and acceptance mapping               |
| [B1 numeric width and conversion design](./numeric-widths.md)                                                   | Width lattice/conversion/overflow; pending decisions in its §16 |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                                            |
| [coding-rules](../coding-rules.md)                                                                              | Code rules                                                      |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                                             |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinements), `layers/equivalence.rs` (equality), `judgement.rs` (decision points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (stages), `src/driver/obligations.rs`
(obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category               | File/directory                                                                                                                                   | Change                                                                                                                             |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| Π/Σ core               | `src/middle/dep_core/`, `src/middle/dep_bridge/` (prototypes, no production call sites)                                                          | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration                                                  |
| Kernel                 | `src/middle/verification/` (prototype, no production call sites); the production integration point is determined with P2-01                      | Obligations, `LogicSignature`, certificates, producer candidates, kernel checking; integration with `predicate.rs`                 |
| Proof types            | `src/frontend/core/sema/proof/`                                                                                                                  | CheckVerdict; certificate/proposition types; Γ argument                                                                            |
| Refinement layer       | `src/frontend/core/sema/layers/predicate.rs`                                                                                                     | Integrate the kernel; downgrade SMT; ModelCheck                                                                                    |
| Exhaustive obligations | `sema/checker/refinement.rs`, `sema/proof/dep_graph.rs`, `sema/proof/smt/translate.rs`, `sema/layers/predicate.rs`, `sema/layers/termination.rs` | Exhaustive obligation generation; self-loop; loop exit verification conditions; termination hard obligations; translation fidelity |
| Path state             | `assumptions.rs`, `checker/refinement.rs`                                                                                                        | Join; State reading; loop invariants                                                                                               |
| Basic usability        | parser/checker/pattern matching                                                                                                                  | Generic constraints end to end; record patterns; exhaustiveness                                                                    |
| Numeric precision      | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs`                                                            | Nominal widths; explicit widening; operator axioms                                                                                 |
| Unknown types          | `types.rs`, `checker/interface.rs`, IR/lowering                                                                                                  | Tighten `TypeRef("?")`; FFI contracts                                                                                              |
| L2                     | Syntax/frontend/checker                                                                                                                          | Type families/refinements/proof functions; vertical slice                                                                          |
| Diagnostics            | `codes/e4xxx.rs`, `locales/*`                                                                                                                    | Reuse E4018/E4023; add new codes if necessary                                                                                      |
| Stages/obligations     | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                                                                                      | Register new stages/obligations                                                                                                    |
| Tests                  | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                                                                                      | Adversarial/mutation/end-to-end                                                                                                    |
| Baselines              | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                                                                             | Regenerate class D changes in the same commit                                                                                      |
| Documentation          | RFC-027/011/010/039, SPEC, this design                                                                                                           | Revise/add 027c/011c                                                                                                               |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work units are out of scope:

- Complete Hoare logic for IO/concurrency/ownership.
- Native backends/translation validation/system-level work.
- Group/quotient/unit/physics/simulation domain libraries.
- Lean’s mathematical library/tactic ecosystem (not a general theorem prover).

---

## 14. Conclusion

The core of this design can be stated in one sentence: **programs are state transitions, types are
path-sensitive state predicates, specifications are relations, certificates are checked by a small
kernel, SMT/proof search is outside the TCB by default, and conclusions require certificates;
verified producers may be promoted.** It uses complete Π/Σ as its language foundation and combines
types/proofs/program logic/ownership/automation into an auditable acceptance compiler. It is not a
Lean clone; its differentiation lies in program logic and acceptance engineering.

Priority: **first the Π/Σ core, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** Engineering-wise, use parallel tracks: A Π/Σ
core, B specification–implementation reconciliation/basic usability, and C verification-layer
prototype; land the M1 boundaries first to avoid “specification promises > implementation
availability.” No stage uses “a stronger design” as its selling point; acceptance is based on
“certificates pass the kernel, diagnostics support repair, and types lose no information.”

This document is a design outline; Section 9 is the list of RFC revisions, and Section 10 is the
implementation roadmap. The next step is parallel track D (§10.0, beginning with D-03, exhaustive
obligations in the current pipeline) and production integration of the core (starting with A-11,
RFC-011c).
