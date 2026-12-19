---
title:
  'Verification Core Design Outline: Π/Σ, Path-Sensitive Hoare, Certificate Kernel, and Program
  Equivalence'
description:
  'Verifiable compiler: Π/Σ core, state model, certificate kernel, program-equivalence
  specification, and implementation roadmap'
---

# Verification Core Design Outline

> This document is a design outline, not the body of an RFC or a task ledger. Semantic decisions are
> governed by RFC revisions; task contracts are governed by issues / AgentTeams.
>
> Authority chain: RFC (the basis) → SPEC / design documents. This document proposes revisions to
> RFC-027, RFC-011, RFC-010, and RFC-039, with the new surface carried by the sub-RFCs 027c/011c; it
> also provides an implementation roadmap. See Section 9 for the revision list and Section 10 for
> the implementation roadmap.

## 0. Summary

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates programs into
path-sensitive state transitions, automatically generates proof obligations, hands those obligations
to producers outside the TCB (symbolic execution, SMT, proof search) to find certificates, and has a
small kernel, `Kernel::check`, replay them step by step. Specifications are relations between
states: `pre/post`, `impl ≡ ref`, and `invariant`. Ownership, IO, units, and group actions are
domain libraries over the same set of state predicates, not new core calculi.

This design uses **complete Π/Σ** as its language foundation: dependent functions, dependent pairs,
inductive families, proof terms, universes, definitional equality, elaboration, termination, and
erasure. The verification layer (path-sensitive Hoare, the certificate kernel, and program
equivalence) is built on this core. It is not a Lean clone: its differentiation lies in program
logic and acceptance engineering, not in the core calculus, although the core calculus is a
necessary prerequisite. It addresses five concrete problems:

0. The existing type system is not complete Π/Σ and cannot support dependent specifications or proof
   terms;
1. The trust root of proofs is SMT’s `unsat`, rather than certificates;
2. Types lose information in four places: numeric width, implicit conversions, path joins, and
   unknown types; obligations are silently skipped in six shapes, and SMT translation is
   inconsistent with language evaluation (§1.2.6, §1.2.7);
3. There is only single-program refinement, not equivalence between programs;
4. There is no structured acceptance-diagnostics and repair loop.

Success criterion: a business theorem of the form `impl ≡ ref` is proved under the given
specification and axioms by a certificate checked by the kernel; SMT/proof-search conclusions do not
constitute `Proved`; type leaks have red-state use cases and a taxonomy; and diagnostics can guide
external repairs.

## 1. Problems

### 1.1 The acceptance gap for automatically generated code

The cost of code generation is falling, while the cost of acceptance is rising. Testing is
probabilistic: it can establish only that “this set of inputs did not trigger an error,” not that
“all inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but
cannot rule out business semantics, units, numeric boundaries, or information lost after path joins.

The typical defects in automatically generated code are not problems with “syntax/method names,” but
information loss at six kinds of points:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and an
  operator’s result type varies with operand position;
- Path insensitivity: refinements within branches are lost after a join, leaving only the declared
  type after an `if`;
- Unknown/dynamic values: an IR result type falls back to `TypeRef("?")`, and FFI returns opaque
  handles;
- Proof trust: SMT’s `unsat` is directly treated as `Proved`, with no certificate and no kernel;
- Silently skipped obligations: verification conditions are generated only at some syntactic
  positions, and an entire obligation is skipped when a value is unknown, allowing programs to pass
  without diagnostics;
- Unfaithful translation: operators whose SMT encoding differs from language evaluation semantics
  are translated as “nearby operators,” yielding a “true” result that is false under the language
  semantics.

These are not abstract complaints that “the types are not strong enough,” but concrete
inconsistencies in the criteria that can be identified in the repository.

### 1.2 Information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` directly returns the **left operand’s** type for `Int(_) + Int(_)`; it does
  the same for `Float(_) + Float(_)`.
- The operator interface’s builtin scalar matching compares by “variant” and is width-insensitive;
  `Int(32)` and `Int(64)` are considered the same at dispatch.
- `unify` in `TypeConstraintSolver` additionally requires `n1 == n2` for `Int(n1)` and `Int(n2)`.
- The consequence of three inconsistent criteria is that `Int32 + Int64` is accepted and may have
  result type `Int32`; `Int64 + Int32` may have result type `Int64`; and `a + b` and `b + a` may
  have different types. Mixed `Int + Float` always returns `Float(64)`, losing `Float32`. The
  assignment site also permits implicit widening from `Int → Float`.

This is direct evidence that “two ints are not one” and that “`+-` changed.” It is not a style
issue; the type domain is broader than the business domain.

#### 1.2.2 Refinements are lost at path joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within a branch are removed by depth at `exit_scope`; the state after a join has no representation
of “disjunction.” Consequently:

```
if x > 0 { y = x } else { y = -x }
// 合流后不知道 y >= 0；精化在这条路径上丢失
```

Path sensitivity exists only within an individual branch and does not cross joins. This is a common
source of automatically generated code that “looks correct but has incorrect boundary behavior.”

#### 1.2.3 Unknown-type fallback

When the result type of a call cannot be determined, the IR side of `expr_result_types` in
`TypeCheckResult` falls back to the explicit unknown `TypeRef("?")`. This is not the source
language’s `Any`, but it is an internal compiler “any hole”: once the IR/backend receives an unknown
type, it can only handle it conservatively or dynamically.

FFI’s `ExternRef`/`LibraryRef` are opaque handles and currently have no contract, ownership, or
lifetime proof. If reflection (the RFC-033 draft) is implemented, it will open yet another dynamic
surface.

#### 1.2.4 Proof trust

- The failure algebra contains only `ProofResult = Result<(), ProofFailure>`; there is no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `try_implication` in `layers/predicate.rs` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time as `Bool` (`proof_execution.rs`), rather than being
  proof terms replayed by the kernel.
- RFC-027’s contract is “producer submits proof/certificate → kernel replays → verdict is
  determined.”

#### 1.2.5 Specification–implementation inversion

The specification already includes GATs (§6.2), conditional types (§8.1), type families (§8.2), and
dependent record Σ (§8.3); however, foundational usability has not been aligned:

- No production implementation of record patterns can be found in `src/` (`Pattern::Record`/record
  pattern has zero matches); record destructuring in specifications/examples cannot be promised as
  an available feature.
