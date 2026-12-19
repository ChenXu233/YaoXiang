---
title:
  'Verification Core Design Outline: Π/Σ, Path-Sensitive Hoare, Certificate Kernels, and Program
  Equivalence'
description:
  'An acceptance-oriented compiler: Π/Σ core, state model, certificate kernel, program-equivalence
  specifications, and implementation roadmap'
---

# Verification Core Design Outline

> This document is a design outline, not an RFC proposal or task ledger. Semantic decisions are
> governed by RFC revisions; task contracts are governed by issues / AgentTeams.
>
> Authority chain: RFC (establishes the basis) → SPEC / design documents. This document proposes
> revisions to RFC-027, RFC-011, RFC-010, and RFC-039, and uses child RFCs 027c/011c to carry the
> new surfaces; it also provides an implementation roadmap. See Section 9 for the revision list and
> Section 10 for the roadmap.

## 0. Summary

This design changes the compiler’s core responsibility from “generating code” to “accepting code”:
programs are written by people, tools, or optimizers; the compiler translates them into
path-sensitive state transitions, automatically generates proof obligations, sends those obligations
to a producer outside the TCB (symbolic execution, SMT, proof search) to find certificates, and has
a small kernel, `Kernel::check`, replay them step by step. Specifications are relations between
states: `pre/post`, `impl ≡ ref`, and `invariant`. Ownership, IO, units, and group actions are all
domain libraries over the same state predicates, not new core calculi.

This design uses the **complete Π/Σ** calculus as its language foundation: dependent functions,
dependent pairs, inductive families, proof terms, universes, definitional equality, elaboration,
termination, and erasure. The verification layer—path-sensitive Hoare logic, the certificate kernel,
and program equivalence—is built on this core. It is not a Lean clone: its differentiation lies in
program logic and acceptance engineering, not in the core calculus, although that calculus is a
necessary prerequisite. It addresses five concrete problems:

0. The existing type system is not a complete Π/Σ and cannot support dependent specifications or
   proof terms.
1. The trust root of proofs is SMT’s `unsat`, not a certificate.
2. Types lose information in four places: numeric width, implicit conversion, path joins, and
   unknown types; obligations are silently skipped in six shapes, and SMT translation diverges from
   language evaluation (§1.2.6, §1.2.7).
3. There is only single-program refinement, not equivalence between programs.
4. There is no structured acceptance-diagnostics-and-remediation loop.

Success criterion: a business theorem of the form `impl ≡ ref` is proved, under the given
specifications and axioms, by a certificate checked by the kernel; SMT or proof-search conclusions
do not constitute `Proved`; type leaks have red-state cases and classifications; and diagnostics can
guide external remediation.

## 1. Problems

### 1.1 The acceptance gap for automatically generated code

The cost of code generation is falling, while the cost of acceptance is rising. Testing is
probabilistic: it can show only that “this set of inputs did not trigger an error,” not that “all
inputs satisfy the specification.” Types are coarse-grained: they exclude some programs, but cannot
rule out business semantics, units, numeric boundaries, or information loss after path joins.

The typical defects of automatically generated code are not “syntax/method names,” but six classes
of information loss:

- Numeric width/implicit conversion: `Int32` and `Int64` are treated as the same type, and the
  result type of an operator varies with operand position.
- Path insensitivity: refinements within branches are lost after a join, leaving only the declared
  type after `if`.
- Unknown/dynamic values: IR result types fall back to `TypeRef("?")`, and FFI returns opaque
  handles.
- Proof trust: SMT’s `unsat` is directly treated as `Proved`, with neither certificate nor kernel.
- Silently skipped obligations: verification conditions are generated only at some syntactic
  positions; when a value is unknown, the entire obligation is skipped and the program passes
  without diagnostics.
- Unfaithful translation: operators whose SMT encodings differ from language evaluation semantics
  are translated as “nearby operators,” producing results that are false under the language
  semantics.

These are not abstract complaints that “the types are not strong enough,” but concrete
inconsistencies in criteria that can be identified in the repository.

### 1.2 Information-loss points in the existing pipeline

#### 1.2.1 Numeric width and implicit widening

- `arithmetic_result_ty` directly returns the **left operand’s** type for `Int(_) + Int(_)`; it does
  the same for `Float(_) + Float(_)`.
- Built-in scalar matching in operator interfaces compares “variants” and is width-insensitive;
  `Int(32)` and `Int(64)` are treated as the same during dispatch.
- `unify` in `TypeConstraintSolver` requires `n1 == n2` for `Int(n1)` and `Int(n2)`.
- The consequence of these three inconsistent criteria is that `Int32 + Int64` is accepted and may
  produce `Int32`; `Int64 + Int32` may produce `Int64`; and `a + b` may have a different type from
  `b + a`. Mixed `Int + Float` always returns `Float(64)`, losing `Float32`. Assignment sites also
  permit implicit `Int → Float` widening.

This is direct evidence that “two kinds of int are not one kind” and that “`+` changed.” It is not a
style issue; the type domain is broader than the business domain.

#### 1.2.2 Loss of refinements at path joins

`FlowSensitiveGamma` has `enter_scope`/`exit_scope`/`kill`, but no `join`/`merge`. Assumptions
within branches are removed by depth during `exit_scope`; the state after a join has no
representation of disjunction. Consequently:

```
if x > 0 { y = x } else { y = -x }
// After the join, y >= 0 is unknown; the refinement is lost on this path
```

Path sensitivity exists only inside an individual branch and does not cross a join. This is a common
source of “looks correct but gets the boundary wrong” defects in automatically generated code.

#### 1.2.3 Unknown-type fallback

When the result type of a call cannot be determined, `expr_result_types` in `TypeCheckResult` falls
back on the IR side to the explicit unknown type `TypeRef("?")`. This is not the source language’s
`Any`, but it is an internal “any hole” in the compiler: once the IR or backend receives an unknown
type, it can only handle it conservatively or dynamically.

`ExternRef`/`LibraryRef` in FFI are opaque handles and currently have no contract, ownership, or
lifetime proof. If the reflection draft (RFC-033) is adopted, it will open another dynamic surface.

#### 1.2.4 Proof trust

- The failure algebra contains only `ProofResult = Result<(), ProofFailure>`; there are no
  `LogicSignature`, `Certificate`, or `Kernel::check`.
- `try_implication` in `layers/predicate.rs` maps `SMTResult::Unsat` directly to `Some(Ok(()))`;
  `try_smt_solve` maps `Unsat` directly to `Ok(())`; and `Sat { model }` directly constructs
  `Disproved`.
- Proof functions are executed at compile time as `Bool` (`proof_execution.rs`), rather than being
  proof terms replayed by the kernel.
- RFC-027’s contract is “producer submits proof/certificate → kernel replays → verdict.”

#### 1.2.5 Specification/implementation inversion

Specifications already use GAT (§6.2), conditional types (§8.1), type families (§8.2), and dependent
records Σ (§8.3), but basic usability has not caught up:

- No production implementation of record patterns can be found in `src/` (`Pattern::Record`/record
  patterns have zero hits); record destructuring in specifications/examples therefore cannot be
  promised as an available feature.