- Generic constraints (`T: Add`) have corpora/tests, but coverage is incomplete
  (cross-module/record-field/nested constraints, etc.; the historical scope noted in #511/#519).
- Consequently, the specification promises more type features than users can actually use. This is a
  credibility problem, not something as mild as “the documentation ran ahead.”

The Π/Σ core must absorb GATs, conditional types, type families, and Σ, but it must proceed
bottom-up: first make generic constraints and record patterns usable, then add GATs, conditional
types, type families, and complete Π/Σ. 011c must no longer contain “spec-only” features; every
feature must have an implementation and acceptance plan (see the comparison matrix in §10.2c).

#### 1.2.6 Obligations are silently skipped

RFC-027 §3.4 and §12.2 require an inability to prove to become a compilation error. The current
pipeline skips entire obligations in six shapes, allowing programs to pass without diagnostics. The
following table presents the results measured on 2026-12-12 at revision `60166139e` using
`yaoxiang-rs check` and `run`; the red-state criteria and minimal sources are in
`tests/integration/type_leak_audit.rs`:

| Shape                   | Minimal program                                                                                                                                                                                                                                          | Observed                                                                     |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| Unknown value           | `f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }` (`NonNeg` means `{ n >= 0 }`); control: when `y` is the constant `0 - 5`, E2030 is reported                                                                                                        | Passes; execution returns `-5`                                               |
| Syntactic position      | The function body is written as `{ return divide(x, y) }`, or `v: Int = divide(x, y) + 1`, where `divide: (a: Int, b: IsPositive(b)) -> Int`; control: when the function body is directly `divide(x, y)`, E4018 is reported                              | Passes; the latter executes division by zero, E6001                          |
| Multiple free variables | `h(p, p + 1)`, `h: (x: Int, y: SumUpTo(x, y)) -> Int`, `SumUpTo` means `{ s == n * 2 }`, and `p` is a function parameter; control: with constant arguments `h(3, 4)`, E4018 is reported                                                                  | Passes; execution returns `4`, while the type claims `y == 2 * x`            |
| Self-loop               | After `mut z: NonNeg(z) = 3`, execute `z = 0 - 5`; control: assigning to a dependent variable (`s: Inv(i, s)` followed by `i = 7`) reports E4018                                                                                                         | Passes; execution returns `-5`                                               |
| Loop invariant          | `mut s: Inv(i, s) = 0`, with loop body `s = s + 5; i = i + 1` (`Inv` means `{ s == i }`); control: placing the same two assignments outside the loop reports E4018                                                                                       | Passes; with `n = 3`, execution returns `15`, while the type claims `s == i` |
| Termination             | `while true { i = i + 1; i }` binds `Terminates(0 - i)` or `Terminates(i)`; `while i > 0 { if c { i = i - 1 } }` and `i: AtMost(10, i)`. Control: a non-decreasing measure on a bounded loop reports E4022, and an unconditional increment reports E4021 | Passes; neither execution terminates                                         |

The causes differ:

- **Unknown values and multiple free variables**: when an obligation’s free variables have no known
  values at the current program point, or call arguments cannot be folded into constants,
  `checker/refinement.rs` skips the obligation directly; this has the same root cause as §1.2.2;
- **Syntactic position**: argument obligations are generated only in three statement positions (a
  binding with a type annotation, an assignment whose right-hand side is directly a call, and an
  expression statement that is directly a call). Calls after `return` or calls nested inside another
  expression are not included;
- **Self-loop**: `proof/dep_graph.rs` excludes a variable itself when registering dependencies, so
  assigning to the refined variable itself does not trigger revalidation;
- **Loop invariant**: assignments inside a loop are not revalidated. Revalidating each assignment is
  not appropriate for multivariable invariants in the first place; the correct criterion is the exit
  verification condition in RFC-027 §6;
- **Termination**: when the loop condition is `true`, the explicit measure is not decided; measures
  3 and 4 treat a decrementing assignment in a conditional branch as executing on every iteration. A
  failure to prove well-foundedness still passes. RFC-027a originally permitted this (direction
  only, no rejection), contradicting RFC-027 §6.8 and §12.2; the provisions of both RFCs have now
  been unified as hard obligations.

Classification: the path obligations in the first five rows and in the termination row violate
existing provisions and belong to class A, to be fixed directly from red to green; making
well-foundedness a hard obligation for termination is a user-visible behavioral change in classes
D/F and requires user adjudication before implementation.

#### 1.2.7 SMT translation is inconsistent with language evaluation

`proof/smt/translate.rs` translates integer `/` to SMT-LIB `div` and `%` to `mod`. SMT-LIB integer
division is Euclidean division; in the language, `/` truncates toward zero and `%` produces a
nonnegative remainder (measured on 2026-12-12 at revision `60166139e`: `-1 / 2 = 0`, `-7 / 2 = -3`,
`-7 % 2 = 1`). The two disagree for negative dividends, and §1.2.4’s bare-trust channel turns this
into false acceptance:

| Minimal program                                                                                                                                                                  | Observed                                                                             |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| The predicate `{ a >= a / 2 }`, with a call to `take: (a: HalfGe(a)) -> Int` under the path condition `-1 <= x <= 0`; control: the constant argument `take(0 - 1)` reports E4018 | Passes; execution returns `-1`—in the language, `-1 / 2 = 0`, and `-1 >= 0` is false |

The SPEC does not define the semantics of `/` and `%` for negative operands, and their division
identity does not hold (`(0 - 7) / 2 * 2 + (0 - 7) % 2 = -5`). The semantics are to be adjudicated
by the SPEC (Q9 in the [B1 design draft](./numeric-widths.md)); until adjudication, the verification
layer does not translate these two operators, and obligations containing them return `Unproven`
(RFC-027 §8.3). Classification: class B (silent mismatch).

### 1.3 Coverage and gaps in existing RFCs

| RFC                                                                                                             | Already covered                                                                                  | Gaps required by this design                                                                                                                                                                                               |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdicts, certificate/kernel design, SMT outside the TCB by default, Σ, termination | The kernel is not connected to production (the prototype is in `src/middle/verification/`); obligation generation is not exhaustive (§1.2.6); there is no inter-program equivalence; trust in proof functions is undecided |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ        | No complete Π/Σ, inductive families, or proof terms; no numeric/path/unknown precision policy                                                                                                                              |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                             | No expressive surface for numeric nominal types, units, or quotient types                                                                                                                                                  |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                             | No defined place for the verification stage, certificate obligations, or L2 specification elaboration                                                                                                                      |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership proof pipeline                                                 | No resource logic, IO protocol, or environmental axioms                                                                                                                                                                    |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                          | No adversarial test form for certificates/the kernel                                                                                                                                                                       |

Conclusion: the existing RFCs are sufficient to support the skeleton of a “proof pipeline,” but not
a complete design combining “path-sensitive Hoare + program equivalence + type precision.” The
approach must be **revision-first, addition-second**: rewrite RFC-027 for the kernel, Γ, SMT
degradation, and proof-function trust; rewrite RFC-011/010/SPEC for numeric/path/unknown precision;
rewrite RFC-039 for stages and obligations; carry L2 relational specifications in sub-RFC-027c; and
carry the complete Π/Σ core in sub-RFC-011c (see §9.9).

### 1.4 Design goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/pairs, inductive families, proof terms, universes,
   defeq, elaboration, termination, and erasure; it is the language foundation of the verification
   layer.
1. The kernel is the only exit point for `Proved`; SMT/proof search produces only candidate
   certificates or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins preserve
   disjunctive information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence is
   writable and inspectable.
4. Type precision is sufficient to support these specifications: numeric, nominal, path, and unknown
   information are all preserved; obligations are not skipped because of syntactic position or
   unknown values (§1.2.6); the verification layer’s encoding is consistent with language semantics
   (§1.2.7).
5. Acceptance diagnostics: structured diagnostics → repair → re-acceptance; metrics are observable.
6. Specification–implementation consistency: every spec feature of the type system has an
   implementation and acceptance plan; there are no spec-only features.

**Non-goals (this stage)**

- A complete Hoare logic for IO/concurrency/ownership (start with pure functions, sequential
  execution, and a single resource);
- Native backends or translation validation (system-level design comes separately);
- Domain libraries for groups/quotient types/units/physics/simulation (L4 domain libraries, after
  the core works);
- Lean’s mathematical library, tactic ecosystem, or full mathlib; this is not a general theorem
  prover;
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by LLMs
  or tools are merely external inputs.

The Π/Σ core is a necessary investment, not an end in itself; the goal is program acceptance.

## 2. Core Model

### 2.0 Dependent Type Core (Π/Σ): Language Foundation

The verification layer is not built in a vacuum: it needs a language core capable of expressing
“propositions/proofs dependent on values.” This design adopts complete Π/Σ rather than the current
restricted subset.

| Component              | Contents                                                                                   | Relationship to existing code                                              |
| ---------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------- |
| Π type                 | `(x: A) -> B(x)`; dependent function; application; βη                                      | `DepFn` is a dormant seed; `Fn` does not support dependent return types    |
| Σ type                 | `(x: A, B(x))`; dependent pair; projections; Σ records                                     | Reuse `record_model`/Σ records; extend `Struct`                            |
| Inductive family       | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursors/pattern matching                     | `Enum`/`Struct` are an ADT subset; inductive families/recursors are needed |
| Universe               | `Type_n` (internal level); cumulativity; proof irrelevance                                 | `UniverseLevel` is a seed; full checking is needed                         |
| Definitional equality  | βδι, η, recursor computation; normalization/convertibility                                 | `defeq`/`normalize` are seeds; full type-level support is needed           |
| Proof term             | Proposition = type; proof = inhabitant; erasure                                            | RFC-027’s `Certificate` is transitional; the target is a proof term        |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, error messages     | Existing HM inference must be migrated or coexist                          |
| Termination/positivity | Structural recursion/well-foundedness; positivity of inductive families; universe checking | A termination layer exists; it must be moved into the kernel               |
| Erasure                | Proofs/compile-time terms do not enter the runtime layout                                  | Σ witness erasure exists; it must cover the full kernel                    |

**Why completeness is necessary**:

- L2 specifications need value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which the
  restricted subset cannot express;
- Proposition = type and proof = term are necessary for the kernel to check proof terms rather than
  merely trusting steps or solvers;
- Resource, protocol, unit, and group-action domains need dependent types (such as file-handle
  state, currency units, and vector length). These are what the Π/Σ core must express; the concrete
  domain-library rules belong to L4, and the core does not implement domain theory.
- A unified term world (RFC-027 §4) requires types, propositions, proofs, programs, and resources to
  share one term language.

**Costs**:

- Replacing/extending HM inference, monomorphization, and the `MonoType` representation; activating
  `DepFn` and reusing Σ records;
- Elaboration, defeq, termination, universes, and inductive families are research-grade engineering;
  performance and error messages are long-term work;
- Existing corpora and tests require migration and classification; this is not “adding one feature,”
  but replacing the core.

**Relationship to the verification layer**:

- The Π/Σ core provides the **language/proof terms**; the verification layer provides the **program
  logic** (State/Hoare/specifications/certificates);
- The kernel = dependent type checker; `LogicSignature` = the axioms/library interface; SMT/proof
  search produces proof terms/lemmas;
- Path-sensitive Hoare may be encoded as a logic in dependent types (proposition = type), or
  represented as an independent judgment + proof term; both approaches require kernel checking.

### 2.1 Four Concepts

| Concept     | Semantics                                                            | Carrier                                                                 |
| ----------- | -------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| State       | A program point’s path condition + refinements + resource assertions | `Γ`, `Ω`, `Ρ`                                                           |
| Transition  | `{P} stmt {Q}`; composition of sequence/branch/loop/call/IO          | Hoare rules                                                             |
| Spec        | A relation between initial/final states, or between two programs     | `pre/post`, endpoint equalities, invariants (Type families/refinements) |
| Certificate | Proof term/derivation sequence (a proof term under Π/Σ)              | `Kernel::check` type checking                                           |

Two engines: **Producer** (symbolic execution/SMT/proof search, outside the TCB) and **Kernel** (the
sole trusted component). One loop: **diagnose → repair → re-accept**.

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

### 2.2 State: Path Condition + Refinements + Resource Assertions

The semantic definition of State is:

```
State = (Γ, Ω, Ρ)
Γ : 路径条件（布尔命题的合取）
Ω : 精化映射（变量/字段/项 → 约束）
Ρ : 资源断言（所有权/句柄/协议状态）
```

- `Γ` contains facts already established on the current control-flow path; their sources are branch
  guards, `assert`, `match` patterns, and injections within evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current form.
- `Ρ` is the resource/IO extension; it may remain empty before Stage 6.
- State is a semantic object; the implementation need not materialize an object for every line. A
  symbolic executor maintains `(Γ, symbolic state)`, and State is its reading.

**Join**: the exit state of a branch `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = 按变量合并：保留两分支共同约束；不同约束以析取保存
Ρ_out = 资源断言必须两边一致；不一致即报错（资源不能“有时有、有时无”）
```

**Path splitting**: when disjunctive expressiveness is insufficient—for example, when exact integer
intervals are required—the state is split by branch/guard, and the same goal is proved separately
for each part. Path splitting is a precision fallback, not the default; disjunctive joins control
state size by default.

**Evidence barriers**: function bodies, closure bodies, and `spawn` bodies are evidence barriers.
The captured environment explicitly carries ownership, provenance, access paths, and cross-task
capabilities; guard evidence enters a task only after the signature declares and verifies it. The
current `FlowSensitiveGamma` already has the barrier concept; this design promotes it to an explicit
State rule.

**Kill set**: assigning to a `mut` variable kills all Γ facts referring to that variable. This is
conservative but sound. Path sensitivity does not mean “remembering every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of every statement is a state transition:

| Statement                    | Rule (summary)                                                                                                                                                                               |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Assignment `x = e`           | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kills facts that depend on `x`                                                                                                                    |
| Sequence `s1; s2`            | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                                                                                                |
| Branch `if c {s1} else {s2}` | Prove each branch separately; use the join from §2.2 at the exit                                                                                                                             |
| Loop `while c {s}`           | Requires an invariant `I`: one condition for the back edge and each `break` exit, namely `I ∧ c ⇒ wp(to that exit, I)`, and `I ∧ ¬c ⇒ Q`; termination is proved separately (variant/measure) |
| Call `f(a)`                  | Use `f`’s `pre/post` contract; the arguments satisfy `pre`, and the return value satisfies `post`                                                                                            |
| IO `read(f)`                 | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (Stage 6)                                                                                                        |
| `unsafe`/FFI                 | Boundary contract + runtime checks; verification code must not silently cross it (Stage 6)                                                                                                   |

**Forward vs. backward**: by default, use the **strongest postcondition (SP)** for path-sensitive
inference because it directly produces State; when the goal specification is a postcondition, use
the **weakest precondition (WP)** to generate obligations. The two are equivalent; the choice
depends on which side is easier to automate, and there is no second semantics.

**Obligation generation**: every transition point produces a verification condition (VC); a VC is a
proposition handed to a producer to find a certificate. If the producer cannot provide one, the
result is `Unproven`; it must not be silently accepted. Loop invariants, call contracts, and
resource protocols are VC inputs. Missing inputs are supplied by people/tools, not guessed by the
compiler.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimum specification surface (current RFC-027 syntax: propositions are types, proofs are
functions; pre/postconditions use refinement types) is:

```
# 命题/证明（RFC-027 §4.3）
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# 前置条件：参数精化（RFC-027 §10）
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# 后置条件：返回值依赖精化（RFC-027 §10）
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

The proposition body of `CheckoutOptEquiv` contains business-function calls and therefore belongs to
the 027c relational propositions; the current RFC-027 covers only data refinements such as
`Positive`/`Sorted`. It has been decided **not to add keywords**: specifications use `Type`
families/refinements/proof functions; under Π/Σ, proposition = type and proof = term.

**Scopes**:

| Form                    | Meaning                                                                                  | Automation                                                            |
| ----------------------- | ---------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Universal               | Prove `impl ≡ ref` for all inputs                                                        | Requires induction/invariants; most difficult                         |
| Bounded/business domain | Verify within a domain, such as a cart with at most N items, with a coverage certificate | Symbolic execution/enumeration; often sufficient in business practice |
| Property                | Prove only an invariant, such as nonnegative inventory or total = sum of line items      | Cheapest; feasible at L1                                              |

**Equivalence kinds**:

- **Observational equivalence**: identical inputs produce identical outputs for pure functions;
- **Trace equivalence**: identical sequences of external interactions for IO/protocols;
- **Refinement**: the implementation’s permitted behavior set ⊆ the specification’s permitted
  behavior set;
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: the compiler can only accept correctness “relative to a specification”; it
cannot accept whether a specification matches the intended meaning. People confirm specifications;
external parties may draft them but cannot replace confirmation. This step cannot be eliminated.

### 2.5 Certificate: Proof Terms/Derivations, Γ

A certificate is the compile-time representation of a “proof term”: a set of derivation steps
arranged according to signature rules, meaningful only relative to a `LogicSignature`. The structure
and kernel checking rules are covered in §4.2 and §4.3; this section establishes only one boundary.

**The Γ input is mandatory**: the inputs to `Kernel::check` are
`(Γ, proof, proposition, signature)`, and every `Assumption` step must match the entry Γ.
Certificates do not carry assumptions (RFC-027 §4; revision-list items R-01 and R-02). When the
producer is outside the TCB, a certificate that could carry its own assumptions could simply include
`[P]` and use one `Assumption` step to prove `P`.

Under Π/Σ, proof terms replace this step structure; the step form remains for external lemma/axiom
libraries (§4.9).

**Certificate lifecycle**: in Stage 1, the certificate is discarded after kernel checking—the
checking itself is the objective. In Stage 4, cross-module caching/incremental reuse is added
(invalidated by `signature_hash`). Do not create a dead “certificate store” field in Stage 1.

### 2.6 Producer / Kernel / Acceptance–Repair Loop

- **Producer**: symbolic execution, SMT, and proof search; produces candidate certificates, hints,
  and counterexamples; **outside the TCB by default**: conclusions require certificate/model
  verification; this does not imply poor implementation quality.
- **Kernel**: deterministic replay; does not search, guess, or fill in certificates; the sole
  `Proved` exit point.
- **Acceptance–repair loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → repair → re-acceptance; generated proofs are likewise accepted or
  rejected by the kernel; diagnostics must guide repair.

### 2.7 An End-to-End Example

Business function: shopping-cart total (including discounts). Types/functions use the current syntax
from RFC-011, RFC-010, and RFC-027:

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # 参考实现：逐项求和 - 折扣
total_opt: (cart: Cart) -> Money = { ... }   # 优化实现：公式/缓存

# RFC-027 §4.3：命题是类型，证明是函数
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> Note: the proposition body of `TotalOptEquiv` contains business-function calls and therefore
> belongs to the 027c relational propositions; the current RFC-027 predicate pipeline covers only
> `Positive`/`Sorted` data refinements, not arbitrary function calls. It has been decided **not to
> add keywords**: when a named specification is needed, use a `Type` family + proof function; do not
> introduce `theorem`/`≡`.

Acceptance path:

1. Type/unit checking for `total_ref`/`total_opt`: same currency for `Money`; `+` does not mix
   widths;
2. Path-sensitive obligations: nonempty `cart`, discount range, and nonnegative amounts;
3. Equivalence proof: structural induction over `Cart` (or bounded verification over the business
   domain); each branch’s State is merged with join;
4. The kernel checks the proof term/certificate; SMT provides only a hint;
5. Repair: if a branch’s total is unequal, diagnostics provide a counterexample/obligation, and
   external code or the specification is changed.

This example covers all four dimensions—type precision, path sensitivity, equivalence, and the
acceptance loop—and is a candidate vertical slice for Stage 4.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current RFC-011/010/027 syntax (records, type families,
refinements, proof functions). Propositions involving business-function calls or cross-function
relations belong to 027c; units/dimensions belong to the P7 domain library. Comments identify these
points, and unimplemented syntax is not presented as current syntax. These examples are acceptance
slices, not core definitions; the numeric/unit/physics libraries are in P7, while the core provides
only dependent types and proof terms.

#### 2.8.1 Numerical Simulation: Damped Harmonic Oscillator

```
Vec2: Type = { x: Float, y: Float }
Oscillator: Type = { pos: Vec2, vel: Vec2, omega: Float, gamma: Float }

Energy: (s: Oscillator) -> Float = {
    kinetic = 0.5 * (s.vel.x * s.vel.x + s.vel.y * s.vel.y)
    potential = 0.5 * s.omega * s.omega * (s.pos.x * s.pos.x + s.pos.y * s.pos.y)
    return kinetic + potential
}

# 参考：解析/小步长；数值：半隐式 Euler（这里只展示接口）
step_ref: (s: Oscillator, dt: Float) -> Oscillator = { ... }
step_num: (s: Oscillator, dt: Float) -> Oscillator = { ... }

# 单步能量误差界（027c 关系命题）
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

Acceptance points: single-step error bound; extend to a drift bound over N steps using
induction/invariants; SMT/interval arithmetic provides only hints, while the kernel checks
certificates.

#### 2.8.2 Physics: Projectile Motion and Conservation of Horizontal Momentum

```
Vec2: Type = { x: Float, y: Float }
Projectile: Type = { pos: Vec2, vel: Vec2, g: Float }
PositiveFloat: (x: Float) -> Type = { x > 0.0 }

# 单位：pos: m；vel: m/s；g: m/s^2（P7 单位域库；这里用 Float + 注释）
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

Acceptance points: `vel.x` is exactly unchanged when there is no horizontal external force; `g` in
the vertical direction affects only `vel.y`; unit conversion is handled by the P7 domain library;
cross-function equalities belong to 027c.

#### 2.8.3 High-Precision Numerics: Kahan Summation and Error Bounds

```
KahanState: Type = { total: Float, c: Float }

kahan_add: (s: KahanState, x: Float) -> KahanState = { ... }
sum_naive: (N: Int, xs: Array(Float, N)) -> Float = { ... }
sum_kahan: (N: Int, xs: Array(Float, N)) -> Float = { ... }

# 参考/高精度 oracle；不是运行期实现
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
`dt > 0` is guaranteed by a refinement; the proportional/derivative terms do not change the integral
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

- `MonoType::Refined { base, constraint }` expresses refinements;
- `FlowSensitiveGamma` expresses path conditions;
- `record_model` / Σ expresses dependent record fields;
- `layers/ownership` expresses Move/Dup/borrowing.

Required integration:

1. **A unified reading of State**: elevate the four levels of `check_predicate` (direct eval / Γ /
   SMT / proof function) to “decide a proposition over State”; `Γ`, `Ω`, and `Ρ` are three
   projections of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; branch exits retain disjunctions; when merging `Ω`,
   preserve common constraints and store differing constraints as a disjunction.
3. **Loop invariants**: the loop’s `I` is supplied by a person/tool (a small number, not one per
   line), or inferred from a template; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` enters State transitions; call sites do not repeatedly inline the
   callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction sites/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending adjudication)**:

| Option                      | Rules                                                                                          | Advantages                                            | Costs                                                      |
| --------------------------- | ---------------------------------------------------------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------- |
| A Strict nominal            | `Int32` and `Int64` cannot be mixed; explicit `widen`/`narrow` is required                     | Consistent with “two ints are not one”; simple proofs | Existing mixed-width code becomes incorrect (class D)      |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type with an overflow contract | Less breakage; still provable                         | Requires a lattice/axioms; result-type rules must be fixed |
| C Maintain the status quo   | Left operand determines the type + width-insensitive                                           | No changes                                            | This is exactly the §1.2.1 bug                             |

**Recommendation**: use A for verification code; use B as a library for explicit `widen`. The reason
is not the size of the change but correctness: the type of `a + b` cannot depend on operand order;
losing width causes silent mistyping.

**Operator types**: each operator’s domain/codomain/overflow/failure behavior is written into axioms
rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: these belong to L4 domain libraries and do not enter the kernel. The type
layer provides tags/dimension parameters, while the axiom layer provides group/monoid laws. Two
currencies or two units are not the same.

### 3.3 Isolation of unknown/any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole.
  Verification code that encounters an unknown type must report `Unproven`/an error and must not
  silently continue.
- FFI’s `ExternRef`/`LibraryRef` must have contracts: signature, ownership, lifetime, and error
  mode; runtime checks are performed at the boundary.
- If reflection (the RFC-033 draft) is implemented, define a separate dynamic boundary; verification
  code is disabled by default.
- Principle: **unknown may occur only at boundaries and must not cross verification code**.

### 3.4 Resource/IO Types (Stage 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprint.
- Use and resources: binding quantifiers describe use and erasure; Dup/Drop of shared resources are
  expressed through public library-type contracts; `q=0` is compile-time erasure.
- Protocols: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extensions: frame rule for resource assertions; disjoint resources may be composed in
  parallel.
- Environmental axioms: the semantics of the file system/network/DB is an explicit axiom library;
  proofs are relative to axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Stage 4)

- New semantic surface: relations between endpoints/proof obligations; the surface uses existing
  `Type` families/refinements/proof functions and adds no keywords.
- Reference implementation: `ref` is an executable function; a theorem asserts `impl ≡ ref`.
- Scope: universal/bounded/property; bounded verification includes a coverage certificate.
- Semantics: relational Hoare/trace equivalence based on State; pure functions use observational
  equivalence, while IO uses trace equivalence.
- Under the Π/Σ core, proposition = type and proof = term; endpoint equalities may be identity
  types/inductive families; the return type of a proof function is the proposition.
- This is a new language surface, and it has been decided to carry it in sub-RFC-027c (see §9.7).

### 3.6 Boundary Between the Type System and Proof System

- `defeq`/`normalize` are **trusted direct-decision rules** (a trusted normalizer), not producers;
- SMT is an **out-of-TCB producer** (not trusted by default); `unsat` is only a hint;
- `Bool` proof functions are only a migration-period compatibility mechanism (interpreter execution
  is a known trust assumption); under Π/Σ, code should return a proof term whose type is a
  proposition, and the kernel checks it;
- Axiom libraries are a **trust surface**: they are registered, hashed, and auditable; the more
  axioms there are, the smaller the kernel must remain;
- Do not hide environmental axioms in the compiler; do not write “the compiler thinks it is correct”
  into rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as a valid derivation step.” Fields are trimmed according to
“implement only when there is a consumer,” with no empty shells.

| Field     | Purpose                                             | Stage 1                                   | Later                                         |
| --------- | --------------------------------------------------- | ----------------------------------------- | --------------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Builtin Bool/Int/Type                     | Extensions for resources/units/quotient types |
| rules     | Rules the kernel can replay                         | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules            |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom/environment-contract libraries          |
| libraries | Manifest + hash for axiom/proof libraries           | Empty                                     | User/project libraries                        |
| hash      | Covers sorts/rules/axioms/libraries                 | Required                                  | Cross-module/cache key                        |

**Boundary of sorts**: `Bool`/`Int` provide only the categories of terms/propositions; arithmetic
theories and widening rules belong in `libraries`/`axioms`, not in the core.

**Not done**: Stage 1 does not implement a complete manifest for `LibraryRef` or consumption of the
`space` classification of `sorts`. Fields without consumers are not implemented and are registered
for later stages; this is more honest than building an empty shell and forgetting it.

**Replaceable signatures**: the same kernel replays under arithmetic, resource, and constructive
signatures; certificates carry `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit (translated terms/bridging axioms/reproving); nothing is moved
implicitly.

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

| Rule       | Semantics                                        | Kernel checking                                                                     |
| ---------- | ------------------------------------------------ | ----------------------------------------------------------------------------------- |
| Eval       | A proposition normalizes to true under Γ         | Rerun normalization; do not use the producer’s Boolean value                        |
| Assumption | The proposition is a member of the entry Γ       | Reconcile each entry with the real Γ; the certificate carries no assumptions (R-02) |
| ModelCheck | A counterexample model falsifies the proposition | Substitute the model and evaluate; only a false evaluation counts as Disproved      |
| DefEq      | Type equality A ≡ B                              | Invoke the trusted normalizer; failure yields Unproven                              |
| AndIntro   | Derive P ∧ Q from P and Q                        | Check the structure of premises and conclusion                                      |

`EvidenceRef` is not implemented in Stage 1 (evidence = proof functions/axiom libraries/library
proofs). Proof functions take an independent path in Stage 1 (§4.6) and must not masquerade as
kernel evidence.

### 4.3 Kernel::check

Inputs:

```
check(Γ, proof, proposition, signature) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `proof` is a proof term; the `ProofStep` form remains for external
lemmas/axiom libraries (§4.9). The prototype (`src/middle/verification/kernel.rs`) entry point is
`check(&Obligation, &Certificate)`: Γ is passed with the `Obligation`, and the certificate does not
carry Γ.

Checking order (each failed step returns `Unproven`; no panic or ICE):

1. The certificate’s `signature_hash == signature.hash`; reject immediately on mismatch.
2. The certificate’s conclusion `== proposition`; reject on mismatch.
3. `steps.len()` does not exceed the hard replay-step limit; exceeding it yields
   `Unproven{BudgetExceeded}`.
4. Replay each step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the real Γ/evidence;
   - after applying `subst`, the result matches `conclusion`;
   - the proposition in an `Assumption` step is in the real Γ;
   - `Eval`/`DefEq` rerun normalization in the kernel and do not read the producer’s conclusion;
   - `ModelCheck` substitutes and evaluates in the kernel and does not read the producer’s “sat”
     result;
5. The final step’s `conclusion == proposition`.
6. Return `Proved(checked)`; `checked` may be discarded in Stage 1 and cached in Stage 4.

`check` is a pure function: the same signature, certificate, proposition, and Γ yield the same
result; it does not read the clock or files and does not invoke solvers. Budgets constrain only the
producer’s search; kernel replay has an independent step limit.

### 4.4 Counterexample Checking

`SMTResult::Sat { model }` is not sufficient to establish `Disproved`. The process is:

1. The producer supplies `sat + model`;
2. The kernel substitutes the model’s assignments into the proposition;
3. Normalized evaluation proceeds:
   - `false` ⇒ generate `Disproved(model)` (a counterexample may be attached);
   - `true`/evaluation failure/unbound symbols ⇒ `Unproven` (no counterexample may be fabricated).

This eliminates the class of “translation distortion causes false rejection of valid programs” (the
lesson of historical issue 561). Counterexample checking is a kernel direct-decision rule and does
not depend on the producer’s model explanation.

### 4.5 SMT Degradation

- `unsat` is only a `ProducerHint` (for example, an SMT-LIB script or unsat core), not `Proved`.
- Before proof-producing adapters are available, the arithmetic fragment uses kernel direct-decision
  rules (structural equivalence, constant folding, βδι reduction) and registered proof-library
  entries; SMT’s `unsat` must not independently trigger `Proved`.
- `sat` is checked by §4.4; failure to verify it yields `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; it must not be downgraded to an internal error.

**Behavioral change**: programs that currently pass by relying on bare `unsat` will become
`Unproven` (E4023). This is a class D behavioral change requiring user adjudication, baseline
regeneration in the same commit, and item-by-item corpus classification. This is the cost of
“trustworthiness,” not a defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode/interpreted execution and return `Bool`;
they are not proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is retained only as a
**migration-period compatibility mechanism**:

- Legacy code/migration period: `Bool` proof functions are registered as known trust assumptions
  (interpreter/IR/code generation are in the trust surface), and this is stated explicitly in
  RFCs/documentation;
- New code: proof functions return propositions rather than `Bool`, and the kernel checks the proof
  term; the interpreter is not in the trust base;
- Migration interface: `Bool` functions may be bridged at the boundary into proof terms via
  `decide`/reflection, but the bridge itself must be audited;
- Do not provide a silent path where “the kernel did not prove it, but the function returned true.”

### 4.7 Axiom Libraries

- Axioms must be registered in a library’s manifest with a content hash; certificates reference
  `(LibraryId, AxiomId)`;
- Builtin libraries (Int linear arithmetic, units, protocols) are ordinary `LibraryRef`s and must
  not hardcode trust roots;
- Environmental axioms (file system/network/DB) are explicit “contracts with the world”; proofs are
  relative to contracts; runtime monitoring/contract tests provide a fallback;
- More axioms mean a larger trust surface; keep the kernel small and split axiom libraries by domain
  so that they are auditable and replaceable.

### 4.8 Trust-Base Inventory

Stage 1 trust base:

| Item                              | Trust status                   | Description                                                                                                                  |
| --------------------------------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                           |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel’s direct-decision rules                                                                                   |
| Construction of Γ/State           | Trusted                        | Comes from type checking; boundary injection requires auditing                                                               |
| Proof-function interpreter        | **Known trust assumption**     | Removed in Stage 2                                                                                                           |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; its implementation, translation, and assumptions may be promoted after verification/auditing |
| Backend/runtime                   | Outside the proof scope        | System-level work requires translation validation (a separate design)                                                        |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass of the form
`SMTResult::Unsat => Ok(())` is a failure; proof-function trust assumptions must be explicitly
registered in documentation/code comments.

**Trust is relative**: being outside the `TCB` does not mean “unreliable.” A producer can be
promoted to trusted if its implementation, the translation from program obligations to its logic,
and its assumptions are verified/audited and included in the TCB. The default is not to promote it
because the cost of validating Z3 + translation + quantifiers/floats/arrays/nonlinear assumptions
greatly exceeds the cost of checking certificates; this is a TCB-size tradeoff, not a denial of
SMT’s strength. Code authors/generators, specification authors, and producers make three different
claims: code vs. specification, specification vs. intent, and producer vs. certificate; the kernel
is responsible only for the last category. Code authors/generators are the primary source of bugs,
specification authors are the source of intent drift, and producers are the source of automation
errors; these are blocked respectively by verification, human confirmation, and kernel certificates.
Saying that a producer is outside the TCB does not mean that symbolic reasoning itself is
untrustworthy—if its implementation, translation, and assumptions are verified, it can enter the
TCB; the default is a cost tradeoff.

### 4.9 Kernel Shape Under Π/Σ

Complete Π/Σ changes the kernel’s shape: the kernel is no longer merely a “step replayer,” but a
**dependent type checker**.

- Proposition = type; proof = term; `Kernel::check(Γ, term, type, signature)` performs type checking
  (parameter order per RFC-011c §5.8).
- `LogicSignature` remains the **axiom/library interface**: classical axioms,
  quotient/extensionality, SMT lemmas, and environmental contracts; it is not the whole type theory.
- `Certificate`/`ProofStep` are **transitional forms**: used to replay steps from external
  lemmas/axiom libraries; proofs internal to Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic: encode propositions and proofs using dependent types, or
  represent them as an independent judgment + proof term; both are checked by the kernel.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; make `Refined` the predicate/refinement layer;
  reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

Decision: **do not add keywords**. Specifications use only existing constructs; see §5.1a for the
three rules, two general conventions, and review gate.

### 5.1a Intuition and Rule Budget

**Intuition = rule compression + predictable composition + explainable errors.** This is not about
“resembling natural language” or “writing less”; it means that after learning a small number of
rules, users can predict previously unseen combinations.

The basic specification surface has only three rules and two general conventions:

| Category     | Contents                                                                                                                                                                                                     | Form                                                                                                 |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family, whose body is a type expression; records and propositions are both type expressions, and `Type` unifies them          | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function returning a proposition type                                                                                                                                                           | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = parameter type; postcondition = return type                                                                                                                                                   | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Uppercase types, lowercase functions (the mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                                       | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept, one form; retain only the canonical form. Synonyms/aliases are marked `legacy`; unnecessary ones are deleted directly in the implementation rather than retained indefinitely for compatibility | The concrete list is determined by the P0.7 matrix in §10.2c                                         |

“Necessary” includes only: released contracts/ABIs, existing-corpus migration, and external
toolchains; everything else is deleted directly. Deletions are registered as class D/breaking
changes, with the baseline regenerated in the same commit.

There is no additional specification-specific syntax: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see D12 in §9.8); loop invariants
use refinement variables; proofs are functions, not a separate proof language.

**Advanced rules are isolated** (business-specification authors need not memorize them):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general-purpose runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading; the compiler infers it, and the basic specification does
  not require it to be written manually.
- `Terminates`/resource protocols and similar constructs belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Any new syntax proposal must answer:

1. Which rule is added? Which old rule is removed? Adding without removing = rejection.
2. Is this local desugaring of an existing rule? Introducing new semantics = not a syntax
   optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After learning the rules on one page and three examples, can a new user write a fourth domain?
   After AI receives 3–5 in-context examples, what are its syntax/semantic pass rates?
5. Can an error message state the violated general rule + minimal counterexample + fix in one
   sentence?

**Known costs**:

- Every named specification requires two lines: a proposition type + a proof function; tooling sugar
  (snippets/formatters) may hide the boilerplate but must not change syntax.
- The body of `Type = { ... }` is a record or a proposition depending on its contents
  (fields/expressions); these are two forms of type expression, not two rules; a canonical format
  aids readability.
- Refinement parameters repeat value names (`PositiveFloat(dt)`); this is the general rule
  “refinement = type family applied to a value,” not a special case; library aliases/diagnostics can
  reduce the burden.

**Metrics**: time to write a specification for the first time, correctness rate when predicting a
fourth domain, number of help searches, and error rate; AI syntax/semantic pass rate, token count,
and repair rounds. Do not use “looks good” as acceptance.

### 5.2 Equivalence Kinds and Scope

| Kind                      | Specification                              | Automation                         |
| ------------------------- | ------------------------------------------ | ---------------------------------- |
| Observational equivalence | Same input, same output for pure functions | Symbolic execution/SMT/induction   |
| Trace equivalence         | Same/refined IO interaction sequence       | Session logic/coinduction; Stage 6 |
| Refinement                | impl behavior ⊆ spec behavior              | Relational Hoare; Stage 4          |
| Translation validation    | source ≡ IR ≡ machine                      | Compiler backend; system level     |

Choose one of three scopes: universal/bounded (business domain)/property. Stage 4 begins with **pure
functions + bounded/structural induction**; universal equivalence is extended after induction
templates mature.

### 5.3 Business Templates

| Business              | Specification                                                   | Type-system lever                                    |
| --------------------- | --------------------------------------------------------------- | ---------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`         | Permutation-group action/quotient types; Money units |
| Discount/pricing      | `discount` is monotone and nonnegative; total remains unchanged | Refinements/intervals; units                         |
| Inventory             | Inventory ≥ 0; deductions do not exceed available quantity      | Refinements/boundaries; DB transaction protocols     |
| Reconciliation        | Sum of line items = summary; order-independent                  | Permutation invariants; Σ records                    |
| Permissions/protocols | Operation sequences conform to the protocol                     | Resource/protocol types (Stage 6)                    |

### 5.4 Specification Cost

- Top-level specifications cannot be omitted: use a reference implementation, pre/postconditions, or
  properties; external parties may draft them, but people confirm them;
- Do not annotate every line of code; add only a small amount at **loop invariants/call
  contracts/resource protocols**;
- Specification line count, automatic-proof ratio, and verification time are product metrics;
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logical formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specification can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement depends on a trusted backend; translation validation moves the
backend out of the trust base (by validating each compilation step rather than proving all of LLVM).
This is L2’s second use and a prerequisite for system-level design.

## 6. IO and Resources (Stage 6)

### 6.1 Resource Types

IO is not “flattening interactions into values.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` declares not only “returns String” but also resource state, the next protocol
step, and the payload’s domain. A value is merely a projection of one protocol step.

### 6.2 Resource Hoare

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources can be composed
```

- Linear/affine: `File` uses Move; shared handles copy and release according to the Dup/Drop
  contracts of library types;
- Protocols: `use-after-close`, `double-close`, and `read-after-close` are type errors;
- Σ/records: dependencies/witness erasure for resource fields follow RFC-027 §14.

### 6.3 Environmental Axioms and Monitoring

- File-system/network/DB semantics do not belong in the kernel; they are registered as axioms in
  `libraries`;
- The proof conclusion is “if the environment obeys the contract, then the program trace satisfies
  the specification”;
- Unprovable environmental assumptions use runtime monitoring/contract testing as a fallback; proofs
  and monitoring complement each other;
- Axioms must not be hidden in the compiler; every environmental contract has a hash, is
  replaceable, and is auditable.

### 6.4 Concurrency

- `spawn` and shared library values require task scopes, dependencies on Future results, cross-task
  capabilities, and extensions involving session types/dependy-guarantee (rely-guarantee)/separation
  logic;
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; implement
  them last in Stage 6;
- First support sequential execution, a single resource, and finite states; then add multi-resource
  frame rules; finally add concurrency.

§7 has been deleted (do not introduce an LLM/external-generator framework); subsequent numbering is
retained to avoid reference drift across documents.

## 8. Compiler Architecture and Stages

### 8.1 New Stages

RFC-039’s stage table is exhaustively enumerable. This design requires:

| Stage                   | Purpose                                                                         | Ownership           |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates in the kernel; produce Proved/Disproved/Unproven            | L2 semantics        |
| ProofExecution          | Execute proof functions (Stage 1); merge into the kernel in Stage 2             | L1/L2 orchestration |

Whether to add a `Stage` variant depends on the topology of `Stage::ALL`/`ProgramKind::stages()` and
the obligation ledger; it must not be wired manually (RFC-039 §stage contracts). In Stage 1,
certificate checking may be placed after TypeCheck and before ProofExecution; enumerate it as a
distinct stage in Stage 2.

### 8.2 Obligation Ledger

- Determine by surveying `TypeCheckResult` fields whether certificates/obligations are cross-stage
  outputs or in-tree facts;
- Every new field must also be registered in `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table; otherwise `check-obligations.py` will fail;
- Stage 1 does not place certificates in `TypeCheckResult` (there is no cross-stage consumer);
  certificate checking occurs within the sema tree to avoid ledger bloat;
- Register caching/cross-module export for Stage 4 as an obligation.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps;
- Support navigation from “why does this branch not pass?”;
- Do not display tactic state;
- Diagnostics use the same source as E4018/E4023 and do not create a separate system;
  diagnostics/obligations/proof status are part of compiler UX, not an LLM/external-generator
  framework. CI acceptance is by sha; failures cannot be merged.

### 8.4 Caching and Incremental Processing

- Cache certificates by `signature_hash` + proposition + Γ hash;
- Do this in Stage 4; Stage 1 only guarantees kernel checking and does not cache;
- Cache invalidation must be conspicuous; “roughly compatible” is not acceptable.

## 9. RFC Revision Package

### 9.1 Principle: Revisions First, Additions Second

- If a correction can be made in place within an existing RFC, revise that RFC;
- Add an RFC only for a “new language surface/new semantic object”;
- Prefer **sub-RFCs** (027c/011c) for additions rather than opening another top-level RFC;
- Every RFC revision must provide its basis, counterexamples, and status; the SPEC is not the basis
  (RFCs are upstream of the SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Degradation, Proof Functions

| Provision                            | Current state                                                      | Revision                                                                                                                                                       |
| ------------------------------------ | ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check` inputs            | Three arguments (signature, certificate, proposition)              | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` references only variables in Γ                                                          |
| §4.2 `ProofStep.context`             | The certificate carries Γ, which is not reconciled with the real Γ | Delete the field; `GammaVar` must match an entry Γ; certificates provide no assumptions                                                                        |
| §4.1 `CheckVerdict`                  | Risk of coexisting with the current `ProofResult`                  | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; a single failure algebra                                                        |
| §8.1 Prohibition of `Unsat ⇒ Proved` | Already written                                                    | Retain it; acceptance is covered by §8.7                                                                                                                       |
| §8.3 Proof-producing adapter         | Design                                                             | Implement in Stage 2; in Stage 1, `unsat` is only a `ProducerHint`, and missing certificates yield Unproven (B approved)                                       |
| §4.3 Proof functions                 | One class of proof term                                            | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is migration-period compatibility only, with trust assumptions explicitly registered |
| §8.4 Budget/replay                   | Design                                                             | A hard kernel replay-step limit is independent of producer budgets; exceeding it yields Unproven                                                               |
| §4.1 `SortSpace`                     | Binary Proof/Data                                                  | Three-valued Data/Proof/TypeLevel + space templates; report an error if unresolved                                                                             |
| §13/§14 Erasure/Σ                    | Certificate/q=0/witness; per-family space                          | proof term/TypeLevel erasure; space templates + TypeLevel fields                                                                                               |

**Item-by-item list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved B, and the body of RFC-027 has been updated according to the list;
code fixes belong to P2 (P2-05) and the parallel track D.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Provision              | Current state                                                                | Revision                                                                                                                                                                                       |
| ---------------------- | ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Numeric width          | `Int(w)` exists, but arithmetic/dispatch are width-insensitive               | The core recognizes only the `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules come from the numeric-library signature/axioms; verification code defaults to explicit widen |
| Implicit conversion    | Assignment sites permit Int→Float; mixed arithmetic widens to Float(64)      | Verification code forbids implicit conversion; use explicit `widen`/`to_float`; narrowing must be checked                                                                                      |
| Operator types         | Whitelist fast paths + interface table                                       | Operator domain/codomain/overflow are written into axioms; the type checker uses axioms rather than hardcoded widening tables                                                                  |
| Path join              | `FlowSensitiveGamma` has no join                                             | RFC-027 §12 adds join/disjunctive refinements, or the criterion for path splitting                                                                                                             |
| Unknown types          | `TypeRef("?")` fallback                                                      | Unknown types in verification code produce an error/Unproven; boundaries (FFI/reflection) define contracts                                                                                     |
| Exhaustive obligations | Obligations are selectively generated by syntactic position and known values | RFC-027 §3.4: shapes that cannot be handled yield `Unproven` and must not be skipped                                                                                                           |
| SMT translation        | `/` and `%` are translated to SMT-LIB `div` and `mod`                        | RFC-027 §8.3: translation must be faithful per operator; inconsistent operators are not translated                                                                                             |
| Units/quotient types   | None                                                                         | L4 domain libraries, outside the RFC-011 core; the type layer provides tags/dimension parameters                                                                                               |

**Note**: the A/B numeric-policy choice (strict nominal versus an explicit widening lattice) is a
class D decision requiring user adjudication; first provide red-state data through the type-leak
audit.

The coordinated design of the width lattice and conversions is in the
[B1 design draft](./numeric-widths.md), with the pending decisions concentrated in its §16.

### 9.4 RFC-039: Stages, Obligations, Architecture

| Provision              | Current state                      | Revision                                                                                                                                                    |
| ---------------------- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage table            | 12 stages; no certificate checking | Add candidates `VerificationElaboration`/`CertificateCheck`, or explicitly locate certificate checking within TypeCheck                                     |
| Obligation ledger      | `TypeCheckResult` field survey     | If certificates/obligations cross stages, register them in `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep them in-tree in Stage 1 where possible |
| LSP capability routing | Existing semantic index            | Add a read surface for obligations/counterexamples/failed certificate steps; use registration/consumption tests                                             |
| ProgramKind/Stage::ALL | Exhaustive enumeration             | New stages must add variants and update topology/skip reasons; manual wiring is forbidden                                                                   |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Provision       | Current state                                           | Revision                                                                                       |
| --------------- | ------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Ownership model | Move/Dup/borrow tokens, SMT back edges                  | Add resource logic/protocol types (Stage 6); ownership becomes a resource predicate            |
| IO/FFI          | No resource protocols                                   | Add handles/protocols/environmental axioms; `unsafe` boundary contracts                        |
| Concurrency     | spawn/shared library values and Future-result protocols | Add task scopes, cross-task capabilities, and explicit dependencies; implement last in Stage 6 |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add forms for adversarial testing of certificates/the kernel, mutation testing, and
  testing coverage certificates to the test specification;
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses `UnprovenReason::BeyondKernel` wording and does not add a new
  code-table entry;
- If a new code is necessary, it must be synchronized with `locales/zh.json`/`locales/en.json` and
  the generator; that is outside this design stage.

### 9.7 Sub-RFC-027c: L2 Relational Specifications

**Why it is needed**: L2 needs a new **semantic object** (inter-program relations/proof
obligations), but **does not need new keywords**; the surface uses existing `Type`
families/refinements/proof functions and must not be inserted into RFC-027’s “compile-time
predicates” body. The sub-RFC preserves RFC-027’s contract stability.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords);
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation);
- Universal versus bounded versus property;
- Interfaces with State/Hoare/the certificate kernel;
- Relationship to translation validation/the backend (interfaces only; no backend implementation).

**Decision**: the user selected B (revision + sub-RFC-027c). **Alternative A** (adding a chapter to
RFC-027) was discussed and rejected.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                                             | Options                                                                 | Recommendation                                                                                                                 | User adjudication required?               |
| --- | -------------------------------------------------------------------- | ----------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------- |
| D1  | Whether `Kernel::check` receives Γ                                   | Receive/not receive                                                     | Receive                                                                                                                        | Yes (semantic RFC revision)               |
| D2  | Numeric-width policy (P1/numeric library)                            | A strict nominal/B explicit lattice/C status quo                        | A (verification code) + B library; the core provides only type constructors; see the [B1 design draft](./numeric-widths.md)    | Yes (B1 §16 pending; does not block A-01) |
| D3  | Path join                                                            | Disjunctive join/path split                                             | Disjunctive join by default, path split as fallback                                                                            | Yes (design choice)                       |
| D4  | Stage 1 trust in proof functions                                     | Bool execution/require proof term                                       | Migration-period Bool compatibility + explicit registration; new code uses proof terms                                         | Yes (trust assumption)                    |
| D5  | L2 carrier                                                           | 027c/merge into 027                                                     | **Decided: B (027c)**                                                                                                          | Decided                                   |
| D6  | Top-level specification form                                         | Endpoint equality/parameter + return refinement/both                    | Start with endpoint equality + postcondition refinement                                                                        | Yes (semantic choice)                     |
| D7  | SMT degradation                                                      | Degrade immediately/wait for adapter                                    | Measure first (P2-09), then degrade                                                                                            | Yes (class D)                             |
| D8  | Whether certificates cross stages/are cached                         | Stage 1 in-tree/directly cross-stage                                    | Stage 1 in-tree, Stage 4 caching                                                                                               | No (engineering)                          |
| D9  | Π/Σ core carrier                                                     | 011c/040/merge into 011                                                 | **Decided: A (011c)**                                                                                                          | Decided                                   |
| D10 | Order of Π/Σ core and verification layer                             | Core first/parallel prototype/later migration                           | **Decided: parallel (A/B/C)**                                                                                                  | Decided                                   |
| D11 | SMT trust policy                                                     | Small kernel + certificates/validated solver + translation/hybrid       | A small kernel + certificates (default); B/C later                                                                             | Yes (TCB tradeoff)                        |
| D12 | Whether to add keywords to the specification surface                 | Add theorem/requires/ensures/Prop/by / use only existing constructs     | **Decided: no new keywords** (Type families/refinements/proof functions)                                                       | Decided                                   |
| D13 | Semantics of integer `/` and `%` for negative operands               | Both truncate toward zero/both floor/preserve status quo and specify it | Preserve current behavior and specify it; the verification layer explicitly rewrites and translates according to each semantic | Yes (not specified by SPEC)               |
| D14 | Diagnostic code for the hard termination-well-foundedness obligation | Reuse E4021/general `Unproven` code/new code                            | Reuse E4021                                                                                                                    | Yes (implementation round)                |
| D15 | Whether to retain RFC-027 §11 automatic dispatch                     | Retain as a design goal/delete and unify into §3.4                      | Delete automatic dispatch; runtime checks are handled by explicit construction                                                 | Yes (class F)                             |