- Generic constraints (`T: Add`) have corpus and test coverage, but it is incomplete (cross-module
  cases, record fields, nested constraints, and the historical scope described in #511/#519).
- The result is that the specifications promise more type features than users can actually use. This
  is a credibility problem, not merely a case of “documentation running ahead.”

The Π/Σ core must absorb GAT, conditional types, type families, and Σ, but must proceed bottom-up:
first make generic constraints and record patterns usable, then add GAT, conditionals, type
families, and complete Π/Σ. RFC-011c must no longer specify “spec-only” features; every feature
requires an implementation and acceptance plan (see the comparison matrix in §10.2c).

#### 1.2.6 Silently skipped obligations

RFC-027 §3.4 and §12.2 require an inability to prove to become a compilation error. The current
pipeline skips entire obligations in six shapes, allowing programs to pass without diagnostics. The
following table records measurements taken on 2026-12-12 at revision `60166139e` using
`yaoxiang-rs check` and `run`; the red-state criteria and minimal sources are in
`tests/integration/type_leak_audit.rs`:

| Shape                   | Minimal program                                                                                                                                                                                                                                          | Measured result                                                              |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| Unknown value           | `f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }` (`NonNeg` means `{ n >= 0 }`); control: `y` as constant `0 - 5` reports E2030                                                                                                                      | Passes; execution returns `-5`                                               |
| Syntactic site          | Function body is `{ return divide(x, y) }`, or `v: Int = divide(x, y) + 1`, where `divide: (a: Int, b: IsPositive(b)) -> Int`; control: a function body directly calling `divide(x, y)` reports E4018                                                    | Passes; the latter then executes division by zero E6001                      |
| Multiple free variables | `h(p, p + 1)`, where `h: (x: Int, y: SumUpTo(x, y)) -> Int` and `SumUpTo` means `{ s == n * 2 }`; `p` is a function parameter; control: constant arguments `h(3, 4)` report E4018                                                                        | Passes; execution returns `4`, while the type claims `y == 2 * x`            |
| Self-loop               | After `mut z: NonNeg(z) = 3`, assign `z = 0 - 5`; control: assigning a dependent variable (`s: Inv(i, s)` followed by `i = 7`) reports E4018                                                                                                             | Passes; execution returns `-5`                                               |
| Loop invariant          | `mut s: Inv(i, s) = 0`, loop body `s = s + 5; i = i + 1` (`Inv` means `{ s == i }`); control: the same two assignments outside the loop report E4018                                                                                                     | Passes; with `n = 3`, execution returns `15`, while the type claims `s == i` |
| Termination             | `while true { i = i + 1; i }` bound by `Terminates(0 - i)` or `Terminates(i)`; `while i > 0 { if c { i = i - 1 } }` with `i: AtMost(10, i)`. Control: a nondecreasing measure on a bounded loop reports E4022, and unconditional increment reports E4021 | Passes; both executions fail to terminate                                    |

The causes differ:

- **Unknown values and multiple free variables:** when an obligation’s free variables have no known
  values at the current program point, or call arguments cannot be reduced to constants,
  `checker/refinement.rs` skips the obligation directly; this has the same root cause as §1.2.2.
- **Syntactic sites:** argument obligations are generated only at three statement sites: a typed
  binding, an assignment whose right-hand side is directly a call, and an expression statement that
  is directly a call. Calls after `return` or nested in another expression are not included.
- **Self-loops:** `proof/dep_graph.rs` excludes a variable itself when recording dependencies, so
  assigning to a refined variable does not trigger re-verification.
- **Loop invariants:** assignments inside a loop are not re-verified. Re-verifying each assignment
  is not appropriate for multivariable invariants in any case; the correct criterion is the exit
  verification condition in RFC-027 §6.
- **Termination:** when the loop condition is `true`, an explicit measure is not adjudicated;
  measure strategies 3 and 4 treat a decrement in a conditional branch as though it executes on
  every iteration. Failure to prove well-foundedness still passes. RFC-027a originally permitted
  this behavior (direction only, without rejection), contradicting RFC-027 §6.8 and §12.2; the two
  RFCs have now been unified as hard obligations.

Classification: the path obligations in the first five rows and in the termination row violate
existing provisions and belong to class A: establish red first, then fix in order. The hard
well-foundedness obligation for termination is a user-visible behavioral change in classes D/F and
has been adjudicated as mandatory (decision-table entry D14).

#### 1.2.7 SMT translation differs from language evaluation

`proof/smt/translate.rs` translates integer `/` to SMT-LIB `div` and `%` to `mod`. SMT-LIB integer
division is Euclidean division; in the language, `/` truncates toward zero, `%` is remainder, and
the result’s sign follows the divisor (measured on 2026-12-12 at revision `60166139e`: `-1 / 2 = 0`,
`-7 / 2 = -3`, `-7 % 2 = 1`). The two disagree for negative dividends, and §1.2.4’s bare-trust
channel turns that disagreement into false acceptance:

| Minimal program                                                                                                                                                          | Measured result                                                                    |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------- |
| Predicate `{ a >= a / 2 }`, with a call to `take: (a: HalfGe(a)) -> Int` under the path condition `-1 <= x <= 0`; control: constant argument `take(0 - 1)` reports E4018 | Passes; execution returns `-1`—in the language `-1 / 2 = 0`, so `-1 >= 0` is false |

The remainder semantics of `%` were finalized by RFC-011b (the result’s sign follows the divisor);
`/` previously had no provision and has now been adjudicated to retain truncation toward zero and be
documented in the language reference (“Integer Division and Remainder”). Both differ from SMT-LIB
`div` and `mod`, and the usual division identity does not hold
(`(0 - 7) / 2 * 2 + (0 - 7) % 2 = -5`); the verification layer explicitly rewrites each operator
according to its semantics before translation (RFC-027 §8.3). Classification: class B (silent
mismatch).

### 1.3 Coverage and gaps in existing RFCs

| RFC                                                                                                             | Covered                                                                                       | Gap required by this design                                                                                                                                                                |
| --------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | Three-valued verdicts, certificate/kernel design, SMT outside the default TCB, Σ, termination | Kernel not connected to production (prototype in `src/middle/verification/`); non-exhaustive obligation generation (§1.2.6); no inter-program equivalence; proof-function trust unresolved |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | Quantifier readings `q ∈ {0,1,ω}`, compile-time value parameters, single-value pinning, Σ     | No complete Π/Σ, inductive families, or proof terms; no numeric/path/unknown precision policy                                                                                              |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | Unified type syntax, universe levels                                                          | No surface for numeric nominal, unit, or quotient types                                                                                                                                    |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | Four-layer model, stage contracts, obligation ledger                                          | Missing placement of verification stages, certificate obligations, and L2 specification elaboration                                                                                        |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/borrow tokens, ownership-proof pipeline                                              | Resource logic, IO protocols, and environmental axioms                                                                                                                                     |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | Test layering and gates                                                                       | Adversarial test forms for certificates/kernel                                                                                                                                             |

Conclusion: the existing RFCs are sufficient for the skeleton of a “proof pipeline,” but not for the
complete design of “path-sensitive Hoare + program equivalence + type precision.” The approach must
be **primarily modification, secondarily addition**: rewrite RFC-027 for the kernel/Γ/SMT
downgrade/proof-function trust; rewrite RFC-011/010/SPEC for numeric/path/unknown precision; rewrite
RFC-039 for stages and obligations; use child RFC-027c for L2 relational specifications; and use
child RFC-011c for the complete Π/Σ core (see §9.9).

### 1.4 Goals and non-goals

**Goals**

0. A complete Π/Σ core: dependent functions/pairs, inductive families/proof terms,
   universes/defeq/elaboration, termination/erasure; it is the language foundation for the
   verification layer.
1. The kernel is the only exit through which `Proved` is emitted; SMT/proof search produces only
   candidate certificates or hints.
2. The type at every program point is a path-sensitive state predicate; branch joins preserve
   disjunction information.
3. Specifications can express `pre/post`, `impl ≡ ref`, and `invariant`; business equivalence is
   writable and checkable.
4. Type precision is sufficient for these specifications: no losses across numeric, nominal, path,
   or unknown dimensions; obligations are not skipped because of syntactic position or unknown
   values (§1.2.6); and the verification encoding matches language semantics (§1.2.7).
5. Acceptance diagnostics: structured diagnostics → remediation → re-acceptance; metrics are
   observable.
6. Specification/implementation consistency: every spec feature of the type system has an
   implementation and acceptance plan; no spec-only features.

**Non-goals (this phase)**

- Complete IO/concurrency/ownership Hoare logic (start with pure functions, sequential execution,
  and one resource);
- Native backends or translation validation (to be designed separately at the system level);
- Group/quotient/unit/physics/simulation domain libraries (L4 domain libraries, after the core
  works);
- Lean’s mathematical library, tactic ecosystem, or full mathlib; this is not a general theorem
  prover;
- Mathematical formalization not required for program verification.
- No LLM/external-generator framework; code/specifications/proofs generated by LLMs or tools are
  merely external inputs.

The Π/Σ core is a necessary investment, but “stronger” is not the goal; the goal is program
acceptance.

## 2. Core Model

### 2.0 Dependent-Type Core (Π/Σ): Language Foundation

The verification layer is not built in a vacuum: it requires a language core capable of expressing
“propositions/proofs dependent on values.” This design adopts the complete Π/Σ rather than the
current restricted subset.

| Component              | Contents                                                                              | Relationship to existing code                                                  |
| ---------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| Π type                 | `(x: A) -> B(x)`; dependent functions; application; βη                                | `DepFn` is a dormant seed; `Fn` does not support dependent return types        |
| Σ type                 | `(x: A, B(x))`; dependent pairs; projections; Σ records                               | Reuse `record_model`/Σ records; extend `Struct`                                |
| Inductive family       | `Vec(n)`, `Eq`, `Fin`, `List`; constructors/recursors/pattern matching                | `Enum`/`Struct` are an ADT subset; inductive families and recursors are needed |
| Universe               | `Type_n` (internal level); cumulativity; proof irrelevance                            | `UniverseLevel` is a seed; complete checking is needed                         |
| Definitional equality  | βδι, η, recursor computation; normalization/convertibility                            | `defeq`/`normalize` are seeds; complete type-level support is needed           |
| Proof term             | Proposition = type; proof = inhabitant; erasure                                       | RFC-027’s `Certificate` is transitional; target = proof term                   |
| Elaboration            | Bidirectional checking, metavariables, implicit arguments, unification, errors        | Existing HM inference must migrate or coexist                                  |
| Termination/positivity | Structural recursion/well-foundedness; inductive-family positivity; universe checking | A termination layer exists; it must be incorporated into the kernel            |
| Erasure                | Proofs/compile-time terms do not enter runtime layout                                 | Σ witness erasure exists; the complete core is needed                          |

**Why completeness is required**:

- L2 specifications need value-dependent quantifiers (`forall n: Nat, Vec(n) -> ...`), which the
  restricted subset cannot express.
- Proposition = type and proof = term allow the kernel to check proof terms rather than merely
  trusting steps or a solver.
- Resources, protocols, units, and group actions need dependent types to carry them, such as
  file-handle state, currency units, and vector lengths; these are what the Π/Σ core must express.
  Domain-specific rules belong in L4; the core does not implement domain theory.
- The unified term world (RFC-027 §4) requires types, propositions, proofs, programs, and resources
  to share one term language.

**Costs**:

- Replacing or extending HM inference, monomorphization, and the `MonoType` representation;
  activating `DepFn` and reusing Σ records;
- Elaboration, defeq, termination, universes, and inductive families are research-grade engineering;
  performance and error messages require long-term work;
- Existing corpora and tests need migration and classification; this is “replacing the core,” not
  “adding a feature.”

**Relationship to the verification layer**:

- The Π/Σ core provides the **language/proof terms**; the verification layer provides **program
  logic** (State/Hoare/specifications/certificates).
- Kernel = dependent type checker; `LogicSignature` = axioms/library interface; SMT/proof search
  produces proof terms/lemmas.
- Path-sensitive Hoare logic can be encoded as a logic within dependent types (proposition = type),
  or as an independent judgment + proof term; both require kernel checking.

### 2.1 Four Concepts

| Concept     | Semantics                                                              | Carrier                                                                |
| ----------- | ---------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| State       | Path conditions + refinements + resource assertions at a program point | `Γ`, `Ω`, `Ρ`                                                          |
| Transition  | `{P} stmt {Q}`; composition of sequencing/branches/loops/calls/IO      | Hoare rules                                                            |
| Spec        | A relation between initial/final states, or between two programs       | `pre/post`, two-sided equality, invariants (Type families/refinements) |
| Certificate | A proof term/derivation sequence (a proof term under Π/Σ)              | Type checking by `Kernel::check`                                       |

Two engines: **Producer** (symbolic execution/SMT/proof search, outside the TCB) and **Kernel** (the
sole trust component). One loop: **diagnosis → remediation → re-acceptance**.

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

### 2.2 State: Path Conditions + Refinements + Resource Assertions

The semantic definition of State is:

```
State = (Γ, Ω, Ρ)
Γ : 路径条件（布尔命题的合取）
Ω : 精化映射（变量/字段/项 → 约束）
Ρ : 资源断言（所有权/句柄/协议状态）
```

- `Γ` contains facts established on the current control-flow path; its sources are branch guards,
  `assert`, `match` patterns, and audited injection at evidence boundaries.
- `Ω` aligns type-level refinements with value-level facts; `Refined { base, constraint }` is its
  current representation.
- `Ρ` is the resource/IO extension; it may be empty before stage 6.
- State is a semantic object; an implementation need not materialize one object per line. A symbolic
  executor maintains `(Γ, symbolic state)`, and State is its interpretation.

**Join**: the exit state of `if c { S1 } else { S2 }` is `join(S1, S2)`:

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = 按变量合并：保留两分支共同约束；不同约束以析取保存
Ρ_out = 资源断言必须两边一致；不一致即报错（资源不能“有时有、有时无”）
```

**Path split**: when disjunctive expressiveness is insufficient—for example, for exact integer
intervals—the state is split by branch/guard and the same goal is proved separately. Path splitting
is a precision fallback, not the default; disjunctive joins control state size by default.

**Evidence barrier**: function bodies, closure bodies, and `spawn` bodies are evidence barriers.
Captured environments explicitly carry ownership, provenance, access paths, and cross-task
capabilities; guard evidence enters a task only after the signature declares and verifies it.
`FlowSensitiveGamma` already has a barrier concept; this design promotes it to an explicit State
rule.

**Kill set**: assigning to a `mut` variable kills all Γ facts that reference that variable; this is
conservative but sound. Path sensitivity does not mean “remember every old value.”

### 2.3 Transition: Hoare Triples and Composition

The semantics of every statement is a state transition:

| Statement                    | Rule (outline)                                                                                                                                                                               |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Assignment `x = e`           | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`; kill facts that depend on `x`                                                                                                                     |
| Sequencing `s1; s2`          | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                                                                                                |
| Branch `if c {s1} else {s2}` | Prove each branch separately; use the join from §2.2 at the exit                                                                                                                             |
| Loop `while c {s}`           | Requires invariant `I`: one condition for the back edge and each `break` exit, namely `I ∧ c ⇒ wp(到该出口的路径, I)`, plus `I ∧ ¬c ⇒ Q`; termination is proved separately (variant/measure) |
| Call `f(a)`                  | Use `f`’s `pre/post` contract; arguments satisfy `pre`, and the return value satisfies `post`                                                                                                |
| IO `read(f)`                 | Resource protocol: `{File(f, Open)} read {File(f, Open) * result ∈ domain}` (stage 6)                                                                                                        |
| `unsafe`/FFI                 | Boundary contract + runtime checking; verification code must not silently cross it (stage 6)                                                                                                 |

**Forward vs. backward**: by default, use **strongest postconditions (SP)** for path-sensitive
inference because they directly produce State; when the goal is a postcondition, use **weakest
preconditions (WP)** to generate obligations. The two are equivalent, and the choice depends on
which side is easier to automate; no second semantics is introduced.

**Obligation generation**: every transition point produces a verification condition (VC); a VC is a
proposition sent to a producer to find a certificate; if the producer cannot produce one, the result
is `Unproven`, and it must never be silently accepted. Loop invariants, call contracts, and resource
protocols are inputs to VCs; when missing, a person or tool supplies them rather than the compiler
guessing.

### 2.4 Spec: pre/post, impl ≡ ref, invariant

The minimum specification surface (current RFC-027 syntax: propositions are types, proofs are
functions; pre/postconditions use refined types) is:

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
a 027c relational proposition; current RFC-027 covers only data refinements such as
`Positive`/`Sorted`. It has been adjudicated **not to add keywords**: specifications use `Type`
families/refinements/proof functions; under Π/Σ, propositions are types and proofs are terms.

**Scope**:

| Form                    | Meaning                                                                                  | Automation                                                   |
| ----------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| Universal               | Prove `impl ≡ ref` for every input                                                       | Requires induction/invariants; hardest                       |
| Bounded/business domain | Verify within a domain, such as a cart with at most N items, with a coverage certificate | Symbolic execution/enumeration; often sufficient in practice |
| Property                | Prove only invariants, such as nonnegative inventory or total = sum of line items        | Cheapest; possible at L1                                     |

**Equivalence kinds**:

- **Observational equivalence**: identical inputs produce identical outputs for pure functions;
- **Trace equivalence**: identical sequences of external interactions for IO/protocols;
- **Refinement**: the implementation’s permitted behavior set is a subset of the specification’s
  permitted behavior set;
- **Translation validation**: source ≡ IR ≡ machine code (system/backend level).

**Critical boundary**: a compiler can accept correctness “relative to a specification,” but cannot
accept whether “the specification matches the intent.” A person confirms the specification; external
parties may draft it but cannot replace confirmation. This step cannot be eliminated.

### 2.5 Certificate: Proof Terms/Derivations, Γ

A certificate is the compile-time representation of a “proof term”: a sequence of derivation steps
ordered according to signature rules, meaningful only relative to a `LogicSignature`. Its structure
and kernel checking rules appear in §4.2 and §4.3; this section defines only one boundary.

**The Γ argument is mandatory**: the input to `Kernel::check` is
`(Γ, proof, proposition, signature)`, and every `Assumption` step must match an entry in the input
Γ. Certificates do not carry assumptions (RFC-027 §4; revision-list entries R-01 and R-02). If a
producer is outside the TCB and certificates can carry assumptions, it can simply carry `[P]` and
then prove `P` with one `Assumption` step.

Under Π/Σ, proof terms replace the step structure above; the step form is retained for external
lemma/axiom libraries (§4.9).

**Certificate lifecycle**: stage 1 discards them after kernel checking—the checking itself is the
purpose. Stage 4 later adds cross-module caching/incremental reuse, invalidated by `signature_hash`.
Stage 1 must not create an unused “certificate store” field.

### 2.6 Producer / Kernel / Acceptance–Remediation Loop

- **Producer**: symbolic execution, SMT, and proof search; produces candidate certificates, hints,
  and counterexamples; **outside the TCB by default**: conclusions require certificate/model
  verification, not because implementation quality is presumed poor.
- **Kernel**: deterministic replay; does not search, guess, or complete certificates; the sole
  `Proved` exit.
- **Acceptance–remediation loop**: externally generated code/specifications/proofs → acceptance →
  structured diagnostics → remediation → re-acceptance; generated proofs must likewise be accepted
  or rejected by the kernel; diagnostics must guide remediation.

### 2.7 An Example Spanning the Design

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
> belongs to a 027c relational proposition. The current RFC-027 predicate pipeline covers only data
> refinements such as `Positive`/`Sorted`, not arbitrary function calls. It has been adjudicated
> **not to add keywords**: when a named specification is needed, use a `Type` family + proof
> function, and do not introduce `theorem`/`≡`.

Acceptance path:

1. Type/unit checking for `total_ref`/`total_opt`: `Money` uses the same currency; `+` does not mix
   widths.
2. Path-sensitive obligations: nonempty cart, discount range, and nonnegative amounts.
3. Equivalence proof: structural induction over `Cart` (or bounded verification over the business
   domain); each branch’s State is combined by join.
4. The kernel checks the proof term/certificate; SMT provides only hints.
5. Remediation: if a branch’s totals differ, diagnostics provide a counterexample/obligation, and
   external code or specifications are changed.

This example covers all four dimensions—type precision, path sensitivity, equivalence, and the
acceptance loop—and is a candidate vertical slice for stage 4.

### 2.8 Domain Examples: Simulation, Physics, High Precision, and Control

The following examples use only the current syntax from RFC-011/010/027 (records, type families,
refinements, proof functions). Propositions involving business-function calls or cross-function
relations belong to 027c; units/dimensions belong to the P7 domain library. Comments identify these
elements without presenting unimplemented syntax as current syntax. These examples are acceptance
slices, not core definitions; numeric/unit/physics libraries are in P7, while the core provides only
dependent types and proof terms.

#### 2.8.1 Numerical Simulation: Damped Harmonic Oscillator

```
Vec2: Type = { x: Float, y: Float }
Oscillator: Type = { pos: Vec2, vel: Vec2, omega: Float, gamma: Float }

Energy: (s: Oscillator) -> Float = {
    kinetic = 0.5 * (s.vel.x * s.vel.x + s.vel.y * s.vel.y)
    potential = 0.5 * s.omega * s.omega * (s.pos.x * s.pos.x + s.pos.y * s.pos.y)
    return kinetic + potential
}

# Reference: analytic/small-step; numerical: semi-implicit Euler (interface only here)
step_ref: (s: Oscillator, dt: Float) -> Oscillator = { ... }
step_num: (s: Oscillator, dt: Float) -> Oscillator = { ... }

# Single-step energy error bound (027c relational proposition)
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

Acceptance points: single-step error bound; extension to a drift bound over N steps by
induction/invariants; SMT/interval arithmetic provides only hints, and the kernel checks the
certificate.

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

Acceptance points: `vel.x` remains exactly unchanged when there is no horizontal force; `g` affects
only `vel.y`; unit conversion is handled by the P7 domain library; cross-function equations belong
to 027c.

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

Acceptance points: the error bound is relative; empty arrays/zero sums need separate handling;
`sum_ref` is a reference implementation/high-precision oracle and cannot be treated as a runtime
implementation; Kahan’s bound depends on input conditions (the example shows only its form).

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
`dt > 0` is guaranteed by refinement; proportional/derivative terms do not alter the integral bound;
timing jitter/overflow require separate resource/numeric contracts.

| Domain                  | Type/Function | Proposition                      | Automation                                   |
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
- `record_model`/Σ expresses dependent record fields;
- `layers/ownership` expresses Move/Dup/borrows.

Required integration:

1. **Unified interpretation of State**: elevate the four levels of `check_predicate` (direct eval /
   Γ / SMT / proof functions) to “adjudicate propositions over State”; `Γ`, `Ω`, and `Ρ` are three
   projections of the same State.
2. **Join**: add `join` to `FlowSensitiveGamma`; branch exits preserve disjunction; merging `Ω`
   preserves common constraints and stores differing constraints as a disjunction.
3. **Loop invariants**: the loop’s `I` is supplied by a person/tool (a small number, not one per
   line), or inferred from templates; if missing, the result is `Unproven`.
4. **Call contracts**: `pre/post` enters the State transition; call sites do not repeatedly inline
   the callee’s body.
5. **Σ/resources**: record fields/resource assertions enter `Ω`/`Ρ`; construction sites/protocol
   steps generate obligations.

### 3.2 Numeric and Nominal Precision

**Policy choice (pending adjudication)**:

| Option                      | Rule                                                                                           | Advantages                                            | Costs                                                      |
| --------------------------- | ---------------------------------------------------------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------- |
| A Strict nominal            | `Int32` and `Int64` cannot mix; explicit `widen`/`narrow` required                             | Consistent with “two ints are not one”; simple proofs | Existing mixed-width code becomes incorrect (class D)      |
| B Explicit widening lattice | Define `Int8 <: Int16 <: Int32 <: Int64`; `+` returns the wider type with an overflow contract | Less breakage; still provable                         | Requires a lattice/axioms; result-type rules must be fixed |
| C Maintain status quo       | Result type follows the left operand; width-insensitive                                        | No changes                                            | Exactly the bug in §1.2.1                                  |

**Recommendation**: use A in verification code and provide B as an explicit `widen` library. The
reason is not “change surface area,” but correctness: the type of `a + b` cannot depend on operand
order, and width loss produces silent mistyping.

**Operator types**: each operator’s domain/codomain/overflow/failure behavior is written into axioms
rather than hardcoding a widening table. For example:

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**Units/dimensions**: implemented as an L4 domain library, not in the kernel; the type layer
provides labels/dimension parameters, and the axiom layer provides group/monoid laws. Two
currencies/two units are not one.

### 3.3 Isolation of unknown/any

- The source language has no `Any`; however, the IR’s `TypeRef("?")` is an internal any hole.
  Encountering an unknown type in verification code must produce `Unproven`/an error and must never
  silently continue.
- FFI’s `ExternRef`/`LibraryRef` require contracts: signature, ownership, lifetime, and error modes;
  the boundary performs runtime checks.
- If the reflection draft (RFC-033) is adopted, define a separate dynamic boundary; verification
  code disables it by default.
- Principle: **unknown may appear only at boundaries and must not cross verification code**.

### 3.4 Resource/IO Types (Stage 6)

- Resource types: `File[Open]`, `Socket[Connected]`, `Tx[Active]`; types carry
  state/protocol/footprint.
- Use and resources: binding quantifiers describe use and erasure; Dup/Drop of shared resources are
  expressed through public library-type contracts; `q=0` is compile-time erasure.
- Protocols: `read: (File[Open]) -> (String, File[Open])`; `close` consumes the handle;
  `use-after-close` is a type error.
- Hoare extension: frame rules for resource assertions; disjoint resources may be composed in
  parallel.
- Environmental axioms: filesystem/network/DB semantics are explicit axiom libraries; proofs are
  relative to axioms; runtime monitoring provides a fallback.

### 3.5 L2 Relational Specifications (Stage 4)

- New semantic surface: relations between two sides/proof obligations; the surface uses existing
  `Type` families/refinements/proof functions and adds no keywords.
- Reference implementation: `ref` is executable; the theorem assertion is `impl ≡ ref`.
- Scope: universal/bounded/property; bounded verification includes a coverage certificate.
- Semantics: relational Hoare/trace equivalence based on State; observational equivalence for pure
  functions and trace equivalence for IO.
- Under the Π/Σ core, proposition = type and proof = term; two-sided equations can be identity
  types/inductive families; a proof function’s return type is the proposition.
- This is a new language surface and has been adjudicated to be carried by child RFC-027c (see
  §9.7).

### 3.6 Boundary Between Type and Proof Systems

- `defeq`/`normalize` are **trusted direct rules** (a trusted normalizer), not producers;
- SMT is a **producer outside the TCB** (not trusted by default; it may be promoted after
  verification); `unsat` is only a hint;
- `Bool` proof functions are transitional compatibility (interpreter execution is a known trust
  assumption); under Π/Σ, write proof terms returning propositions and have the kernel check them;
- Axiom libraries are a **trust surface**: registered, hashed, and auditable; the more axioms there
  are, the smaller the kernel must remain;
- Do not hide environmental axioms in the compiler; do not encode “the compiler thinks it is
  correct” in the rules.

## 4. Proof Kernel

### 4.1 LogicSignature

The signature determines “what counts as one valid derivation step.” Fields are pruned according to
“implement only when there is a consumer”; do not create empty shells.

| Field     | Purpose                                             | Stage 1                                   | Later                                         |
| --------- | --------------------------------------------------- | ----------------------------------------- | --------------------------------------------- |
| sorts     | Categories of terms/propositions; Proof/Data spaces | Built-in Bool/Int/Type                    | Extensions for resources/units/quotient types |
| rules     | Rules replayable by the kernel                      | Eval/Assumption/ModelCheck/DefEq/AndIntro | Arithmetic/protocol/resource rules            |
| axioms    | Axioms accepted by this signature                   | Empty                                     | Axiom library/environmental contracts         |
| libraries | Manifest + hash for axiom/proof libraries           | Empty                                     | User/project libraries                        |
| hash      | Covers sorts/rules/axioms/libraries                 | Mandatory                                 | Cross-module/cache key                        |

**Boundary of `sorts`**: `Bool`/`Int` provide only term/proposition categories; arithmetic theories
and widening rules belong in `libraries`/`axioms`, not in the core.

**Not doing**: stage 1 does not implement the full `LibraryRef` manifest or consumers of
`sorts.space` classification. Fields without consumers are not implemented and are registered for
later stages; this is more honest than creating an empty shell and forgetting it.

**Replaceable signatures**: the same kernel replays under arithmetic, resource, and constructive
signatures; certificates carry `signature_hash`, and `check` verifies the hash first. Crossing
signatures must be explicit—translated terms, bridging axioms, or re-proving—and is never implicit.

### 4.2 Certificate and ProofStep

The minimum certificate is:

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

| Rule       | Meaning                                          | Kernel check                                                                        |
| ---------- | ------------------------------------------------ | ----------------------------------------------------------------------------------- |
| Eval       | A proposition normalizes to true under Γ         | Re-run normalization; never use the producer’s Boolean value                        |
| Assumption | A proposition is a member of the input Γ         | Reconcile entry by entry with the input Γ; certificates carry no assumptions (R-02) |
| ModelCheck | A counterexample model falsifies the proposition | Substitute the model and evaluate; only a false result yields Disproved             |
| DefEq      | Type equality A ≡ B                              | Invoke the trusted normalizer; failure yields Unproven                              |
| AndIntro   | Derive P ∧ Q from P, Q                           | Validate the structure of premises and conclusion                                   |

`EvidenceRef` is not implemented in stage 1 (evidence = proof functions/axiom libraries/library
proofs). Proof functions use a separate path in stage 1 (§4.6); they are not disguised as kernel
evidence.

### 4.3 Kernel::check

Input:

```
check(Γ, proof, proposition, signature) -> CheckVerdict<CheckedCertificate>
```

Under the Π/Σ kernel, `proof` is a proof term; `ProofStep` certificates remain for external
lemmas/axiom libraries (§4.9). The prototype (`src/middle/verification/kernel.rs`) exposes
`check(&Obligation, &Certificate)`: Γ is passed with `Obligation`, and the certificate does not
carry Γ.

Checking order (every failure returns `Unproven`, without panic or ICE):

1. The certificate’s `signature_hash == signature.hash`; reject immediately if it differs.
2. The certificate’s conclusion `== proposition`; reject if it differs.
3. `steps.len()` does not exceed the hard replay-step limit; otherwise return
   `Unproven{BudgetExceeded}`.
4. Replay each step:
   - `rule` is in `signature.rules`;
   - `premises` point to earlier steps/axioms/the real Γ/evidence;
   - `subst` is applied and matches `conclusion`;
   - an `Assumption` proposition is in the real Γ;
   - `Eval`/`DefEq` re-run normalization in the kernel and do not read the producer’s conclusion;
   - `ModelCheck` substitutes and evaluates in the kernel and does not read the producer’s “sat”
     result;
5. The final `conclusion == proposition`.
6. Return `Proved(checked)`; `checked` may be discarded in stage 1 and cached in stage 4.

`check` is a pure function: the same signature, certificate, proposition, and Γ produce the same
result; it does not read the clock or files or invoke solvers. Budgets constrain only producer
search; kernel replay has an independent step limit.

### 4.4 Counterexample Verification

`SMTResult::Sat { model }` is not sufficient for `Disproved`. The process is:

1. The producer supplies `sat + model`;
2. The kernel substitutes the model’s assignments into the proposition;
3. Normalizing evaluation produces:
   - `false` ⇒ generate `Disproved(model)` (with an optional counterexample);
   - `true`/evaluation failure/unbound symbol ⇒ `Unproven` (never fabricate a counterexample).

This eliminates the category of “translation distortion causing false rejection of valid programs”
(the lesson of historical issue 561). Counterexample verification is a kernel direct rule and does
not depend on a producer’s model explanation.

### 4.5 SMT Downgrade

- `unsat` is only a `ProducerHint` (for example, an SMT-LIB script or unsat core), never `Proved`.
- Before a proof-producing adapter is available, arithmetic fragments use kernel direct rules
  (structural equivalence, constant folding, βδι reduction) and entries from registered proof
  libraries; SMT `unsat` must never independently trigger `Proved`.
- `sat` is verified under §4.4; failure to verify yields `Unproven`.
- `unknown`/timeout/budget exhaustion ⇒ `Unproven`, with diagnostics containing the
  proposition/reason; never downgrade this to an internal error.

**Behavioral change**: programs currently accepted through bare `unsat` become `Unproven` (E4023).
This is a class-D behavioral change requiring user adjudication, baseline regeneration in the same
commit, and corpus-by-corpus classification. This is the cost of trustworthiness, not a defect.

### 4.6 Proof Functions

Current state: proof functions are compiled to bytecode or interpreted, return `Bool`, and are not
proof terms replayed by the kernel.

Under complete Π/Σ, the target form is: a proof function’s return type is a proposition, its body is
elaborated into a proof term, and the kernel type-checks it. `Bool` execution is only **transitional
compatibility**:

- Legacy code/transitional period: register `Bool` proof functions as known trust assumptions
  (interpreter/IR/code generation are in the trust surface), and state this explicitly in
  RFCs/documentation;
- New code: a proof function returns a proposition rather than `Bool`, and the kernel checks the
  proof term; the interpreter is not in the trust base;
- Migration interface: `Bool` functions may be bridged at the boundary into proof terms using
  `decide`/reflection, but the bridge itself must be audited;
- Never provide a silent channel where “the kernel did not prove it, but the function returned
  true.”

### 4.7 Axiom Libraries

- Axioms must be registered in the `libraries` manifest with a content hash; certificates reference
  `(LibraryId, AxiomId)`;
- Built-in libraries (integer linear arithmetic, units, protocols) are ordinary `LibraryRef`s and do
  not hardcode trust roots;
- Environmental axioms (filesystem/network/DB) are explicit “contracts with the world”; proofs are
  relative to those contracts; runtime monitoring/contract tests provide a fallback;
- More axioms mean a larger trust surface; keep the kernel small and split axiom libraries by domain
  so they are auditable and replaceable.

### 4.8 Trust-Base Inventory

Stage 1 trust base:

| Item                              | Trust status                   | Explanation                                                                                                             |
| --------------------------------- | ------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| Kernel `check`                    | Trusted                        | Must be small, pure, and auditable                                                                                      |
| Normalizer/evaluator (defeq/eval) | Trusted                        | Part of the kernel’s direct rules                                                                                       |
| Construction of Γ/State           | Trusted                        | Comes from type checking; boundary injection requires auditing                                                          |
| Proof-function interpreter        | **Known trust assumption**     | Removed in stage 2                                                                                                      |
| SMT solver                        | **Outside the TCB by default** | Produces only hints/candidates; may be promoted after implementation, translation, and assumptions are verified/audited |
| Backend/runtime                   | Outside proof scope            | System-level work requires translation validation (another design)                                                      |

Audit requirement: every `Proved` path must be traceable to `check`; finding any bypass of the form
`SMTResult::Unsat => Ok(())` is a failure; proof-function trust assumptions must be explicitly
registered in documentation/code comments.

**Trust is relative**: being outside the TCB does not mean “unreliable.” A producer may be promoted
to trusted if its implementation, translation from program obligations to its logic, and assumptions
are verified/audited and incorporated into the TCB. It is not promoted by default because verifying
Z3, its translation, and assumptions involving quantifiers/floats/arrays/nonlinearity costs far more
than checking certificates. This is a TCB-size tradeoff, not a rejection of SMT’s strength. Code
authors/generators, specification authors, and producers make three different claims: code vs.
specification, specification vs. intent, and producer vs. certificate. The kernel is responsible
only for the last category. Code authors/generators are the primary source of bugs, specification
authors are the source of intent drift, and producers are the source of automation errors;
verification, human confirmation, and kernel-checked certificates respectively block them. Saying
that a producer is outside the TCB does not mean symbolic reasoning itself is untrustworthy—if its
implementation, translation, and assumptions are verified, it may enter the TCB. The default is a
cost tradeoff.

### 4.9 Kernel Form Under Π/Σ

Complete Π/Σ changes the kernel’s form: it is no longer merely a “step replayer,” but a **dependent
type checker**.

- Proposition = type; proof = term; `Kernel::check(Γ, term, type, signature)` performs type checking
  (parameter order per RFC-011c §5.8).
- `LogicSignature` remains an **axiom/library interface**: classical axioms, quotients,
  extensionality, SMT lemmas, environmental contracts; not the entire type theory.
- `Certificate`/`ProofStep` are **transitional forms**: step replay for external lemmas/axiom
  libraries; proofs internal to Π/Σ use proof terms.
- SMT/proof search produces proof terms/lemmas/hints; the kernel checks them; `unsat` does not
  constitute `Proved`.
- Path-sensitive Hoare/program logic: encode propositions and proofs in dependent types, or use an
  independent judgment + proof term; both are kernel-checked.
- The trust base is larger: kernel + defeq + universes/inductive families/termination/erasure +
  axiom libraries; it must remain small, pure, and auditable.
- Migration: `MonoType`/HM → Π/Σ; activate `DepFn`; make `Refined` a predicate/refinement layer;
  reuse Σ records.

## 5. Specifications and Business Equivalence

### 5.1 Specification Surface

Adjudicated: **no new keywords**. Specifications use only existing constructs; see §5.1a for three
rules, two general conventions, and the review gate.

### 5.1a Intuition and Rule Budget

**Intuition = rule compression + predictable composition + explainable errors.** This does not mean
“like natural language” or “write less”; after learning a few rules, users should be able to predict
previously unseen combinations.

The basic specification surface consists of only three rules and two general conventions:

| Category     | Contents                                                                                                                                                                                                           | Form                                                                                                 |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family whose body is a type expression; records and propositions are both type expressions, unified by `Type`                       | `Money: Type = { amount: Int, currency: Currency }`; `TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| Rule 2       | A proof is a function returning a proposition type                                                                                                                                                                 | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| Rule 3       | Precondition = parameter type; postcondition = return type                                                                                                                                                         | `g: (x: Positive(x)) -> Int`; `f: (x: Int) -> (r: NonNegative(r))`                                   |
| Convention 1 | Capitalized types, lowercase functions (the mainstream naming convention; `Assert` is a type and `assert` is a function)                                                                                           | `Money`/`total_ref`; `Assert`/`assert`                                                               |
| Convention 2 | One concept has one form; retain only the canonical form. Synonyms/aliases are marked `legacy`; unnecessary ones are deleted directly from the implementation rather than preserved indefinitely for compatibility | The exact list is determined by the P0.7 matrix in §10.2c                                            |

“Required” includes only published contracts/ABIs, migration of existing corpora, and external
toolchains; everything else is deleted directly. Deletions are recorded as class-D/breaking changes,
and baselines are regenerated in the same commit.

There is no other specification-specific syntax: no
`theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by` keywords (see §9.8 D12); loop invariants use
refined variables; proofs are functions, not a separate proof language.

**Advanced rules are isolated** (business-specification authors need not memorize them):

- `Assert` is a compile-time conditional type (RFC-011 §4.3: true → `Void`, false → `Never`), not a
  general runtime proposition wrapper; it is not part of the basic specification surface.
- q ∈ {0, 1, ω} is a type-level reading inferred by the compiler; basic specifications do not
  require it to be written manually.
- `Terminates`/resource protocols and similar features belong to domain libraries/advanced
  documentation.

**Rule budget (review gate)**:

Every new syntax proposal must answer:

1. Which rule is added? Which old rule is removed? Adding without removing is rejected.
2. Is this merely local desugaring of an existing rule? Introducing new semantics means it is not a
   syntax optimization.
3. Can the same shape express three cross-domain examples (business/physics/control)?
4. After learning one page of rules + three examples, can a new user write a fourth domain? After AI
   receives 3–5 in-context examples, what is its syntax/semantics pass rate?
5. Can an error message state the violated general rule + minimal counterexample + remedy in one
   sentence?

**Known costs**:

- Every named specification takes two lines: a proposition type + a proof function; tooling sugar
  (snippets/formatters) may hide boilerplate but must not change the syntax.
- The body of `Type = { ... }` is a record or proposition depending on its content
  (fields/expressions); these are two forms of a type expression, not two rules; canonical
  formatting improves readability.
- Refined parameters repeat the value name (`PositiveFloat(dt)`); this is the general rule
  “refinement = type family applied to a value,” not a special case; library aliases/diagnostics can
  reduce the burden.

**Metrics**: time to write a specification for the first time, accuracy in predicting the fourth
domain, help-query count, error rate; AI syntax/semantics pass rate, token use, and remediation
rounds. “Looks good” is not an acceptance criterion.

### 5.2 Equivalence Kinds and Scope

| Kind                      | Specification                        | Automation                         |
| ------------------------- | ------------------------------------ | ---------------------------------- |
| Observational equivalence | Same input/output for pure functions | Symbolic execution/SMT/induction   |
| Trace equivalence         | Same/refined IO interaction sequence | Session logic/coinduction; stage 6 |
| Refinement                | impl behavior ⊆ spec behavior        | Relational Hoare; stage 4          |
| Translation validation    | source ≡ IR ≡ machine                | Compiler backend; system level     |

Choose one of three scopes: universal / bounded (business domain) / property. Stage 4 begins with
**pure functions + bounded/structural induction**; universal equivalence is added after the
induction templates mature.

### 5.3 Business Templates

| Business              | Specification                                                 | Type-level leverage                                  |
| --------------------- | ------------------------------------------------------------- | ---------------------------------------------------- |
| Shopping-cart total   | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref`       | Permutation group action/quotient types; Money units |
| Discount/pricing      | `discount` is monotone and nonnegative; total is invariant    | Refinement/interval; units                           |
| Inventory             | Inventory ≥ 0; deduction does not exceed the available amount | Refinement/boundaries; DB transaction protocols      |
| Reconciliation        | Sum of line items = total; order does not matter              | Permutation invariants; Σ records                    |
| Permissions/protocols | Operation sequences conform to the protocol                   | Resource/protocol types (stage 6)                    |

### 5.4 Specification Cost

- Top-level specifications cannot be omitted: provide a reference implementation,
  pre/postconditions, or properties; external parties may draft them, but a person confirms them.
- Do not annotate every line; add only a small number at **loop invariants/call contracts/resource
  protocols**.
- Specification line count, automatically proved proportion, and verification time are product
  metrics.
- “Simple” does not mean “weak”: a reference implementation + one `Type` proposition/type family is
  often easier to write and review than a logic formula.

### 5.5 Relationship to Translation Validation

The same L2 relational specification can serve two goals:

1. Business equivalence: `impl ≡ ref`;
2. Compiler translation validation: `source ≡ IR`, `IR ≡ machine`.

A system-level “no error” requirement makes the backend trusted; translation validation moves the
backend out of the trust base by validating each compilation stage rather than proving all of LLVM.
This is L2’s second use and a prerequisite for system-level design.

## 6. IO and Resources (Stage 6)

### 6.1 Resource Types

IO is not “flattening interaction into values.” Types carry state/protocol/footprint:

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

The type of `read` does more than “return String”; it declares resource state, the next protocol
step, and the payload domain. A value is only a projection of one protocol step.

### 6.2 Resource Hoare

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame: disjoint resources can be composed
```

- Linear/affine: `File` uses Move; shared handles use library-type Dup/Drop contracts for copying
  and release.
- Protocols: `use-after-close`, `double-close`, and `read-after-close` are type errors.
- Σ/records: dependencies/witness erasure for resource fields follow RFC-027 §14.

### 6.3 Environmental Axioms and Monitoring

- Filesystem/network/DB semantics are outside the kernel and registered as axioms in `libraries`.
- The proof conclusion is “if the environment obeys the contract, the program trace satisfies the
  specification.”
- Environmental assumptions that cannot be proved are backed by runtime monitoring/contract testing;
  proof and monitoring are complementary.
- Do not hide axioms in the compiler; every environmental contract has a hash and is replaceable and
  auditable.

### 6.4 Concurrency

- `spawn` and shared library values require task scopes, Future-result dependencies, cross-task
  capabilities, and session types/dependent rely-guarantee/separation-logic extensions.
- Deadlock, liveness, and concurrent sharing of linear resources are the hardest parts; do them last
  in stage 6.
- Start with sequential execution, one resource, and finite state; then add multivariable frame
  rules; finally add concurrency.

Section 7 has been removed (no LLM/external-generator framework is introduced); later numbering is
retained to avoid cross-document reference drift.

## 8. Compiler Architecture and Stages

### 8.1 New Stages

RFC-039’s stage table is exhaustively enumerable. This design requires:

| Stage                   | Purpose                                                                         | Ownership           |
| ----------------------- | ------------------------------------------------------------------------------- | ------------------- |
| VerificationElaboration | Expand specifications/refinements/resource protocols into obligations and State | L2 frontend         |
| CertificateCheck        | Replay certificates; emit Proved/Disproved/Unproven                             | L2 semantics        |
| ProofExecution          | Execute proof functions (stage 1); merge into the kernel in stage 2             | L1/L2 orchestration |

Whether to add a `Stage` variant depends on the topology and obligation ledger of
`Stage::ALL`/`ProgramKind::stages()`; manual wiring is forbidden (RFC-039 “Stage Contract”). Stage 1
may place certificate checking after TypeCheck and before ProofExecution; stage 2 may enumerate it
explicitly.

### 8.2 Obligation Ledger

- Register whether certificates/obligations are cross-stage products or in-tree facts by surveying
  `TypeCheckResult` fields.
- New fields must simultaneously update `INVENTORY`/`NON_OBLIGATION_FIELDS`/the 01-architecture
  obligation table, or `check-obligations.py` fails.
- Stage 1 does not place certificates in `TypeCheckResult` because there is no cross-stage consumer;
  certificate checking remains within the sema tree to avoid bloating the obligation ledger.
- Register stage 4 caching/cross-module exports as obligations.

### 8.3 LSP / IDE

- Display obligations, counterexamples, missing invariants, and failed certificate steps.
- “Why does this branch fail?” is navigable.
- Do not display tactic state.
- Diagnostics use the same source as E4018/E4023 rather than creating a separate system;
  diagnostics/obligations/proof status are compiler UX, not an LLM/external-generator framework. CI
  accepts by sha; failures cannot be merged.

### 8.4 Caching and Incremental Processing

- Cache certificates by `signature_hash` + proposition + Γ hash.
- Implement this in stage 4; stage 1 only guarantees kernel checking and does not cache.
- Cache invalidation must be conspicuous; “roughly compatible” is unacceptable.

## 9. RFC Revision Package

### 9.1 Principle: Primarily Modification, Secondarily Addition

- Correct anything that can be fixed in place within an existing RFC.
- Add an RFC only for a “new language surface/new semantic object.”
- Prefer a **child RFC** (027c/011c) over a new top-level RFC.
- RFC revisions must provide a rationale, counterexample, and status; SPEC is not the basis (RFC
  precedes SPEC).

### 9.2 RFC-027: Kernel, Γ, SMT Downgrade, Proof Functions

| Provision                       | Current state                                                       | Revision                                                                                                                                               |
| ------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| §4 `Kernel::check` input        | Three arguments (signature, certificate, proposition)               | Four arguments `check(Γ, proof, proposition, signature)`; `Assumption` references only Γ variables                                                     |
| §4.2 `ProofStep.context`        | The certificate carries Γ without reconciling it against the real Γ | Remove the field; `GammaVar` must match the input Γ; certificates provide no assumptions                                                               |
| §4.1 `CheckVerdict`             | Risk of coexistence with the current `ProofResult`                  | Public `CheckVerdict<Checked>`; implement a `Result<C, ProofFailure>` adapter; one failure algebra                                                     |
| §8.1 Prohibits `Unsat ⇒ Proved` | Already specified                                                   | Retain; acceptance under §8.7                                                                                                                          |
| §8.3 Proof-producing adapter    | Design                                                              | Implement in stage 2; in stage 1 `unsat` is only a `ProducerHint`, and a missing certificate yields Unproven (option B approved)                       |
| §4.3 Proof functions            | One kind of proof term                                              | Under Π/Σ, require a proof term returning a proposition; `Bool` execution is transitional compatibility with an explicitly registered trust assumption |
| §8.4 Budget/replay              | Design                                                              | The kernel’s hard replay-step limit is independent of the producer budget; exceeding it yields Unproven                                                |
| §4.1 `SortSpace`                | Binary Proof/Data                                                   | Three-valued Data/Proof/TypeLevel + space template; unresolved cases produce an error                                                                  |
| §13/§14 Erasure/Σ               | Certificate/q=0/witness; per-family space                           | proof term/TypeLevel erasure; space template + TypeLevel field                                                                                         |

**Itemized list**: [rfc-027-revisions.md](./rfc-027-revisions.md) (P0-03).

**Status**: the user approved option B; RFC-027’s main text has been updated according to the list.
Code fixes belong to P2 (P2-05) and parallel track D.

### 9.3 RFC-011 / RFC-010 / SPEC: Type Precision

| Provision              | Current state                                                                | Revision                                                                                                                                                                                   |
| ---------------------- | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Numeric width          | `Int(w)` exists, but arithmetic/dispatch is width-insensitive                | The core recognizes only `Int(w)`/`Float(w)` constructors; widening/overflow/arithmetic rules come from the numeric-library signature/axioms; verification code defaults to explicit widen |
| Implicit conversion    | Assignment permits Int→Float; mixed arithmetic widens to Float(64)           | Verification code forbids implicit conversion; use explicit `widen`/`to_float`; narrowing requires checking                                                                                |
| Operator types         | Whitelist fast paths + interface tables                                      | Write operator domain/codomain/overflow into axioms; the type checker uses axioms rather than a hardcoded widening table                                                                   |
| Path join              | `FlowSensitiveGamma` has no join                                             | Add join/disjunctive refinement to RFC-027 §12; alternatively define path-splitting criteria                                                                                               |
| Unknown type           | `TypeRef("?")` fallback                                                      | Unknown types in verification code produce an error/Unproven; boundaries (FFI/reflection) define contracts                                                                                 |
| Exhaustive obligations | Obligations are selectively generated by syntactic position and known values | RFC-027 §3.4: report `Unproven` for shapes that cannot be handled; never skip them                                                                                                         |
| SMT translation        | `/` and `%` are translated to SMT-LIB `div` and `mod`                        | RFC-027 §8.3: preserve each operator’s semantics; do not translate mismatched operators                                                                                                    |
| Units/quotient types   | None                                                                         | Implement as an L4 domain library, outside the RFC-011 core; the type layer provides labels/dimension parameters                                                                           |

**Note**: choosing between numeric policies A/B (strict nominal vs. explicit widening lattice) is a
class-D decision requiring user adjudication; first gather red-state data through the type-leak
audit.

The coordinated design of the width lattice and conversions appears in the
[B1 design draft](./numeric-widths.md), with pending decisions concentrated in its §16.

### 9.4 RFC-039: Stages, Obligations, Architecture

| Provision              | Current state                      | Revision                                                                                                                                                    |
| ---------------------- | ---------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Stage table            | 12 stages; no certificate check    | Add candidate `VerificationElaboration`/`CertificateCheck` stages, or explicitly place certificate checking within TypeCheck                                |
| Obligation ledger      | Survey of `TypeCheckResult` fields | If certificates/obligations cross stages, register them in `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture; keep them in-tree in stage 1 where possible |
| LSP capability routing | Existing semantic indexes          | Add a read surface for obligations/counterexamples/failed certificate steps; test registration and consumption                                              |
| ProgramKind/Stage::ALL | Exhaustive enumeration             | New stages require new variants and updated topology/skip reasons; manual wiring is forbidden                                                               |

### 9.5 RFC-009 / RFC-009a: Resources and Ownership

| Provision       | Current state                                           | Revision                                                                                 |
| --------------- | ------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Ownership model | Move/Dup/borrow tokens, SMT back edges                  | Add resource logic/protocol types (stage 6); ownership becomes a resource predicate      |
| IO/FFI          | No resource protocols                                   | Add handle/protocol/environmental axioms; `unsafe` boundary contracts                    |
| Concurrency     | spawn/shared library values and Future result protocols | Add task scopes, cross-task capabilities, explicit dependencies; do this last in stage 6 |

### 9.6 RFC-036 / RFC-013: Testing and Diagnostics

- Testing: add adversarial certificate/kernel tests, mutation tests, and test forms for coverage
  certificates to the test specification.
- Diagnostics: preferentially reuse E4018 (refinement violation)/E4023 (unable to prove);
  certificate rejection uses `UnprovenReason::BeyondKernel` wording and adds no new code-table
  entry.
- If a new code is needed, synchronize `locales/zh.json`/`locales/en.json` and the generator; this
  design phase does not perform that work.

### 9.7 Child RFC-027c: L2 Relational Specifications

**Why it is needed**: L2 needs a new **semantic object** (inter-program relations/proof
obligations), but **no new keywords**; the surface uses existing `Type` families/refinements/proof
functions and must not be inserted into RFC-027’s “compile-time predicates” main text. A child RFC
preserves RFC-027’s stable contract.

**Scope**:

- Specification surface (Type families/refinements/proof functions; no new keywords);
- Relational semantics (observational equivalence/trace equivalence/refinement/translation
  validation);
- Universal vs. bounded vs. property scope;
- Interface with State/Hoare/certificate kernel;
- Relationship to translation validation/backends (interface only; no backend implementation).

**Adjudication**: the user selected option B (modification + child RFC-027c). **Alternative A** (a
new chapter in RFC-027) was discussed and rejected.

**Draft**: `rfc/draft/027c-relation-specs.md`.

### 9.8 Decision Table

| #   | Decision                                                             | Options                                                                    | Recommendation                                                                                                                         | User adjudication required?                                               |
| --- | -------------------------------------------------------------------- | -------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| D1  | Should `Kernel::check` accept Γ?                                     | Accept/reject                                                              | Accept                                                                                                                                 | Yes (RFC semantic revision)                                               |
| D2  | Numeric-width policy (P1/numeric library)                            | A strict nominal/B explicit lattice/C status quo                           | A (verification code) + B library; core provides only type constructors; see [B1 design draft](./numeric-widths.md)                    | Yes (B1 §16 pending; does not block A-01)                                 |
| D3  | Path joins                                                           | Disjunctive join/path split                                                | Disjunctive join by default, path split as fallback                                                                                    | Yes (design choice)                                                       |
| D4  | Stage-1 trust in proof functions                                     | Bool execution/mandatory proof term                                        | Transitional Bool compatibility + explicit registration; new code uses proof terms                                                     | Yes (trust assumption)                                                    |
| D5  | L2 carrier                                                           | 027c/merge into 027                                                        | **Adjudicated: B (027c)**                                                                                                              | Adjudicated                                                               |
| D6  | Top-level specification form                                         | Two-sided equality/parameter + return refinements/both                     | Start with two-sided equality + postcondition refinements                                                                              | Yes (semantic choice)                                                     |
| D7  | SMT downgrade                                                        | Immediate downgrade/wait for adapter                                       | Measure first (P2-09), then downgrade                                                                                                  | Yes (class D)                                                             |
| D8  | Cross-stage certificates/caching                                     | Stage-1 in-tree/directly cross-stage                                       | Stage-1 in-tree, stage-4 caching                                                                                                       | No (engineering)                                                          |
| D9  | Π/Σ core carrier                                                     | 011c/040/merge into 011                                                    | **Adjudicated: A (011c)**                                                                                                              | Adjudicated                                                               |
| D10 | Order of Π/Σ core and verification layer                             | Core first/parallel prototype/migrate later                                | **Adjudicated: parallel (A/B/C)**                                                                                                      | Adjudicated                                                               |
| D11 | SMT trust strategy                                                   | Small kernel + certificates/verified solver + translation/hybrid           | A small kernel + certificates by default; B/C later                                                                                    | Yes (TCB tradeoff)                                                        |
| D12 | Whether to add keywords to the specification surface                 | Add theorem/requires/ensures/Prop/by / use only existing constructs        | **Adjudicated: no new keywords** (Type families/refinements/proof functions)                                                           | Adjudicated                                                               |
| D13 | Negative-operand semantics of integer `/` and `%`                    | Both truncate toward zero/both floor/maintain status quo and write to SPEC | Maintain the status quo and write it into the language reference; verification layer explicitly rewrites and translates each semantics | Adjudicated: maintain status quo and write it into the language reference |
| D14 | Diagnostic code for the hard termination well-foundedness obligation | Reuse E4021/generic `Unproven` code/new code                               | Reuse E4021                                                                                                                            | Adjudicated: reuse E4021                                                  |
| D15 | Whether to retain RFC-027 §11 automatic dispatch                     | Retain as a design goal/delete and unify under §3.4                        | Delete automatic dispatch; runtime checks are carried by explicit constructs                                                           | Adjudicated: delete automatic dispatch                                    |

**Boundary of D2**: the Π/Σ core treats only `Int(w)`/`Float(w)` as distinct type constructors and
provides reducible `Nat`/`Int` terms and `add`/`mul` to support indices. Widening, overflow,
arithmetic lemmas, and operator-result rules come from the numeric library’s `LibraryRef`/axioms;
the core does not implement arithmetic decision procedures. D2 belongs to P1 type precision and does
not block A-01.

### 9.9 Child RFC-011c: Complete Π/Σ Core

**Why it is needed**: complete Π/Σ is a new core type theory (Π/Σ, inductive families, universes,
defeq, elaboration, termination, erasure), not an increment to RFC-011’s existing “generics/value
dependence” main text; merging it would make RFC-011 unreadable and difficult to review.

**Scope**:

- Π/Σ, inductive families, universes, definitional equality, proof terms, elaboration,
  termination/positivity, erasure;
- Migration interfaces with `MonoType`/HM/monomorphization; activation of `DepFn`; reuse of Σ
  records;
- Interfaces with RFC-027 (kernel/axiom libraries) and 027c (program logic).

**Carrier options**:

| Option | Approach                        | Assessment                                                                                                    |
| ------ | ------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| A      | Modify RFC-011 + child RFC-011c | Recommended; follows 027c’s logic; RFC-011 retains generics/value dependence, while 011c carries the Π/Σ core |
| B      | New top-level RFC-040           | Clean, but top-level and overlapping with RFC-011’s authority                                                 |
| C      | Merge everything into RFC-011   | Overloads RFC-011 and makes review difficult                                                                  |

**Adjudication**: A (011c). As with 027c, RFC-011 retains the generics/value-dependence main text,
while RFC-011c carries the Π/Σ core.

**Draft**: `rfc/draft/011c-dependently-typed-core.md`.

## 10. Implementation Roadmap

### 10.0 WBS (Execution Checklist)

Usage: one declarative sentence per item; check when complete; identifiers are used for
commits/issues; design rationale appears in §1–§9, and stage details in §10.1–§10.10. Completion =
deliverable + corresponding tests/documentation + passing gates; acceptance details are not repeated
here. Progress: 29/76 (P0-00 through P0-03, A-01 through A-10, B-01 through B-05, C-01 through C-04,
D-01, D-02, D-03, M1, M2, and M3 completed).

#### P0 Contracts and Measurement

- [x] P0-00 Write the design outline, three rules, and WBS.
- [x] P0-01 Write the RFC-011c draft (Π/Σ core).
- [x] P0-02 Write the RFC-027c draft (L2 relations and three rules).
- [x] P0-03 Write the RFC-027 revision list (Γ/kernel/SMT/proof functions).

#### Milestone M1

- [x] M1 The tradeoff boundaries of D1–D12 appear in §9.8.

#### A Π/Σ Core (P0.5/P0.6)

- [x] A-01 Define the core Term/Type/Context/Proof representations.
- [x] A-02 Implement Π/Σ, universes, and cumulativity checking.
- [x] A-03 Implement defeq (βδι/η/recursors).
- [x] A-04 Implement bidirectional elaboration, metavariables, and implicit arguments.
- [x] A-05 Connect the `DepFn`/`MonoType`/HM migration interface.
- [x] A-06 Build Π/Σ core tests and corpus.
- [x] A-07 Implement inductive families, recursors, and pattern matching.
- [x] A-08 Implement proof terms, `space`, and erasure.
- [x] A-09 Incorporate termination, positivity, and universe checking into the kernel.
- [x] A-10 Run adversarial/mutation tests.
- [ ] A-11 Connect the core to production: a source-level subset enters the core through elaboration
      and returns to IR; the production roles of the three prototype modules `src/middle/dep_core`,
      `dep_bridge`, and `verification` are determined by the 01-architecture responsibility table.
- [ ] A-12 Adjudicate and implement the core integer representation (RFC-011c Q13).
- [ ] A-13 Migrate and remove legacy paths (RFC-011c §5.10).

#### Milestone M2

- [x] M2 The Π/Σ core MVP passes.

#### B Specification/Implementation Reconciliation and Basic Usability (P0.7)

- [x] B-01 Connect generic constraints end to end (record fields/cross-module/nested).
- [x] B-02 Implement record patterns and exhaustiveness.
- [x] B-03 Incorporate GAT/conditional types/type families/Σ into 011c.
- [x] B-04 Remove unnecessary legacy aliases.
  - Remaining C5/C7/C8/C11 are semantic migrations rather than aliases; tracking appears in #632;
    prioritize functionality and migrate by stage.
- [x] B-05 Establish canonical formatting and an example corpus.

#### Milestone M3

- [x] M3 Basic usability passes.

#### C Verification-Layer Prototype (Parallel)

- [x] C-01 Run an obligation-generation/kernel-skeleton prototype over the existing subset.
  - The prototype is in `src/middle/verification/`: specification → obligation → producer candidate
    → kernel check → three-valued verdict; proof-item checking reuses `dep_core::Kernel` and is not
    connected to the production decision path.
- [x] C-02 Validate the three specification rules in the prototype.
  - The three rules are validated as core-term shapes (record/type family, proposition-returning
    proof function, precondition/postcondition as parameter/return type); elaboration from surface
    syntax to core terms belongs to P1/P2 and is not pretended to be connected by the prototype.
- [x] C-03 Build red-state type-leak cases.
  - Four leak classes (width/join/unknown/proof trust) are permanently recorded in the manual tier
    of `tests/integration/type_leak_audit.rs`; red-state data supports class-D adjudication and
    P1/P2 fixes, without affecting the default suite.
  - Numeric policy (§9.3) and the unknown boundary (§3.3) are class-D decision points; this item
    provides adjudication data only and does not change the production decision path.
- [x] C-04 Build prototype diagnostics/proof-status interfaces.
  - `ProofState`/`ObligationView` reuse E4023/E4018 and add no diagnostic codes; failure diagnostics
    include the proposition, reason, and location.

#### D Exhaustive Obligations (Current Pipeline, Parallel)

Track identifiers are unrelated to error classes. This track changes only obligation generation and
adjudication in the current pipeline and does not depend on the Π/Σ core.

- [x] D-01 Build red-state cases for lost obligations.
  - The six shapes in §1.2.6 and the translation infidelity in §1.2.7 are recorded in
    `tests/integration/type_leak_audit.rs`; unfixed shapes remain in the manual tier and move into
    the default path after turning green; this item provides criteria only and does not change the
    production decision path.
- [x] D-02 Generate obligations at every expression position; report `Unproven` for shapes that
      cannot be handled; never skip them.
  - Unified expression traversal covers control flow and compound expressions; arguments that cannot
    be formalized report E2031, and the syntactic-position audit has moved into the default path.
- [x] D-03 Do not skip obligations with unknown values or multiple free variables: if they cannot be
      determined, report `Unproven`.
  - Unknown values and multivariable symbolic constraints continue into three-valued adjudication;
    when curried outer layers or imported calls cannot be aligned, conservatively report E2031,
    while valid refinement evidence continues to pass; loop-exit verification remains handled by
    D-05.
- [ ] D-04 Refined-variable self-loop: re-verify the variable’s own type constraint after
      assignment.
- [ ] D-05 Verify loop invariants as a whole at exits (back edges, `break`); do not assume the
      invariant inside the loop body.
- [ ] D-06 Fail closed on termination obligations: explicitly adjudicate measures on `while true`;
      both well-foundedness and decrement must be `Proved`, with measures adjudicated by path.
  - The hard well-foundedness obligation is a user-visible behavioral change (class D/F) and has
    been adjudicated; `explicit_termination_measure.yx` is rewritten accordingly.
- [ ] D-07 Add faithful per-operator dual tests for SMT translation; do not translate unfaithful
      operators.
- [ ] D-08 Regenerate corpus/IR baselines and register behavioral changes by semantic-correction
      route.

#### P1 Type Precision

- [ ] P1-01 Fix numeric width and operator-result types.
- [ ] P1-02 Add explicit widening/narrowing.
- [ ] P1-03 Add path joins/disjunctions.
- [ ] P1-04 Tighten unknown/`TypeRef("?")`.
- [ ] P1-05 Add nominal-type cases, establishing red before green.
- [ ] P1-06 Regenerate corpus/IR baselines.

#### P2 Kernel

- [ ] P2-01 Build the kernel module and interfaces.
- [ ] P2-02 Connect proof terms/defeq/universes/inductive families/termination/erasure.
- [ ] P2-03 Connect LogicSignature axioms/libraries.
- [ ] P2-04 Connect Γ/Assumption/ModelCheck.
- [ ] P2-05 Downgrade SMT to hints/certificates.
- [ ] P2-06 Run adversarial tests for forged/tampered/unregistered axioms.
- [ ] P2-07 Run mutation tests that must fail when the kernel is removed.
- [ ] P2-08 Add a proof-producing adapter: register rules such as `linarith` in the signature and
      expand `unsat` into replayable steps.
- [ ] P2-09 Measure SMT-downgrade impact: list obligations in the current corpus that pass only
      through SMT implication (“measure first” in D7).

#### P3 Path State

- [ ] P3-01 Connect the three State projections.
- [ ] P3-02 Add branch joins/disjunctions.
- [ ] P3-03 Connect loop invariants and call contracts.
- [ ] P3-04 Run zero-drift/classification tests over the corpus.

#### P4 L2 Slice

- [ ] P4-01 Implement the three-rule specification surface, including quantified and bound-variable
      forms in predicate bodies (the implementation state of RFC-027 “Syntax”).
- [ ] P4-02 Write reference/optimized implementations.
- [ ] P4-03 Perform pure-function/bounded/structural-induction checking.
- [ ] P4-04 Pass one business-equivalence theorem end to end.
- [ ] P4-05 Measure specification lines/automatic proofs/verification time.

#### Milestone M4

- [ ] M4 The kernel + L2 slice runs on the core.

#### P6 IO/Resources

- [ ] P6-01 Implement resource types/protocols.
- [ ] P6-02 Implement resource Hoare/frame rules.
- [ ] P6-03 Build environmental axioms/runtime monitoring.
- [ ] P6-04 Run sequential single-resource → multi-resource → concurrency tests.
- [ ] P6-05 Build rejection cases such as use-after-close.

#### P7 Domain Libraries

- [ ] P7-01 Build a business-domain vertical slice.
- [ ] P7-02 Build a system-domain vertical slice.
- [ ] P7-03 Build a simulation-domain vertical slice.

#### X Cross-Cutting

- [ ] X-01 Build a canonical formatter.
- [ ] X-02 Build LSP/diagnostics/proof status.
- [ ] X-03 Build an example corpus and toolchain examples.
- [ ] X-04 Connect CI/sha acceptance gates.
- [ ] X-05 Synchronize RFC/SPEC documentation.
- [ ] X-06 Review each stage against the rule budget.

### 10.1 Stage Summary

| Stage                                           | Tasks                                                                                                                                                                                              | Dependencies  | Acceptance                                                                                                                                    | Risk                 |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| P0 Contracts and measurement                    | Finalize this document; type-leak audit red-state cases; RFC-027c/011c revision drafts                                                                                                             | —             | Decision table D1–D15 has conclusions; audit has a failure list/classification                                                                | Decision delays      |
| P0.5 Π/Σ core skeleton                          | Π/Σ, universes, defeq, elaboration; activate DepFn; MonoType/HM migration interface                                                                                                                | P0’s D9       | Dependent functions/pairs, universes, and defeq work end to end; corpus migration classified                                                  | Largest work unit    |
| P0.6 Inductive families/proof terms/termination | Inductive families/recursors/proof terms/termination/positivity/erasure                                                                                                                            | P0.5          | Vec/Eq/Fin inductive families; proof-term checking; termination/positivity/erasure                                                            | Research-grade       |
| P0.8 Exhaustive obligations (parallel track D)  | Current pipeline fail-closed: obligation locations, unknown values, multiple free variables, self-loops, loop-exit verification conditions, hard termination obligations, faithful SMT translation | —             | Red-state cases turn green; valid programs have zero regressions (or itemized class-D adjudication); baselines regenerate in the same commit  | Destructive          |
| P1 Type precision (on the Π/Σ core)             | Numeric width/implicit conversion/path joins/unknown; red → green; baselines                                                                                                                       | P0.5, D2/D3   | Red-state cases turn green; valid programs have zero regressions (or itemized class-D adjudication); numeric widths follow the library policy | Destructive          |
| P2 Kernel (dependent checker)                   | Proof-term checking/defeq/universes/inductive families/termination/erasure; LogicSignature axiom library; SMT downgrade; adversarial tests                                                         | P0.5/P0.6, P1 | Proof-term type checking; forged/unregistered axioms are rejected; no bypass to `Proved`                                                      | Larger trust surface |
| P3 Path state                                   | State/join; branch disjunction; loop-invariant interface; integration with P1/P2                                                                                                                   | P1, P2        | Refinements survive after `if`; loop invariants are checkable; corpus has zero drift or is classified                                         | State explosion      |
| P4 L2 slice                                     | Type families/refinements/proof functions; ref/opt; pure functions + bounded/structural induction; certificate kernel; metrics                                                                     | P2, P3        | One business-equivalence theorem passes; specification lines/automatic-proof rate/verification time are measured                              | Specification cost   |
| P6 IO/resources                                 | Resource types/protocols/frames/environmental axioms; sequential single-resource → multi-resource → concurrency                                                                                    | P2, P3        | Type errors such as use-after-close; environmental contracts are auditable                                                                    | Concurrency hardest  |
| P7 Domain libraries                             | Business (Money/permutations), system (resources), simulation (tensors/units/conservation)                                                                                                         | P4, P6        | One vertical slice per domain; metrics                                                                                                        | Scope creep          |

### 10.1a Parallel Tracks (Adjudicated)

D10 selects parallelism. The tracks are as follows (track D was added after the obligation-loss
audit on 2026-12-12):

| Track                                                         | Contents                                                                                                                                                              | Start–End | Merge point                                        |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- | -------------------------------------------------- |
| A Π/Σ core                                                    | P0.5/P0.6: Π/Σ, inductive families, universes, defeq, elaboration, proof terms                                                                                        | P0 →      | M2 core MVP                                        |
| B Specification/implementation reconciliation/basic usability | Generic constraints/record patterns usable; incorporate GAT/conditionals/type families/Σ                                                                              | P0 →      | M1 boundary; M3 basic usability                    |
| C Verification-layer prototype                                | Type-leak audit; kernel skeleton; L2 specification draft; prototype over the existing subset                                                                          | P0 →      | Connect to the kernel after M2/M3; M4 L2 slice     |
| D Exhaustive obligations                                      | Current pipeline fail-closed: exhaustive obligation generation, self-loops, loop-exit verification conditions, hard termination obligations, faithful SMT translation | P0 →      | Does not depend on A/B/C and may land before P1/P2 |

Merge points:

- M1: The tradeoff boundaries of D1–D12 appear in §9.8; D2 belongs to the P1 numeric-library
  strategy.
- M2: The Π/Σ core MVP (Π/Σ/defeq/elaboration) is usable, and track C migrates to the core.
- M3: Basic usability (generic constraints/record patterns) passes; A/B are aligned.
- M4: The kernel + L2 slice runs on the core.
- Track D has no milestone: each item is integrated directly into the current pipeline, and
  categories 5 and 6 of `tests/integration/type_leak_audit.rs` subsequently turn green.

Tracks do not block one another; interfaces/contracts are aligned at M1. No track may bring a
“spec-only feature” into a merge.

P5 has been removed (no LLM/external-generator framework is introduced); P6/P7 numbering is
retained.

### 10.2 P0: Contracts and Measurement

Deliverables:

- Finalized version of this document (design outline);
- RFC-027 revision list (Γ argument, SMT landing criteria, proof-function trust);
- RFC-011/010/SPEC revision drafts (numeric/path/unknown);
- RFC-011c draft (Π/Σ core);
- RFC-039 stage/obligation revision draft;
- Conclusions for decision-table entries D1–D12.

Not done: production-code changes; only temporary patches/measurements in a scratch batch tree.

### 10.2a P0.5: Π/Σ Core Skeleton

Tasks:

1. Π/Σ representation and checking; activate `DepFn`; `MonoType`/HM migration interface;
2. Universes/cumulativity/`space`/proof irrelevance;
3. Definitional equality (βδι/η/recursors); normalization/convertibility;
4. Elaboration: bidirectional checking/metavariables/implicit arguments/error messages;
5. Tests: dependent functions/pairs, universes, defeq; classify migration of the existing corpus.

Acceptance: dependent functions/pairs, universes, and defeq work end to end; migration
list/classification; existing corpora are not broken (or each change is adjudicated).

### 10.2b P0.6: Inductive Families/Proof Terms/Termination

Tasks:

1. Inductive families/recursors/pattern matching (Vec/Eq/Fin/List);
2. Proof terms/`space`/proof irrelevance/erasure;
3. Incorporate termination/positivity/universe checking into the kernel;
4. Interface with the RFC-027 kernel/axiom libraries.

Acceptance: inductive families/recursors work end to end; proof-term checking;
termination/positivity/erasure criteria; adversarial tests.

### 10.2c P0.7: Specification/Implementation Reconciliation (Parallel Track B)

Tasks:

1. Comparison matrix: every feature of the type-system spec × specification chapter × implementation
   location × test × target stage;
2. Generic constraints: `T: Add` end to end (record fields/cross-module/nested); fix gaps;
3. Record patterns: parser/checker/exhaustiveness; make usable from zero;
4. GAT/conditional types/type families/Σ: incorporate into 011c; explicitly defer/delete anything
   that cannot be incorporated;
5. Rules: 011c adds no spec-only features; every feature has an implementation and acceptance plan.
6. Canonical/legacy/deletion: choose a canonical form for every synonym/alias; delete unnecessary
   legacy forms immediately; register deletions as class D.

Acceptance: complete matrix; generic constraints/record patterns pass end to end;
GAT/conditionals/type families/Σ have destinations; no spec-only features.

### 10.2d P0.8: Exhaustive Obligations (Parallel Track D)

Before the kernel lands, the current pipeline must report an error for “obligations it cannot
handle.” This track changes only obligation generation and adjudication in the current pipeline and
does not depend on the Π/Σ core.

Tasks:

1. Generate obligations at every expression position; report `Unproven` for shapes that cannot be
   handled;
2. Do not skip obligations with unknown values or multiple free variables;
3. Refined-variable self-loop: re-verify after assignment;
4. Verify loop invariants as a whole at exits (back edges, `break`), without assuming the invariant
   inside the loop body;
5. Fail closed on termination obligations: explicitly adjudicate measures on `while true`; both
   well-foundedness and decrement must be `Proved`, with measures adjudicated by path;
6. Add faithful per-operator dual tests for SMT translation; do not translate unfaithful operators;
7. Regenerate corpus and IR baselines, registering behavioral changes by semantic-correction route.

Acceptance: categories 2, 5, and 6 of `type_leak_audit.rs` turn green without changing assertions;
control programs still report their original diagnostic codes; programs that previously conformed
have zero regressions (corpus entries that passed because obligations were skipped are classified
individually: class A fixes the implementation, while D/F classes are adjudicated first); the hard
termination obligation has been adjudicated, and `explicit_termination_measure.yx` is rewritten as a
positive example with a lower-bound refinement plus a negative example.

### 10.3 P1: Type Precision (on the Π/Σ Core)

The implementation locations for numeric widths and implicit conversions follow the
[B1 design draft](./numeric-widths.md); the core treats only `Int(w)`/`Float(w)` as distinct type
constructors (§9.8, D2 boundary) and does not implement arithmetic decision procedures.

Tasks:

1. Numeric width: `Int32+Int64` in both orders, `Int32*Int32`, `Mod`, `Float32+Float64`, and
   `Int+Float`; establish red before green;
2. Implicit conversion: Int→Float at assignment sites; explicit `widen`/`narrow`;
3. Path join: `y >= 0` after `y = if x > 0 { x } else { -x }`; disjunctive join or path split;
4. Unknown: `TypeRef("?")` produces an error/Unproven in verification code; FFI contracts;
5. Nominal types: mixing `UserId`/`OrderId` and `Int`/`Count`.

Acceptance: every red-state case establishes red before green; valid programs have zero regressions
(itemized class-D adjudication); corpus/IR baselines regenerate in the same commit.

### 10.4 P2: Kernel (Dependent Type Checker)

Tasks:

1. Kernel = dependent type checker: proof-term checking, defeq, universes/inductive
   families/termination/erasure;
2. `LogicSignature` as the axiom/library interface (classical/quotient/extensionality/SMT
   lemmas/environmental contracts);
3. Retain `Certificate`/`ProofStep` as the transition form for external lemmas;
4. Integrate `predicate.rs`: `Unsat`→hint; `Sat`→ModelCheck; `Proved`→kernel;
5. Adversarial/mutation tests: tampering/hash replacement/unregistered axioms/fake Γ/bad
   models/over-budget; removing the kernel must fail.

6. Proof-producing adapter (P2-08) and SMT-downgrade impact measurement (P2-09).

Acceptance: proof-term type checking; forged/unregistered axioms are rejected; no bypass to
`Proved`; SMT conclusions do not constitute `Proved`; RFC-027 §8.3/§8.7 are updated; class-D
behavioral changes are adjudicated.

### 10.5 P3: Path State

Tasks:

1. Unified interpretation of `State = (Γ, Ω, Ρ)`; elevate `check_predicate`;
2. `FlowSensitiveGamma::join`; branch disjunction; kill/barrier rules;
3. Loop-invariant interface (provided by a person/tool; the compiler does not guess);
4. Integration with Σ/resource assertions;
5. Tests: branch joins, loop invariants, path splitting.

Acceptance: refinements survive joins; obligation generation is exhaustive, and shapes that cannot
be handled report `Unproven`; loop invariants are checkable; unknown is never treated as known.

### 10.6 P4: L2 Slice

Tasks:

1. Minimum specification surface (Type families/refinements/proof functions; no new keywords),
   including quantified and bound-variable forms in predicate bodies;
2. Reference implementation + optimized implementation + theorem;
3. Checker for pure functions/bounded verification/structural induction;
4. Proof-term/certificate kernel checking;
5. Metrics: specification lines/automatic-proof proportion/verification time.

Acceptance: one business-equivalence theorem passes; failures provide counterexample/obligation
diagnostics; no silent acceptance.

### 10.8 P6: IO/Resources

Tasks:

1. Resource types/protocols; linear/affine;
2. Resource Hoare/frame rules;
3. Environmental axiom libraries/runtime monitoring;
4. Sequential single-resource → multi-resource → concurrency.

Acceptance: use-after-close/double-close/protocol-order violations are rejected by types/proofs;
environmental contracts are auditable.

### 10.9 P7: Domain Libraries

- Business: Money/units/permutation invariants/reconciliation;
- System: resources/protocols/FFI contracts/concurrency;
- Simulation: tensors/units/conservation/reference-kernel equivalence.

Build only one vertical slice per domain; do not use “the complete domain library” as stage
acceptance.

### 10.10 Do Not Do These Now

- Lean’s mathematical library, tactic ecosystem, or full mathlib (this is not a general theorem
  prover);
- Complete IO/concurrency Hoare logic (stage 6);
- Core implementations of groups/quotient types/units/physics/simulation (touch these only when
  building domain-library slices);
- Native backends or translation validation (separate system-level design);
- Mathematical formalization not required for program verification.
- No LLM/external-generator framework; code/specifications/proofs generated by LLMs or tools are
  merely external inputs.

## 11. Acceptance and Metrics

### 11.1 Kernel soundness

| Test                                                           | Expected result                       |
| -------------------------------------------------------------- | ------------------------------------- |
| Tamper with a certificate step’s conclusion                    | Unproven                              |
| Proof-term type mismatch                                       | Unproven                              |
| Unregistered axiom/library entry                               | Unproven                              |
| Replace `signature_hash`                                       | Unproven                              |
| Unregistered rule                                              | Unproven                              |
| Certificate carries a fake Γ / Assumption is not in the real Γ | Unproven                              |
| Sat model does not satisfy the negated proposition             | Unproven (must not be Disproved)      |
| Exceed the replay-step limit                                   | Unproven                              |
| Valid certificate                                              | Proved, and `checked` is reproducible |

Adversarial tests must include “red before green” evidence; removing the kernel must fail (mutation
testing).

### 11.2 Type Precision

- Numeric: both operand orders, widths, mixed types, `Mod`, and `Float32/Float64`;
- Path: disjunctions/refinements after joins;
- Unknown: rejected by verification code;
- Nominal: mixed types are rejected or explicitly converted.
- Obligations: all six shapes in §1.2.6 report errors (parallel track D);

### 11.3 End-to-End

- A business-equivalence theorem (P4) passes;
- Specification lines/automatic-proof proportion/verification time/false-positive rate are measured;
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

- P1/P2 behavior changes (width rejection, SMT-only becoming Unproven) are class D: require user
  adjudication + baseline regeneration in the same commit + manual diff review.
- Behavioral changes in parallel track D fall into two classes: those violating existing provisions
  (§1.2.6’s first five rows and termination path obligations) establish red before green as class A;
  the hard termination well-foundedness obligation has been adjudicated as class D/F (R-26), reusing
  diagnostic E4021 (D14).
- Do not “fix” corpus/IR snapshots merely because they turn red; classify first, then change them.
- Do not delete tests to turn them green; test retirement requires passing all three gates
  (provisions/history/proof).

## 12. Risks and Open Questions

### 12.1 Risks

| Risk                                   | Description                                                                                  | Mitigation                                                                                |
| -------------------------------------- | -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| General equivalence is undecidable     | Universal equivalence cannot be automated for arbitrary programs                             | Restrict to fragments/bounded/property scope; report Unproven rather than guessing        |
| Specification bottleneck               | Formalizing business intent is expensive; an incorrect specification yields incorrect proofs | External drafting + human confirmation; reference implementations lower the barrier       |
| Trust chain                            | The kernel is trusted, but interpreters/backends/environments are not covered by proofs      | Explicit stage-1 registration; stage-2 proof terms; system-level translation validation   |
| Π/Σ core                               | Elaboration/defeq/termination/universes/inductive families/migration are research-grade      | Stage P0.5/P0.6; begin with Π/Σ/defeq/elaboration; defer inductive families/proof terms   |
| Performance                            | Certificate generation/replay/caching may slow compilation                                   | Budgets/incremental processing/caching; begin with small fragments                        |
| External proof-generation errors       | External proofs are outside the TCB by default                                               | Kernel rejection; diagnostic remediation; no silent acceptance                            |
| Incorrect axioms                       | An incorrect axiom makes a proof meaningless                                                 | manifest/hash/auditing; small kernel; split axioms by domain                              |
| Scope creep                            | Business/system/simulation/groups/units all appear desirable                                 | One core, multiple libraries; one vertical slice per stage                                |
| Specification/implementation inversion | Specifications run ahead of usable basic features                                            | §10.2c comparison matrix; basic-usability parallel track; 011c adds no spec-only features |
| RFC process                            | Reviewing revisions/new RFCs is costly                                                       | Start with 027c/011c; prioritize modification                                             |

### 12.2 Open Questions

1. Should the initial top-level specification be `impl ≡ ref` or pre/postconditions? (D6)
2. What form and trust level should a bounded-verification “coverage certificate” have?
3. How should disjunctive size at path joins be controlled (pruning/abstraction)?
4. How can typed proof terms coexist with existing `Bool` proof functions?
5. Who maintains and versions environmental axioms for resources/IO?
6. When and through what interface do groups/quotient types/units enter L4?
7. What is the backend interface and system-level roadmap for translation validation?
8. What is the contract for certificate caching/cross-module exports (stage 4)?
9. What is the SMT trust strategy: small kernel + certificates / verified solver + translation in
   the TCB / hybrid? (D11)
10. How are the core integer representation and q determined (RFC-011c Q13, Q14)?
11. Current behavior when a termination obligation is undecided under wasm has not been measured;
    the target behavior is an error when proof fails (RFC-027 “Open Questions”).

### 12.3 Unverified Items

- Existing behavior cited in §1.2.1–§1.2.5 comes from repository searches/reading, with the
  red-state cases in `tests/integration/type_leak_audit.rs` as the authority; §1.2.6 and §1.2.7 are
  measurements taken on 2026-12-12 at revision `60166139e`.
- RFC provision and section numbers follow the current `dev` main text; recheck before making
  revisions.
- Performance/coverage figures have not been measured before P4 and must not be fixed as targets.

## 13. Appendix

### 13.1 Terminology

| Term               | Meaning                                                                                                                                                        |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| State              | Path conditions + refinements + resource assertions at a program point                                                                                         |
| Transition         | Hoare triple `{P} stmt {Q}`                                                                                                                                    |
| Spec               | Pre/postconditions, two-sided equality, invariants (expressed with Type families/refinements)                                                                  |
| Certificate        | Proof term/derivation sequence (a proof term under Π/Σ)                                                                                                        |
| Producer           | A component outside the TCB that produces candidate certificates/hints (SMT/symbolic execution/proof search); this does not imply an unreliable implementation |
| Kernel             | The sole trusted proof checker/replayer                                                                                                                        |
| CheckedCertificate | A certificate verified by the kernel                                                                                                                           |
| VC                 | Verification condition                                                                                                                                         |
| SP/WP              | Strongest postcondition/weakest precondition                                                                                                                   |
| Γ/Ω/Ρ              | Path conditions/refinement map/resource assertions                                                                                                             |
| Π type             | Dependent function type `(x: A) -> B(x)`                                                                                                                       |
| Σ type             | Dependent pair `(x: A, B(x))`                                                                                                                                  |
| Inductive family   | Indexed inductive type (Vec/Eq/Fin)                                                                                                                            |
| Proof term         | An inhabitant of a proposition; Curry-Howard                                                                                                                   |
| Elaboration        | Implicit arguments/metavariables/bidirectional checking                                                                                                        |
| defeq              | Definitional equality after βδι/η/recursor reduction                                                                                                           |
| Universe           | `Type_n` (internal level); prevents Girard’s paradox; propositions and data share universes, distinguished by the `space` reading                              |
| Erasure            | Proofs/compile-time terms do not enter the runtime                                                                                                             |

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

Acceptance points: same currency; nonnegative; discount range; pre/post-optimization equivalence;
proof-term/certificate kernel checking.

> It has been adjudicated not to add keywords: specifications use `Type` families + proof functions;
> the current syntax follows RFC-027 §4.3.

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
| [B1 Numeric Widths and Conversions Design](./numeric-widths.md)                                                 | Width lattice/conversions/overflow; pending decisions in its §16 |
| [test-specification](../test-specification.md)                                                                  | Test style/admission                                             |
| [coding-rules](../coding-rules.md)                                                                              | Code rules                                                       |
| [docs-rules](../docs-rules.md)                                                                                  | Documentation rules                                              |

Code entry points: `src/frontend/core/sema/proof/` (proof pipeline), `layers/predicate.rs`
(refinements), `layers/equivalence.rs` (equality), `judgement.rs` (decision points),
`proof_execution.rs` (proof functions), `src/driver/stage.rs` (stages), and
`src/driver/obligations.rs` (obligation ledger).

### 13.4 Change List (Synchronize During Implementation)

| Category               | Files/Directories                                                                                                                                | Change                                                                                                                    |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- |
| Π/Σ core               | `src/middle/dep_core/`, `src/middle/dep_bridge/` (prototypes, with no production call sites)                                                     | Π/Σ/universes/defeq/inductive families/proof terms/erasure; MonoType/HM migration                                         |
| Kernel                 | `src/middle/verification/` (prototype, with no production call sites); the production integration point is determined by P2-01                   | Obligations, `LogicSignature`, certificates, producer candidates, kernel checking; integrate `predicate.rs`               |
| Proof types            | `src/frontend/core/sema/proof/`                                                                                                                  | CheckVerdict; certificate/proposition types; Γ argument                                                                   |
| Refinement layer       | `src/frontend/core/sema/layers/predicate.rs`                                                                                                     | Integrate the kernel; downgrade SMT; ModelCheck                                                                           |
| Exhaustive obligations | `sema/checker/refinement.rs`, `sema/proof/dep_graph.rs`, `sema/proof/smt/translate.rs`, `sema/layers/predicate.rs`, `sema/layers/termination.rs` | Exhaustive obligations; self-loops; loop-exit verification conditions; hard termination obligations; faithful translation |
| Path state             | `assumptions.rs`, `checker/refinement.rs`                                                                                                        | Join; State interpretation; loop invariants                                                                               |
| Basic usability        | parser/checker/pattern matching                                                                                                                  | Generic constraints end to end; record patterns; exhaustiveness                                                           |
| Numeric precision      | `operators.rs`, `inference/expressions/mod.rs`, `solver.rs`, `operator_interfaces.rs`                                                            | Nominal widths; explicit widening; operator axioms                                                                        |
| Unknown types          | `types.rs`, `checker/interface.rs`, IR/lowering                                                                                                  | Tighten `TypeRef("?")`; FFI contracts                                                                                     |
| L2                     | Syntax/frontend/checker                                                                                                                          | Type families/refinements/proof functions; vertical slice                                                                 |
| Diagnostics            | `codes/e4xxx.rs`, `locales/*`                                                                                                                    | Reuse E4018/E4023; add new codes if necessary                                                                             |
| Stages/obligations     | `driver/stage.rs`, `driver/obligations.rs`, 01-architecture                                                                                      | Register new stages/obligations                                                                                           |
| Tests                  | `sema/kernel/tests/`, `layers/tests/`, `tests/integration/`                                                                                      | Adversarial/mutation/end-to-end                                                                                           |
| Baselines              | `tests/baselines/`, `src/middle/ir/tests/snapshots/`                                                                                             | Regenerate class-D changes in the same commit                                                                             |
| Documentation          | RFC-027/011/010/039, SPEC, this design                                                                                                           | Revise/add 027c/011c                                                                                                      |

### 13.5 Non-Goals and Follow-Up

After this design is complete, the following work units remain outside its scope:

- Complete IO/concurrency/ownership Hoare logic;
- Native backends/translation validation/system-level work;
- Group/quotient/unit/physics/simulation domain libraries;
- Lean mathematical libraries/tactic ecosystems (this is not a general theorem prover).

---

## 14. Conclusion

The core of this design can be summarized in one sentence: **programs are state transitions, types
are path-sensitive state predicates, specifications are relations, certificates are checked by a
small kernel, SMT/proof search remain outside the TCB by default, and conclusions require
certificates; they may be promoted after verification.** It uses complete Π/Σ as its language
foundation and combines types/proofs/program logic/ownership/automation into an auditable acceptance
compiler. It is not a Lean clone; its differentiation lies in program logic and acceptance
engineering.

Priority: **Π/Σ core first, then type precision, then the kernel, then path state, then the L2
slice, and finally IO/resources/domain libraries.** Engineering proceeds along parallel tracks: A
Π/Σ core, B specification/implementation reconciliation/basic usability, and C verification-layer
prototype; the M1 boundaries land first to prevent “specification promises > implementation
availability.” No stage uses “a stronger design” as a selling point; acceptance means “certificates
pass the kernel, diagnostics are remediable, and types lose no information.”

This document is a design outline; RFC revisions use Section 9 as their checklist, and
implementation uses Section 10 as its roadmap. The next step is parallel track D (§10.0, D-04
onward: exhaustive obligations in the current pipeline) and production integration of the core (A-11
onward, RFC-011c).