**Boundary of D2**: the Π/Σ core treats only `Int(w)`/`Float(w)` as distinct type constructors and
provides reducible `Nat`/`Int` and `add`/`mul` terms to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules come from the numeric library’s `LibraryRef`/axioms;
the core does not implement an arithmetic decision procedure. D2 belongs to P1 type precision and
does not block A-01.

### 9.9 Sub-RFC-011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an incremental extension of RFC-011’s existing
“generics/value dependence” body. Merging it would make 011 less readable and harder to review.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, and erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activation of `DepFn`; reuse of Σ
  records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                          | Assessment                                                                                                                   |
| ------ | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| A      | Revise RFC-011 + add sub-RFC-011c | Recommended; follows the same logic as 027c; 011 retains the generics/value-dependence body, while 011c carries the Π/Σ core |
| B      | Add a new top-level RFC-040       | Clean but creates a new top-level RFC and overlaps with 011’s authority                                                      |
| C      | Merge everything into RFC-011     | Overloads 011 and makes review difficult                                                                                     |

**Decision**: A (011c). As with 027c, 011 retains the generics/value-dependence body, while 011c
carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: one declarative sentence per item; check when complete; IDs are used for commits/issues;
design rationale is in §1–§9, and stage details are in §10.1–§10.10. Completion = deliverable +
corresponding tests/documentation + passing gates; acceptance details are not repeated here.
Progress: 29/76 (P0-00 through P0-03, A-01 through A-10, B-01 through B-05, C-01 through C-04, D-01,
D-02, D-03, M1, M2, and M3 are complete).

#### P0 Contracts and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The decision boundaries for D1–D12 are in §9.8.

#### A Π/Σ Core (P0.5/P0.6)

- [x] A-01 Define the core Term/Type/Context/Proof representations.
- [x] A-02 Implement Π/Σ/universe/cumulativity checking.
- [x] A-03 Implement defeq (βδι/η/recursors).
- [x] A-04 Implement bidirectional elaboration/metavariables/implicit arguments.
- [x] A-05 Connect the `DepFn`/`MonoType`/HM migration interface.
- [x] A-06 Build Π/Σ core tests and corpora.
- [x] A-07 Implement inductive families/recursors/pattern matching.
- [x] A-08 Implement proof terms/`space`/erasure.
- [x] A-09 Move termination/positivity/universe checking into the kernel.
- [x] A-10 Run adversarial/mutation testing.
- [ ] A-11 Connect the core to production: a source-level subset passes through elaboration into the
      core and returns to the IR; the three prototype modules `src/middle/dep_core`, `dep_bridge`,
      and `verification` receive production positions according to the 01-architecture
      responsibility table.
- [ ] A-12 Adjudicate and implement the core integer representation (RFC-011c Q13).
- [ ] A-13 Migrate and remove legacy paths (RFC-011c §5.10).

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification–Implementation Reconciliation/Basic Usability (P0.7)

- [x] B-01 Make generic constraints work end to end (record fields/cross-module/nested).
- [x] B-02 Implement record patterns and exhaustiveness checking.
- [x] B-03 Absorb GATs/conditional types/type families/Σ into 011c.
- [x] B-04 Delete unnecessary legacy aliases.
  - The remaining C5/C7/C8/C11 are semantic migrations rather than aliases; track them in #632;
    functionality takes priority, and migration proceeds by stage.
- [x] B-05 Establish a canonical format and example corpus.

#### Milestone M3

- [x] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [x] C-01 Run an obligation-generation/kernel-skeleton prototype over the existing subset.
  - The prototype is in `src/middle/verification/`: specification → obligation → producer candidate
    → kernel checking → three-valued verdict; proof-item checking reuses `dep_core::Kernel` and does
    not connect to the production decision path.
- [x] C-02 Verify the three specification rules in the prototype.
  - The three rules are verified in core-term form (record/type family, proposition-typed proof
    function, and pre/postcondition as parameter/return type); elaboration from surface syntax to
    core terms belongs to P1/P2, and the prototype does not pretend to be connected.
- [x] C-03 Build red-state type-leak use cases.
  - The four leak classes (width/join/unknown/proof trust) remain in
    `tests/integration/type_leak_audit.rs` at the manual tier; the red-state data supports class D
    adjudication and P1/P2 fixes, and the default suite is unaffected.
  - The numeric policy (§9.3) and unknown boundary (§3.3) are class D adjudication points; this item
    only supplies adjudication data and does not change the production decision path.
- [x] C-04 Build a diagnostic/proof-status interface prototype.
  - `ProofState`/`ObligationView` reuse E4023/E4018 without adding code points; failure diagnostics
    include the proposition, reason, and location.

#### D Exhaustive Obligations (Current Pipeline, Parallel)

The track letter is unrelated to error types. This track changes only obligation generation and
decisions in the current pipeline and does not depend on the Π/Σ core.

- [x] D-01 Build red-state use cases for lost obligations.
  - The six shapes in §1.2.6 and the translation infidelity in §1.2.7 are recorded in
    `tests/integration/type_leak_audit.rs`; unfixed shapes remain at the manual tier and move into
    the default channel once green; this item only supplies criteria and does not change the
    production decision path.
- [x] D-02 Generate obligations at every expression position; shapes that cannot be handled yield
      `Unproven` and must not be skipped.
  - Unified expression traversal covers control flow and compound expressions; argument obligations
    that cannot be formalized report E2031, and syntactic-position auditing has moved into the
    default channel.
- [x] D-03 Obligations with unknown values or multiple free variables must not be skipped: failure
      to decide yields `Unproven`.
  - Unknown values and multivariable symbolic constraints continue into three-valued decisions; when
    the Curry outer layer or imported calls cannot be aligned, conservatively report E2031, while
    valid refinement evidence continues to pass; loop-exit validation remains handled by D-05.
- [ ] D-04 Refined-variable self-loops: revalidate the variable’s own type constraint after
      assignment.
- [ ] D-05 Validate loop invariants as a whole at the exit (back edge, `break`); do not assume the
      invariant inside the loop body.
- [ ] D-06 Make termination obligations fail-closed: explicitly judge measures on `while true`; both
      well-foundedness and decrease must be `Proved`, and measures are judged per path.
  - The hard well-foundedness obligation is a user-visible behavioral change (classes D/F) and
    requires user adjudication before implementation; `explicit_termination_measure.yx` is rewritten
    accordingly.
- [ ] D-07 Add per-operator faithfulness dual tests for SMT translation; do not translate unfaithful
      operators.
- [ ] D-08 Regenerate corpus/IR baselines and register behavioral changes by semantic-correction
      route.

#### P1 Type Precision

- [ ] P1-01 Fix numeric widths and operator-result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path-join disjunctions.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type use cases and move them from red to green.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interface.
- [ ] P2-02 Integrate proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Integrate LogicSignature axioms/libraries.
- [ ] P2-04 Integrate Γ/Assumption/ModelCheck.
- [ ] P2-05 Degrade SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forgery/tampering/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.
- [ ] P2-08 Proof-producing adapter: register rules such as `linarith` in the signature and expand
      `unsat` into replayable steps.
- [ ] P2-09 Measure the impact of SMT degradation: list obligations in the current corpus that pass
      solely through SMT implication (D7’s “measure first”).

#### P3 Path State

- [ ] P3-01 Integrate the three State projections.
- [ ] P3-02 Add branch joins/disjunctions.
- [ ] P3-03 Integrate loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classification corpus tests.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface (including quantified and bound-variable
      forms in predicate bodies, and the implementation status of RFC-027 “syntax”).
- [ ] P4-02 Write reference/optimized implementations.
- [ ] P4-03 Implement pure-function/bounded/structural-induction checking.
- [ ] P4-04 Pass one business-equivalence theorem end to end.
- [ ] P4-05 Measure specification line count/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice runs on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare/frame rules.
- [ ] P6-03 Build environmental axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource→multi-resource→concurrency tests.
- [ ] P6-05 Build rejection use cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a system-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build a canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof status.
- [ ] X-03 Build example corpora and toolchain examples.
- [ ] X-04 Integrate CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review the rule budget after each stage.

### 10.1 Stage Summary

| Stage                                           | Tasks                                                                                                                                                                                            | Dependencies  | Acceptance                                                                                                                                             | Risk                   |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------- |
| P0 Contracts and measurement                    | Finalize this document; type-leak audit red-state use cases; RFC-027c/011c revision drafts                                                                                                       | —             | Decision table D1–D15 has conclusions; audit has a failure list/classification                                                                         | Decision delays        |
| P0.5 Π/Σ core skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interface                                                                                                              | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus-migration classification                                                       | Largest work unit      |
| P0.6 Inductive families/proof terms/termination | Inductive families/recursors/proof terms/termination/positivity/erasure                                                                                                                          | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                                     | Research grade         |
| P0.8 Exhaustive obligations (parallel track D)  | Current pipeline fail-closed: obligation locations, unknown values, multiple free variables, self-loops, loop-exit validation conditions, hard termination obligations, faithful SMT translation | —             | Red-state use cases turn green; valid programs have no regressions (or each receives class D adjudication); baselines regenerate in the same commit    | Destructive            |
| P1 Type precision (on the Π/Σ core)             | Numeric widths/implicit conversions/path joins/unknown; red→green; baselines                                                                                                                     | P0.5, D2/D3   | Red-state use cases turn green; valid programs have no regressions (or each receives class D adjudication); numeric widths follow the library strategy | Destructive            |
| P2 Kernel (dependent checker)                   | proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom libraries; SMT degradation; adversarial testing                                                 | P0.5/P0.6, P1 | proof-term type checking; forgery/unregistered axioms rejected; no bypass to Proved                                                                    | Larger trust surface   |
| P3 Path state                                   | State/join; branch disjunctions; loop-invariant interface; integration with P1/P2                                                                                                                | P1, P2        | Refinements survive after an `if`; loop invariants are checkable; corpus has zero drift or is classified                                               | State explosion        |
| P4 L2 slice                                     | Type families/refinements/proof functions; ref/opt; pure functions + bounded/structural induction; certificate kernel; metrics                                                                   | P2, P3        | One business-equivalence theorem passes; specification line count/automatic-proof ratio/verification time measured                                     | Specification cost     |
| P6 IO/resources                                 | Resource types/protocols/frames/environmental axioms; sequential single-resource→multi-resource→concurrency                                                                                      | P2, P3        | Type errors such as use-after-close are rejected; environmental contracts are auditable                                                                | Concurrency is hardest |
| P7 Domain libraries                             | Business (Money/permutations)/system (resources)/simulation (tensors/units/conservation)                                                                                                         | P4, P6        | One vertical slice per domain; metrics measured                                                                                                        | Scope creep            |

### 10.1a Parallel Tracks (Decided)

D10 selects parallelism. The tracks are as follows (track D was added after the obligation-loss
audit on 2026-12-12):

| Track                                                         | Contents                                                                                                                                                            | Start/End | Merge point                                        |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | -------------------------------------------------- |
| A Π/Σ core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                                                                                      | P0 →      | M2 core MVP                                        |
| B Specification–implementation reconciliation/basic usability | Generic constraints/record-pattern usability; absorb GATs/conditional types/type families/Σ                                                                         | P0 →      | M1 boundary; M3 basic usability                    |
| C Verification-layer prototype                                | type-leak audit; kernel skeleton; L2 specification draft; prototype over the existing subset                                                                        | P0 →      | Move to the kernel after M2/M3; M4 L2 slice        |
| D Exhaustive obligations                                      | Current pipeline fail-closed: exhaustive obligation generation, self-loops, loop-exit validation conditions, hard termination obligations, faithful SMT translation | P0 →      | Does not depend on A/B/C and may land before P1/P2 |

Merge points:

- M1: the decision boundaries for D1–D12 are in §9.8; D2 belongs to the P1 numeric-library strategy;
- M2: the Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and track C moves to the core;
- M3: basic usability (generic constraints/record patterns) passes; A/B are aligned;
- M4: the kernel + L2 slice runs on the core.
- Track D has no milestone: each item is merged directly into the current pipeline, and categories 5
  and 6 in `tests/integration/type_leak_audit.rs` turn green accordingly.

The tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring a
“spec-only feature” into a merge.

P5 has been deleted (do not introduce an LLM/external-generator framework); P6/P7 numbering is
retained.

### 10.2 P0: Contracts and Measurement

Deliverables:

- This document (design outline), finalized;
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
3. Definitional equality (βδι/η/recursors); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit arguments/error messages;
5. Tests: dependent functions/pairs, universes, defeq; classify existing-corpus migration.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; existing corpora are not broken (or each break receives adjudication).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursors/pattern matching (Vec/Eq/Fin/List);
2. proof term / `space` / proof irrelevance / erasure;
3. Move termination/positivity/universe checking into the kernel;
4. Interface with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursors work end to end; proof-term checking;
termination/positivity/erasure criteria; adversarial testing.

### 10.2c P0.7: Specification–Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every type-system spec feature × specification section × implementation
   location × test × target stage;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps;
3. Record patterns: parser/checker/exhaustiveness; build from zero to usable;
4. GATs/conditional types/type families/Σ: absorb into 011c; explicitly defer/delete what cannot be
   absorbed;
5. Rules: 011c does not add spec-only features; every feature has an implementation and acceptance
   plan.
6. Canonical/legacy/deletion: define one canonical form per synonym/alias; delete unnecessary legacy
   forms; register deletions as class D.

Acceptance: complete matrix; generic constraints/record patterns pass end to end; GATs/conditional
types/type families/Σ have destinations; no spec-only features.

### 10.2d P0.8: Exhaustive Obligations (Parallel Track D)

Before the kernel lands, the current pipeline must report an error whenever it cannot handle an
obligation. This track changes only obligation generation and decisions in the current pipeline and
does not depend on the Π/Σ core.

Tasks:

1. Generate obligations at every expression position; shapes that cannot be handled yield
   `Unproven`;
2. Do not skip obligations with unknown values or multiple free variables;
3. Refined-variable self-loops: revalidate after assignment;
4. Validate loop invariants as a whole at the exit (back edge, `break`), without assuming the
   invariant inside the loop body;
5. Make termination obligations fail-closed: explicitly judge measures on `while true`; both
   well-foundedness and decrease must be `Proved`, and measures are judged per path;
6. Add per-operator faithfulness dual tests for SMT translation; do not translate unfaithful
   operators;
7. Regenerate corpora and IR baselines, and register behavioral changes by semantic-correction
   route.

Acceptance: categories 2, 5, and 6 in `type_leak_audit.rs` turn green without changing their
assertions; control programs still report their original diagnostic codes; programs that previously
complied with the specification have no regressions (corpus that passed because obligations were
skipped is classified item by item, with class A fixed and class D/F adjudicated first); the hard
termination obligation lands after user adjudication, and `explicit_termination_measure.yx` is
rewritten as a positive example with a lower-bound refinement plus negative examples.

### 10.3 P1: Type Precision (on the Π/Σ Core)

The implementation locations for numeric widths and implicit conversions follow the
[B1 design draft](./numeric-widths.md); the core treats only `Int(w)`/`Float(w)` as distinct type
constructors (§9.8’s D2 boundary) and does not implement an arithmetic decision procedure.

Tasks:

1. Numeric widths: `Int32+Int64` in both orders, `Int32*Int32`, `Mod`, `Float32+Float64`, and
   `Int+Float`; move from red to green;
2. Implicit conversions: Int→Float at assignment sites; explicit `widen`/`narrow`;
3. Path join: `y = if x > 0 { x } else { -x }` followed by `y >= 0`; disjunctive join or path
   splitting;
4. Unknown: `TypeRef("?")` yields an error/Unproven in verification code; FFI contracts;
5. Nominal: `UserId`/`OrderId` and mixing `Int`/`Count`.

Acceptance: every red-state use case moves from red to green; valid programs have no regressions
(class D adjudicated item by item); corpora/IR baselines regenerate in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. Kernel = dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` as the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environmental contracts);
3. Retain `Certificate`/`ProofStep` as a transitional form for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation testing: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/over-budget; removing the kernel must fail.

6. Proof-producing adapter (P2-08) and measurement of SMT-degradation impact (P2-09).

Acceptance: proof-term type checking; forgery/unregistered axioms rejected; no bypass to `Proved`;
SMT conclusions do not constitute Proved; RFC-027 §8.3/§8.7 updated; class D behavioral changes
adjudicated.

### 10.5 P3: Path State

Tasks:

1. Unified reading of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunctions; kill/barrier rules;
3. Loop-invariant interface (supplied by people/tools; the compiler does not guess);
4. Integration with Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements survive joins; obligation generation is exhaustive, and shapes that cannot
be handled yield `Unproven`; loop invariants are checkable; unknown is not treated as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimum specification surface (Type families/refinements/proof functions; no new keywords),
   including quantified and bound-variable forms in predicate bodies;
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure-function/bounded/structural-induction proofs;
4. proof-term/certificate kernel checking;
5. Metrics: specification line count/automatic-proof ratio/verification time.

Acceptance: one business-equivalence theorem passes; failures provide counterexample/obligation
diagnostics; nothing is silently accepted.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare/frame rules;
3. Environmental axiom library/runtime monitoring;
4. Sequential single-resource→multi-resource→concurrency.

Acceptance: use-after-close/double-close/protocol ordering is rejected by types/proofs;
environmental contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- System: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Each domain implements only one vertical slice; “complete domain library” is not stage acceptance.

### 10.10 Do Not Do These Now

- Lean’s mathematical library/tactic ecosystem/full mathlib (this is not a general theorem prover);
- Complete IO/concurrency Hoare logic (Stage 6);
- Core implementations for groups/quotient types/units/physics/simulation (touch them only while
  building domain-library slices);
- Native backends/translation validation (separate system-level design);
- Mathematical formalization not required for program verification.
- Do not introduce an LLM/external-generator framework; code/specifications/proofs generated by LLMs
  or tools are merely external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel Soundness

| Test                                                           | Expected                            |
| -------------------------------------------------------------- | ----------------------------------- |
| Tampered certificate-step conclusion                           | Unproven                            |
| Mismatched proof-term type                                     | Unproven                            |
| Unregistered axiom/library entry                               | Unproven                            |
| Replaced signature_hash                                        | Unproven                            |
| Unregistered rule                                              | Unproven                            |
| Certificate carries a fake Γ / Assumption is not in the real Γ | Unproven                            |
| Sat model does not satisfy the negated proposition             | Unproven (must not be Disproved)    |
| Exceeds the replay-step limit                                  | Unproven                            |
| Valid certificate                                              | Proved, with reproducible `checked` |

Adversarial tests must include “red-to-green” evidence; removing the kernel must cause failure
(mutation testing).

### 11.2 Type Precision

- Numeric: both operand orders, widths, mixed types, `Mod`, and `Float32/Float64`;
- Path: disjunctions/refinements after a join;
- Unknown: rejected by verification code;
- Nominal: type mixing rejected/explicit conversion required.
- Obligations: all six shapes in §1.2.6 report errors (parallel track D);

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

### 11.5 Baselines and Behavioral Changes

- P1/P2 behavior changes (width rejection, SMT-only becoming Unproven) are class D: user
  adjudication + baseline regeneration in the same commit + manual review of the diff;
- Behavior changes in parallel track D fall into two categories: those violating existing provisions
  (§1.2.6’s first five rows and the termination path obligations) follow class A and move directly
  from red to green; the hard termination-well-foundedness obligation follows class D/F and requires
  adjudication first.
- Do not “fix” corpus/IR snapshots merely because they fail; classify them first;
- Do not delete tests to make things green; test retirement passes through three gates
  (provisions/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Description                                                                                 | Mitigation                                                                                           |
| -------------------------------------- | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence cannot be automated for arbitrary programs                            | Restrict the fragment/use bounded or property verification; yield Unproven rather than guessing      |
| Specification bottleneck               | Formalizing business intent is costly; an incorrect specification yields an incorrect proof | External drafting + human confirmation; reference implementations lower the barrier                  |
| Trust chain                            | The kernel is trusted, but interpreters/backends/environments are not within the proof      | Explicitly register them in Stage 1; use proof terms in Stage 2; system-level translation validation |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade     | Stage P0.5/P0.6; begin with Π/Σ/defeq/elaboration; add inductive families/proof terms later          |
| Performance                            | Certificate generation/replay/caching may slow compilation                                  | Budgets/incremental processing/caching; start with small fragments                                   |
| External proof-generation errors       | External proofs are outside the TCB by default                                              | The kernel rejects them; diagnostics support repair; no silent acceptance                            |
| Incorrect axioms                       | An incorrect axiom makes a proof meaningless                                                | manifest/hash/auditing; small kernel; split axioms by domain                                         |
| Scope creep                            | Business/system/simulation/groups/units are all desired                                     | One core, multiple libraries; one vertical slice per stage                                           |
| Specification–implementation inversion | Specifications run ahead, while foundational features are unavailable                       | §10.2c comparison matrix; parallel basic-usability track; 011c adds no spec-only features            |
| RFC process                            | Reviewing revised/new RFCs is costly                                                        | Start with 027c/011c; revisions first                                                                |

### 12.2 Open Questions

1. Should top-level specifications begin with `impl ≡ ref` or pre/postconditions? (D6)
2. What is the shape and trustworthiness of a “coverage certificate” for bounded verification?
3. How is disjunctive size controlled at path joins (pruning/abstraction)?
4. How do typed proof items coexist with existing `Bool` proof functions?
5. Who maintains environmental axioms for resources/IO, and how are they versioned?
6. When and through what interface do groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module export (Stage 4)?
9. Which SMT trust policy applies: small kernel + certificates / validated solver + translation in
   the TCB / hybrid? (D11)
10. What are the semantics of integer `/` and `%` for negative operands (D13)? The SPEC does not
    define them; currently `/` truncates toward zero and `%` produces a nonnegative remainder;
11. What diagnostic code applies to the hard termination-well-foundedness obligation (D14)?
12. Whether to retain RFC-027 §11 automatic dispatch (D15);
13. How the core integer representation and the determination of q are decided (RFC-011c Q13 and
    Q14);
14. The current behavior when a termination obligation is undecided under wasm has not been
    measured; the target behavior is to report an error when proof fails (RFC-027 “Open Questions”).

### 12.3 Unverified Items

- The existing behavior cited in §1.2.1–§1.2.5 comes from repository searches and reading; the
  red-state use cases in `tests/integration/type_leak_audit.rs` are authoritative. §1.2.6 and §1.2.7
  are measurements taken on 2026-12-12 at revision `60166139e`.
- RFC provision line/section numbers follow the current `dev` text; recheck them before revision.
- Performance/coverage figures have not been measured before P4, and no target values should be
  hardcoded.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                    |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | A program point’s path condition + refinements + resource assertions                                                                                       |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                |
| Spec               | pre/post, endpoint equality, invariants (expressed with Type families/refinements)                                                                         |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                    |
| Producer           | An out-of-TCB component that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply an unreliable implementation |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                    |
| CheckedCertificate | A certificate verified by the kernel                                                                                                                       |
| VC                 | Verification condition                                                                                                                                     |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                               |
| Γ/Ω/Ρ              | Path condition/refinement map/resource assertions                                                                                                          |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                   |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                              |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                        |
| Proof term         | An inhabitant of a proposition; Curry-Howard                                                                                                               |
| elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                    |
| defeq              | Definitional equality after βδι/η/recursor reduction                                                                                                       |
| Universe           | Type_n (internal level); prevents Girard’s paradox; propositions and data share universes, distinguished by the `space` reading                            |
| Erasure            | Proofs/compile-time terms do not enter the runtime                                                                                                         |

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

Acceptance points: same currency; nonnegative; discount range; equivalence before/after
optimization; proof-term/certificate kernel checking.

> It has been decided not to add keywords: specifications use `Type` families + proof functions; the
> current syntax follows RFC-027 §4.3.

### 13.3 Document Map

| Document                                                                                                        | Purpose                                                     |
| --------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Proof pipeline/kernel/Σ/termination                         |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings/value dependence/Σ                      |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax/universes                               |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four layers/stages/obligations                              |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Ownership/borrowing proofs                                  |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Testing/gates                                               |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | Type-system specification                                   |
| [01-architecture](../architecture/01-architecture.md)                                                           | Layering/stages/obligations                                 |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | Criteria/semantic-correction routing                        |
| [rfc-027-revisions.md](./rfc-027-revisions.md)                                                                  | Item-by-item RFC-027 revisions and acceptance mapping       |
| [B1 Numeric Widths and Conversion Design](./numeric-widths.md)                                                  | Width lattice/conversion/overflow; pending decisions in §16 |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                                        |
| [coding-rules](../coding-rules.md)                                                                              | Coding rules                                                |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                                         |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinements), `layers/equivalence.rs` (equality), `judgement.rs` (decision points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (stages), and
`src/driver/obligations.rs` (obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category               | Files/directories                                                                                                                                | Changes                                                                                                                           |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------- |
| Π/Σ core               | `src/middle/dep_core/`, `src/middle/dep_bridge/` (prototypes, with no production call sites)                                                     | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration                                                 |
| Kernel                 | `src/middle/verification/` (prototype, with no production call sites); the production integration point is determined by P2-01                   | Obligations, `LogicSignature`, certificates, producer candidates, kernel checking; integrate `predicate.rs`                       |
| Proof types            | `src/frontend/core/sema/proof/`                                                                                                                  | CheckVerdict; certificate/proposition types; Γ input                                                                              |
| Refinement layer       | `src/frontend/core/sema/layers/predicate.rs`                                                                                                     | Integrate the kernel; degrade SMT; ModelCheck                                                                                     |
| Exhaustive obligations | `sema/checker/refinement.rs`, `sema/proof/dep_graph.rs`, `sema/proof/smt/translate.rs`, `sema/layers/predicate.rs`, `sema/layers/termination.rs` | Exhaustive obligation generation; self-loops; loop-exit validation conditions; hard termination obligations; faithful translation |
| Path state             | `assumptions.rs`, `checker/refinement.rs`                                                                                                        | join; State reading; loop invariants                                                                                              |
| Basic usability        | parser/checker/pattern matching                                                                                                                  | Generic constraints end to end; record patterns; exhaustiveness                                                                   |
| Numeric precision      | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs`                                                            | Nominal widths; explicit widening; operator axioms                                                                                |
| Unknown types          | `types.rs`, `checker/interface.rs`, IR/lowering                                                                                                  | Tighten `TypeRef("?")`; FFI contracts                                                                                             |
| L2                     | Syntax/frontend/checker                                                                                                                          | Type families/refinements/proof functions; vertical slice                                                                         |
| Diagnostics            | `codes/e4xxx.rs`, `locales/*`                                                                                                                    | Reuse E4018/E4023; add if necessary                                                                                               |
| Stages/obligations     | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                                                                                      | Register new stages/obligations                                                                                                   |
| Tests                  | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                                                                                      | Adversarial/mutation/end-to-end                                                                                                   |
| Baselines              | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                                                                             | Regenerate class D changes in the same commit                                                                                     |
| Documentation          | RFC-027/011/010/039, SPEC, this design                                                                                                           | Revise/add 027c/011c                                                                                                              |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work items remain outside its scope:

- Complete Hoare logic for IO/concurrency/ownership;
- Native backends/translation validation/system-level work;
- Group/quotient-type/unit/physics/simulation domain libraries;
- Lean’s mathematical library/tactic ecosystem (this is not a general theorem prover).

---

## 14. Conclusion

The core of this design can be summarized in one sentence: **programs are state transitions, types
are path-sensitive state predicates, specifications are relations, certificates are checked by a
small kernel, SMT/proof search is outside the TCB by default and conclusions require certificates;
it may be promoted after verification.** It uses complete Π/Σ as its language foundation and
combines types/proofs/program logic/ownership/automation into an auditable acceptance compiler. It
is not a Lean clone; its differentiation lies in program logic and acceptance engineering.

Priority: **Π/Σ core first, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** In engineering terms, proceed along parallel
tracks: A Π/Σ core, B specification–implementation reconciliation/basic usability, and C
verification-layer prototype. Land the M1 boundaries first to prevent “specification promises >
implementation availability.” No stage uses “a stronger design” as its selling point; acceptance is
based on “certificates pass the kernel, diagnostics support repair, and types do not lose
information.”

This document is a design outline; Section 9 is the list of RFC revisions, and Section 10 is the
implementation roadmap. The next step is parallel track D (from D-04 in §10.0, exhaustive
obligations in the current pipeline) and production integration of the core (from A-11, RFC-011c).
