---
title:
  'RFC-027c: L2 Relation Specifications (Program Equivalence, Refinement, and Translation
  Validation)'
status: 'Draft'
author: 'Chenxu'
created: '2026-12-07'
updated: '2026-12-12'
issue: '#603'
group: 'rfc-027'
impl_status: 'not-started'
---

# RFC-027c: L2 Relation Specifications (Program Equivalence, Refinement, and Translation Validation)

> **Parent RFC**:
> [RFC-027: Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md)
>
> **Dependencies**: [RFC-011c: Complete Π/Σ Core](./011c-dependently-typed-core.md) (the carrier for
> proof terms and program logic),
> [RFC-010: Unified Type Syntax](../accepted/010-unified-type-syntax.md),
> [RFC-010b: Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md),
> [RFC-027a: Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md),
> [RFC-039: Compiler Architecture](../accepted/039-compiler-architecture.md).
>
> **Status**: Draft. The specification/kernel contract of 027 remains unchanged; this document
> defines the semantic objects and proof obligations of L2.
>
> **Review prerequisite**: This document is reviewed alongside RFC-011c. 011c provides the
> language/proof-term core, while 027c provides the program logic and relational semantics.

## 1. Summary

This document defines the **L2 relation layer**: specifications between programs, including
observational equivalence, refinement, trace equivalence, and translation validation.

The specification surface follows the three existing rules:

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function returning a proposition type;
3. A precondition is the parameter type; a postcondition is the return type.

What 027c adds is the **semantic objects and proof obligations**: programs are lowered to the
compiler-internal sequential core `Stmt`, with the state `State`, transition relation `Exec`, Hoare
judgment `Hoare`, relational Hoare judgment `RelHoare`, behavioral refinement `Refines`, and
equivalence `Equiv` supplied as prelude types. The set of source keywords remains unchanged; names
such as `Hoare`/`Equiv` are prelude type names, and foundational specifications use only `Type`
families and proof functions.

Proof terms are checked by the RFC-011c kernel. Symbolic execution, SMT, and proof search are
producers outside the TCB; `unsat` does not establish `Proved`. The Hoare/relational Hoare rules are
given as inductive definitions and checked by kernel derivation. Their soundness relative to `Exec`
is a metatheorem, included in the trust surface and subjected to adversarial testing.

## 2. Motivation

### 2.1 Coverage of the Existing RFC-027

RFC-027 covers refinement assertions and compile-time predicates for a single program: predicates
over arguments and return values, path conditions Γ, loop invariants, and termination measures. It
is sufficient for properties such as “the input satisfies `Positive`, and the output satisfies
`NonNegative`.”

L2 addresses a different class of questions: **relations between two programs**. Typical scenarios
include:

- Business: an optimized implementation `total_opt` and a reference implementation `total_ref`
  produce the same total price for every shopping cart;
- Data structures: `append` preserves length, and `sort` preserves the multiset;
- Physics/control: two integrators preserve the same energy bound at the same time step, or an
  implementation and a reference model are equivalent within a tolerance;
- Compilers: step-by-step translation validation from source program to IR and from IR to machine
  code.

The proposition bodies of these specifications contain multiple function calls and therefore exceed
the scope of the main text of RFC-027 on “single-program refinement.” Putting relational semantics
into 027 would make its contract impossible to review; the design outline §9.7 has already decided
to carry it in the sub-RFC 027c.

### 2.2 Design Requirements

1. **The specification surface retains three rules**: relational specifications use `Type` families
   and proof functions; no `theorem`/`requires`/`ensures`/`invariant`/`equiv` keywords are
   introduced.
2. **Proof terms enter the kernel**: relational proofs are terms of 011c, checked by the same
   dependent type checker; no separate verifier is introduced.
3. **Semantic objects are explicit**: programs, states, transitions, behaviors, refinement,
   equivalence, and translation validation all have types and judgments; implementations do not rely
   on implicit conventions.
4. **Automation is replaceable**: symbolic execution, SMT, and proof search all produce candidate
   proofs/counterexamples; the kernel is the sole exit.
5. **Scopes are declarable**: the universal, bounded/business-domain, and property scopes are
   expressed in specification types; bounded verification includes a coverage certificate.
6. **Compatibility**: the pre/post/refinement specifications of the existing RFC-027 become
   property/partial-correctness fragments of 027c; existing program behavior remains unchanged.

### 2.3 Non-Goals

- Do not implement a compiler backend or a concrete translation-validation pass; this document
  defines only interfaces and proof obligations.
- Do not implement complete logic for concurrency, IO, or resource protocols (Stage 6).
- Do not introduce new keywords or a second file suffix.
- Do not validate whether a specification matches business intent; specifications are confirmed by
  humans.
- Do not claim that the soundness of relational Hoare logic relative to operational semantics has
  been formally proved; this document provides the rules and trust boundary.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                            |
| --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressiveness  | Can express `total_opt ≡ total_ref`, length preservation by `append`, a momentum postcondition for `step`, and a `source ≡ IR` interface             |
| Checkability    | Relational proofs are core terms; the kernel checks them according to the rules of 011c                                                              |
| Automatability  | Pure functions, bounded domains, and structural induction are implemented first; universal equivalence is extended later                             |
| Trustworthiness | Producers are outside the TCB; `unsat` does not establish `Proved`; counterexamples are confirmed by the kernel                                      |
| Compatibility   | The three rules remain unchanged; the 027 contract remains unchanged; existing accepted program behavior is preserved                                |
| Diagnosability  | A missing invariant/contract, insufficient scope coverage, or relational failure each yields a general rule + minimal counterexample + suggested fix |

### 3.2 Rule Budget

The goal of this document is **zero new syntax**. New content is limited to prelude types and proof
obligations:

1. **The syntax rule set remains unchanged**: the three specification rules and two conventions
   follow design outline §5.1a.
2. **New prelude type names**: `State`, `Stmt`, `Exec`, `Hoare`, `RelHoare`, `Refines`, `Equiv`, and
   `TransVal`. These names belong to the library; the set of source keywords remains unchanged.
3. **No restrictions are removed**: 027c introduces no keywords and removes no rules from 027.

Answers to the rule-budget gate:

| Question                                                                      | Answer                                                                                                                                                                 |
| ----------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added? Which old rule was removed?                             | Zero new syntax rules; what was added are prelude semantic objects and proof obligations; the rule set of 027 remains unchanged                                        |
| Is this a local desugaring of existing rules?                                 | Yes: relational specifications are written as `Type` families; proofs are written as functions; Hoare/relational Hoare are prelude judgments and add no surface syntax |
| Can three cross-domain examples be written?                                   | Yes: §7 provides three—shopping cart (business), `sum/append` (data structures), and projectile (physics); translation validation provides an interface                |
| What is the prediction cost for new users and AI?                             | The basic specification surface retains the three rules; relational judgments belong to the library/automation and need not be written by business authors             |
| Can errors be explained in one sentence with a general rule + counterexample? | Yes: §8.6 gives the shape of every error class                                                                                                                         |

**Known costs**:

- Program lowering and VC generation are part of the trust surface; an incorrect lowering can attach
  a proof to a different program.
- Automation of relational Hoare logic is incomplete; universal equivalence and trace equivalence
  are expensive.
- Bounded verification requires a coverage certificate; business-domain boundaries are supplied by
  humans.
- Soundness of the program-logic rules relative to `Exec` is a metatheorem and requires
  auditing/testing.
- Specification intent is confirmed by humans; the compiler accepts only correctness “relative to
  the specification.”

## 4. Specification Surface

### 4.1 Three Rules and Two Conventions

Following design outline §5.1a:

| Category     | Content                                                                               |
| ------------ | ------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family |
| Rule 2       | A proof is a function returning a proposition type                                    |
| Rule 3       | A precondition is the parameter type; a postcondition is the return type              |
| Convention 1 | Uppercase types, lowercase functions                                                  |
| Convention 2 | One way to express each concept; retain only the canonical form                       |

Relational specifications use Rule 1 to express proposition types and Rule 2 to express proof
functions. Names such as `Hoare`/`Equiv` are prelude types; business specifications use only `Type`
families.

### 4.2 Program-Equivalence Specifications

Business equivalence is expressed as a value-level proposition:

```yaoxiang
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }
total_opt: (cart: Cart) -> Money = { ... }

TotalOptEquiv: (cart: Cart) -> Type = {
    amount_eq: Eq(total_opt(cart).amount, total_ref(cart).amount),
    currency_eq: Eq(total_opt(cart).currency.code, total_ref(cart).currency.code),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

- The proposition body contains two business-function calls; 027c defines their program semantics
  and relational proof obligations.
- The proof function is a term of 011c and is checked by the kernel.
- The specification does not introduce an `equiv` keyword; `==` denotes value equality.

### 4.3 Precondition/Postcondition Specifications

Single-program specifications continue to use RFC-027 refinement types:

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }
NonNegative: (x: Int) -> Type = { x >= 0 }

g: (x: Positive(x)) -> Int = { ... }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

- The implementation body is itself the carrier of the partial-correctness proof; the compiler
  generates Hoare obligations.
- Loop invariants are expressed using variables’ refinement types (RFC-027 §6); no `invariant`
  keyword is introduced.
- Termination is proved using a measure or structural recursion (RFC-027a); no `decreases` keyword
  is introduced.

### 4.4 Scope: Universal, Bounded, and Property

The three scope levels are expressed by specification types, and tools report them in diagnostics:

| Scope     | Specification form                                                                  | Proof obligation                                     |
| --------- | ----------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Universal | Prove the relation for every input                                                  | Induction/invariant/relational Hoare; most difficult |
| Bounded   | The specification type carries a domain predicate, such as `cart.items.length <= N` | Proof within the domain + coverage certificate       |
| Property  | Prove only an invariant, such as nonnegative stock or total = sum of line items     | Single-program Hoare; least expensive                |

The producer emits the coverage certificate for bounded verification, and the kernel checks its
proposition; without the certificate, the result is `Unproven` and is not allowed through.

### 4.5 Three Forms of Relational Specification

1. **Value-level relation**: `f(x) == g(x)` or `Eq(f(x), g(x))`; suitable for pure functions and
   observable results.
2. **Behavioral refinement**: `Refines(f, g)` (a library type); suitable for reference
   implementations that permit more behaviors.
3. **Translation validation**: `TransVal(source, ir)` (a library type); suitable for compiler
   verification pass by pass.

Business authors generally write only the first form; the second and third forms are for library
authors and compiler engineers.

## 5. Semantic Objects

### 5.1 Layering

The semantic objects of L2 are divided into three layers:

| Layer        | Content                                                                | Ownership                           |
| ------------ | ---------------------------------------------------------------------- | ----------------------------------- |
| Source level | Functions, records, refinement types, `Type` families, proof functions | Specification surface (three rules) |
| Core         | `Stmt`/`Expr`/`Program`; the sequential core after compiler lowering   | Compiler-internal; erased at q=0    |
| Judgment     | `Exec`/`Hoare`/`RelHoare`/`Refines`/`Equiv`/`TransVal`                 | Prelude types; Proof space          |

The compiler lowers source-level function bodies to `Stmt`. L2 proof obligations target the lowered
program; source-level types/refinements continue to serve as the specification surface. Lowering and
VC generation belong to the compiler trust surface (§8.1); the kernel checks proof terms over the
lowered program.

### 5.2 State, Outcome, Heap

```yaoxiang
VarName: Type = { name: String }
FuncName: Type = { name: String }
Loc: Type = { id: Int }
Value: Type = {
    int: (Int) -> Self,
    bool: (Bool) -> Self,
    float: (Float) -> Self,
    ref: (Loc) -> Self,
    void: () -> Self,
}
Heap: Type = { ... }          # Abstraction: alloc/read/write/valid
World: Type = { ... }         # Stage 6: IO/resources; empty in v1
State: Type = {
    locals: Map(VarName, Value),
    heap: Heap,
    world: World,
}
Outcome: Type = {
    state: State,
    result: Value,
}
```

- `State` is a data record; `Exec` is a state-transition relation; `World` is extended into a
  resource/IO world in Stage 6.
- Heap operations are specified through the abstract interface of `Heap`: `alloc`, `read`, `write`,
  and `valid`; the concrete layout belongs to a later implementation round.
- The runtime representation is determined by the erasure rules of 011c: `State`/`Outcome` are Data;
  `Exec`/`Hoare` are Proof and are erased.
- When `World` is empty, L2 covers pure functions plus sequential programs with a heap; IO/resources
  are handled in Stage 6.

### 5.3 Expr, Stmt, Program

```yaoxiang
Op: Type = { add: () -> Self, sub: () -> Self, mul: () -> Self, eq: () -> Self, lt: () -> Self }
Expr: Type = {
    lit: (Value) -> Self,
    var: (VarName) -> Self,
    bin: (Op, Expr, Expr) -> Self,
    call: (FuncName, List(Expr)) -> Self,
}
Stmt: Type = {
    skip: () -> Self,
    assign: (VarName, Expr) -> Self,
    seq: (Stmt, Stmt) -> Self,
    if: (Expr, Stmt, Stmt) -> Self,
    while: (Expr, Stmt) -> Self,
    call: (VarName, FuncName, List(Expr)) -> Self,
    ret: (Expr) -> Self,
    alloc: (VarName, Expr) -> Self,
    read: (VarName, Expr) -> Self,
    write: (Expr, Expr) -> Self,
}
Function: Type = { params: List(VarName), body: Stmt }
Program: Type = { funcs: Map(FuncName, Function) }
```

- `Expr`/`Stmt`/`Program` are compile-time objects (q=0, erased) and do not enter the runtime
  layout.
- `Value`/`State`/`Outcome`/`Heap` are runtime data.
- Constructor forms follow the variant rules of RFC-010; the core syntax is provided by the prelude
  and is not written directly by source authors.
- `Stmt` is the sequential core; concurrency, IO, and resources are Stage 6 extensions.

- These 11 constructors form the semantic core rather than the complete set of source-language
  statements: source-level forms such as closures, pattern matching, `for`, records and tuples,
  method calls, and generic instantiation must first be lowered into them. Lowering is part of the
  L2 trust surface (§8.1): when its scope is unspecified, “the example passes kernel checking” may
  prove a different program. The v1 lowering scope and the list of out-of-scope source-level forms
  are finalized in P4.1; encountering one produces `Unproven`, with no approximate translation. All
  acceptance examples are obtained by actually lowering YaoXiang source programs, not by
  hand-writing `Stmt`.

### 5.4 Exec: Operational Semantics

`Exec(p, c, s, o)` is the big-step relation stating that statement `c` in program `p` runs from
state `s` to outcome `o`. It belongs to the Proof space:

```text
Exec : (p: Program, c: Stmt, s: State, o: Outcome) -> Type
```

The rules (constructors) cover:

| Statement              | Rule                                                                                  |
| ---------------------- | ------------------------------------------------------------------------------------- |
| `skip`                 | `Exec(p, skip, s, Outcome(s, void))`                                                  |
| `assign`               | Evaluate `e` to `v`; update locals; kill Γ facts that depend on the variable          |
| `seq`                  | `Exec(p,c1,s,o1)` + `Exec(p,c2,o1.state,o)` ⇒ `Exec(p,seq(c1,c2),s,o)`                |
| `if`                   | Take the then branch when the guard is true and the else branch when it is false      |
| `while`                | Finish directly when the guard is false; execute the body and recurse when it is true |
| `call`                 | Construct a new state using the function body and actual arguments from `p.funcs`     |
| `ret`                  | Produce an `Outcome`                                                                  |
| `alloc`/`read`/`write` | Heap interface; validity and ownership obligations (expanded in Stage 6)              |

`Exec` is an inductive relation: a divergent program has no finite derivation, so `Hoare` in v1
defaults to **partial correctness** (the postcondition holds when a derivation exists). Total
correctness additionally requires `Terminates` (a measure/structural recursion from RFC-027a).

### 5.5 Behavior, Refinement, and Equivalence

```text
Beh : (p: Program, entry: FuncName, s: State, o: Outcome) -> Type
Refines : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
Equiv : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
```

- `Beh(p, entry, s, o)` means that the body of `entry` runs from the initial state `s` to `o`.
- `Refines(p1,e1,p2,e2)` = `(s: State) -> (o: Outcome) -> Beh(p1,e1,s,o) -> Beh(p2,e2,s,o)`; it
  permits the implementation’s set of behaviors to lie within the set allowed by the reference
  implementation.
- `Equiv` = `{ fwd: Refines(p1,e1,p2,e2), bwd: Refines(p2,e2,p1,e1) }`; bidirectional refinement.
- For deterministic pure functions, `Equiv` is equivalent to producing the same output for the same
  input; for reference implementations that permit more behaviors, `Refines` is a one-way relation.
- Divergence/trace equivalence: v1 provides `Beh` only for terminating executions; `Trace`/`TraceEq`
  are defined in Stage 6 (§10 Q2).

### 5.6 TransVal: Translation Validation

```text
TransVal : (src: Program, entry1: FuncName, ir: Program, entry2: FuncName) -> Type
```

`TransVal` is an instance of `Equiv` over compiler passes: the source program and IR behave
identically on the same inputs. Translation validation proceeds pass by pass, and each proof is
checked by the kernel. The prerequisite for moving the backend out of the TCB is successful
successive verification; the relation itself is part of the specification and must be confirmed by a
human (§8.3).

v1 defines only the interface and proof obligations; concrete backend passes, LLVM semantics, and
the machine-code model are deferred.

### 5.7 Hoare and RelHoare: Prelude Judgments

```text
Hoare : (P: (State) -> Type, c: Stmt, Q: (State) -> Type) -> Type
RelHoare : (R: (State, State) -> Type, c1: Stmt, c2: Stmt, S: (State, State) -> Type) -> Type
```

- `Hoare` is a single-program partial-correctness judgment; its constructors correspond to the rules
  in §6.1.
- `RelHoare` is a two-program relational judgment; its constructors correspond to the rules in §6.2.
- Both are **prelude inductive types**, and a proof term consists of terms built from their
  constructors; the kernel checks them according to the rules of 011c.
- Soundness of the rules relative to `Exec` is a metatheorem and belongs to the trust surface
  (§8.2); the kernel checks derivations, not the metatheorem.

### 5.8 Lowering and VC Generation

The compiler lowers source-level function bodies to `Stmt` and generates `Hoare`/`RelHoare`
obligations:

1. Source-level pre/post refinements → entry/exit state predicates;
2. Loops/recursion → invariants + termination obligations;
3. Calls → contract instantiations;
4. Relational specifications → `RelHoare`/`Refines` obligations;
5. Obligations are handed to producers for search; after success, they are checked by the kernel; on
   failure, the result is `Unproven`.

Lowering/VC generation belongs to the compiler trust surface (§8.1). If the obligations emitted by
the VC generator do not correspond to the source program, the proof checked by the kernel is
attached to a different program; this risk is addressed through lowering tests/auditing.

## 6. Program Logic

### 6.1 Hoare Rules

The constructors of `Hoare(P, c, Q)` correspond to the following rules (partial correctness):

| Rule             | Premise                                                                         | Conclusion                    |
| ---------------- | ------------------------------------------------------------------------------- | ----------------------------- |
| skip             | `P -> Q`                                                                        | `Hoare(P, skip, Q)`           |
| assign           | `P -> Q[e/x]`                                                                   | `Hoare(P, x := e, Q)`         |
| seq              | `Hoare(P,c1,R)`, `Hoare(R,c2,Q)`                                                | `Hoare(P, seq(c1,c2), Q)`     |
| if               | Each of the two branches preserves the postcondition                            | `Hoare(P, if(b,c1,c2), Q)`    |
| while            | Invariant `I`; `Hoare(I ∧ b, body, I)`; `I ∧ ¬b -> Q`                           | `Hoare(P, while(b,body), Q)`  |
| call             | Actual arguments satisfy the callee’s precondition; its postcondition implies Q | `Hoare(P, call(x,f,args), Q)` |
| conseq           | `P' -> P`, `Hoare(P,c,Q)`, `Q -> Q'`                                            | `Hoare(P', c, Q')`            |
| frame            | `Hoare(P,c,Q)`; `R` is disjoint from the read/write set of `c`                  | `Hoare(P ∧ R, c, Q ∧ R)`      |
| alloc/read/write | Pre/postconditions of the heap interface (Stage 6)                              | Resource Hoare                |

- The assignment rule generates a verification condition through postcondition substitution;
  type-level refinements and path conditions Γ are provided by elaboration.
- Loop invariants come from variables’ refinement types (RFC-027 §6); termination is proved
  separately (§6.6).
- The call rule requires the callee’s contract to have been registered; recursive calls use a
  measure/structural recursion.
- `Hoare` is a partial-correctness judgment; total correctness = `Hoare ∧ Terminates`.

### 6.2 RelHoare Rules

`RelHoare(R, c1, c2, S)` describes the relation between two programs:

| Rule      | Premise                                                                     | Conclusion                                       |
| --------- | --------------------------------------------------------------------------- | ------------------------------------------------ |
| seq       | `RelHoare(R,c1,c1',S)`, `RelHoare(S,c2,c2',T)`                              | `RelHoare(R, seq(c1,c2), seq(c1',c2'), T)`       |
| if        | Corresponding branches; guard relation                                      | `RelHoare(R, if(b,c1,c2), if(b',c1',c2'), S)`    |
| while     | Coupled invariant `I`; the two loops are synchronized or one-sided          | `RelHoare(R, while(b,body), while(b',body'), S)` |
| call      | Contract relation between the two callees                                   | `RelHoare(R, call(...), call(...), S)`           |
| one-sided | One side is a pure expression; the evaluation result refines the other side | One-sided rule                                   |
| conseq    | Strengthen/weaken the antecedent and consequent                             | Relational postcondition                         |
| frame     | Disjoint state shared by the two sides                                      | Relational frame                                 |

- Synchronized loops: the two loops take the same iteration and have a coupled invariant. One-sided
  loop: one side is a pure computation and the other is a loop; the rule requires the invariant to
  cover every iteration.
- A coupled invariant is a binary state predicate `(State, State) -> Type`. Automatic synthesis is
  merely bounded template exploration and does not guarantee that a solution exists; when
  exploration finds none, the author must provide one explicitly, otherwise compilation fails (the
  same boundary as host-language measure exploration in RFC-027 “6.1 Design Principles”).
- Relational Hoare is an internal judgment of 027c; business authors write `Type`-family
  propositions.

### 6.3 Proofs of Refines/Equiv

- Deterministic pure functions: `Equiv(f,g)` is proved by function extensionality plus induction
  over the inputs; relational Hoare provides the loop-based version.
- `Equiv` is obtained from `RelHoare(Eq, body1, body2, Eq)`; `Refines` uses a one-way relation.
- For a reference implementation that permits more behaviors, `Refines` only requires the
  implementation’s behaviors to fall within the reference behavior set; `Equiv` is bidirectional.
- Trace equivalence: `TraceEq` is Stage 6; `Equiv` in v1 covers observations of terminating
  executions.
- Proof terms are checked by the kernel; relational rules are prelude constructors.

### 6.4 Translation Validation

The proof of `TransVal(src, e1, ir, e2)` is generated per pass:

1. The source program and IR are each lowered to a `Program`;
2. `Equiv`/`Refines` obligations are generated;
3. A producer searches for a relational proof;
4. The kernel checks it;
5. On success, translation validation for that pass holds; the scope of moving the backend out of
   the TCB is limited to verified passes.

v1 defines only the interface and obligations; backend passes, LLVM semantics, and the machine-code
model are deferred.

### 6.5 VC Generation and the Kernel

- The VC generator converts source-level pre/postconditions, loops, calls, and relational
  specifications into `Hoare`/`RelHoare`/`Refines` propositions.
- Producers (symbolic execution/SMT/proof search) search for proofs or counterexamples.
- The kernel checks proof terms; the only exit to `Proved` is through the kernel.
- `unsat` is only a hint; an SMT adapter must produce a proof term/lemma/certificate that the kernel
  can check.
- A `sat` model must be converted into a counterexample decidable by the kernel before it becomes
  `Disproved`.
- Search failure = `Unproven`: it includes the unresolved proposition, reason, and location;
  `Unproven` does not permit release and is not rendered as “does not hold.”

### 6.6 Termination and Total Correctness

- v1 defaults to partial correctness; `Hoare` asserts only that “the postcondition holds when a
  derivation exists.”
- Total correctness = `Hoare ∧ Terminates`; `Terminates` is supplied by the measure/structural
  recursion of RFC-027a.
- Loop termination: a bound in the refinement type (such as `UpTo(n)`) + the measure is nonnegative
  whenever the loop condition holds and strictly decreases on every path reaching a back edge
  (RFC-027 “6.1 Design Principles”).
- Recursive termination: structural recursion or an explicit measure.
- Divergence/trace equivalence: Stage 6; for divergent programs, v1 guarantees only partial
  correctness, not equivalence.

### 6.7 Heap, Frames, and Resources

- Heap predicates `heap_pts(l, v)` and `heap_valid(l)`; read/write rules guarantee validity and
  types.
- The `frame` rule requires the read/write sets to be disjoint; aliasing/ownership is provided by
  the q/borrowing layers of RFC-009/009a.
- Resource protocols (files, locks, handles) are Stage 6; the L2 `frame` interface reserves
  `World`/resource predicates.
- Resource Hoare and sequential Hoare share the kernel; no separate prover is introduced.

### 6.8 Scope and Coverage

- Universal: the specification has no domain restriction; the proof covers every input.
- Bounded: the specification type carries a domain predicate; prove the in-domain property + a
  coverage certificate (produced by enumeration/induction/abstract interpretation and checked by the
  kernel).
- Property: prove only an invariant; a single-program Hoare judgment suffices.
- The coverage certificate is a proposition; its absence means `Unproven`; the producer emits it and
  the kernel checks it.

### 6.9 Automation Boundary

- Implement first: pure functions, structural induction, bounded domains, linear arithmetic, and
  loop-invariant templates.
- Extend later: universal relational equivalence, nonlinear arithmetic, heap aliasing, and
  concurrency.
- When automation fails, users can write a proof function (three rules + prelude lemmas); business
  authors are not required to handwrite relational Hoare.
- Specification intent is confirmed by humans; tools report scope, coverage, and unresolved
  propositions.

## 7. Examples

### 7.1 Business: Shopping-Cart Total

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    amount_eq: Eq(total_opt(cart).amount, total_ref(cart).amount),
    currency_eq: Eq(total_opt(cart).currency.code, total_ref(cart).currency.code),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

Proof outline:

- Perform structural induction over `cart.items`; alternatively, use `RelHoare` for the loops in the
  two implementations.
- Coupled invariant: the same processed prefix, the same accumulated amount, and the discount
  already applied.
- Delegate arithmetic/currency normalization to the SMT producer; the kernel checks the relational
  proof.
- The specification expresses only the result relation; relational Hoare is an internal judgment.

### 7.2 Data Structures: Loop Invariants

```yaoxiang
UpTo: (n: Int, i: Int) -> Type = { 0 <= i <= n }
SumAt: (arr: Array(Int), i: Int, s: Int) -> Type = { s == sum(arr[0..i]) }
sum: (arr: Array(Int)) -> (r: SumAt(arr, arr.len, r)) = { ... }
```

- `SumAt`/`UpTo` are variable refinement types; assignment in the loop body generates a `Hoare`
  obligation.
- Inductive step: `s + arr[i] == sum(arr[0..i+1])`; termination: `i` strictly increases and is
  bounded by `arr.len`.
- This example is an L2 fragment of RFC-027 §6; 027c incorporates it into the `Hoare` judgment, and
  its relational version compares two implementations.

### 7.3 Physics: Projectile Momentum

```yaoxiang
Projectile: Type = {
    x: Float, y: Float,
    vx: Float, vy: Float,
}
HorizontalMomentumConserved: (s0: Projectile, s1: Projectile) -> Type = {
    momentum_eq: Eq(s0.vx, s1.vx),
}
StepResult: (s: Projectile) -> Type = {
    next: Projectile,
    h: HorizontalMomentumConserved(s, next),
}
step: (s: Projectile) -> StepResult(s) = { ... }
```

- The postcondition of `step` is a momentum-conservation proposition; the implementation body
  generates a `Hoare` obligation.
- Floating-point error/tolerance is defined by the P7 domain library; v1 uses the exact version of
  `Eq`, with the tolerant version provided as a library relation.
- Relational version: `Refines`/`Equiv` between a reference integrator and an optimized integrator.

### 7.4 Translation-Validation Interface

```text
TransVal(src, entry1, ir, entry2)
```

- Each pass generates one `TransVal` obligation.
- After the proof succeeds, translation validation for that pass holds.
- Implementation of backend passes is deferred; v1 accepts only the interface and proof obligations.

### 7.5 Summary of the Domains

| Domain          | Specification                 | Proof Method                                  |
| --------------- | ----------------------------- | --------------------------------------------- |
| Business        | `TotalOptEquiv`               | Structural induction / relational Hoare + SMT |
| Data structures | `SumAt`/`UpTo`                | Loop invariant + termination measure          |
| Physics         | `HorizontalMomentumConserved` | Postcondition Hoare + algebra                 |
| Compiler        | `TransVal`                    | Relational Hoare + pass verification          |

## 8. Trust and Boundaries

### 8.1 TCB

| Layer                      | Content                                                                                 | Rationale for Trust                                             | Failure Consequence                                  |
| -------------------------- | --------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ---------------------------------------------------- |
| L0 kernel                  | 011c dependent type checker / defeq / universe / positivity / elimination               | Small, pure, auditable                                          | A false proof is accepted                            |
| L1 prelude                 | Definitions and rules of `State`/`Exec`/`Hoare`/`RelHoare`/`Refines`/`Equiv`/`TransVal` | Explicit definitions, auditing, adversarial testing             | Incorrect rules lead to unsoundness                  |
| L2 lowering/VC             | Source level → core; obligation generation                                              | Testing/auditing; the kernel checks proofs over the obligations | The source program and obligations do not correspond |
| L3 erasure/code generation | Core → IR/machine code                                                                  | Testing/auditing                                                | Incorrect runtime behavior                           |

Producers (symbolic execution/SMT/proof search) are outside the TCB: they submit candidates only; a
certificate affects `Proved` only after it passes kernel checking.

### 8.2 Rule Soundness

- Soundness of the `Hoare`/`RelHoare` rules relative to `Exec` is a metatheorem; v1 relies on
  adversarial testing, mutation testing, and auditing rather than a formal proof.
- The rules are defined as prelude inductive types; the kernel checks derivations; errors in the
  rule implementation belong to the L1 trust surface.
- The semantic definitions of `Exec`/`State`/`Heap` belong to L1; changes to the heap model/aliasing
  rules require tests and documentation to be updated in the same commit.
- Soundness of relational Hoare depends on the coupled-invariant rules; the one-sided and
  synchronized loop rules are tested separately.

- Correctness of lowering from the source level to `Stmt` relative to YaoXiang semantics belongs to
  the L2 trust surface: v1 relies on differential testing (the result of executing the same source
  program through the interpreter agrees with the result of `Exec`) rather than a formal proof;
  source-level forms outside the lowering scope produce `Unproven`, with no approximate translation.

### 8.3 Specification Intent and Translation Validation

- The compiler accepts correctness “relative to the specification”; whether a specification matches
  business intent is confirmed by a human.
- The `TransVal` relation is itself part of the specification; the scope of moving the backend out
  of the TCB is conditional on successful verification of each pass.
- The domain/tolerance/observation boundary of a relational specification is supplied by a human;
  tools report scope and coverage.
- Specification/domain errors are user-domain diagnostics and are not silently accepted.

### 8.4 Producers and the Three-Valued Outcome

- The only exit to `Proved` is through the kernel.
- `unsat` is only a hint; `unsat` from an unregistered theory does not enter `Proved`.
- A `sat` model requires kernel confirmation as a counterexample; `Disproved` includes a concrete
  counterexample.
- `Unproven` includes the unresolved proposition, reason, and location; `Unproven` is not equivalent
  to “the proposition is false.”
- Diagnostic codes preferentially reuse E4018/E4023; new codes are registered according to RFC-013
  during the implementation round.

### 8.5 Compatibility

- The pre/post/refinement specifications of RFC-027 are property/partial-correctness fragments of
  027c; the 027 contract remains unchanged.
- 011c provides proof terms; 027a provides termination measures; 010b provides pattern-matching
  completeness; 039 provides stages.
- The set of source keywords remains unchanged; names such as `Hoare`/`Equiv` are prelude type
  names.
- Existing accepted program behavior is preserved; L2 specifications are a new capability and are
  disabled by default.

### 8.6 Diagnostics

| Category               | Shape                                  | Fix                                                     |
| ---------------------- | -------------------------------------- | ------------------------------------------------------- |
| Missing loop invariant | Loop + variable + failed postcondition | Add the invariant to the variable’s refinement type     |
| Missing contract       | Call site + callee                     | Add pre/postconditions or register an axiom             |
| Relational failure     | Two programs + counterexample          | Strengthen the coupled invariant/fix the implementation |
| Insufficient coverage  | Scope + uncovered domain               | Add a certificate/narrow the domain                     |
| Termination failure    | Loop/recursion + measure               | Add a measure/structural recursion                      |
| `Unproven`             | Proposition + reason + location        | Add a proof/change the producer                         |

## 9. Implementation Strategy

### 9.1 Stages

| Stage | Content                                                                                                    | Output                                    |
| ----- | ---------------------------------------------------------------------------------------------------------- | ----------------------------------------- |
| P4.1  | `State`/`Outcome`/`Stmt`/`Exec` and the lowering interface; lowering scope and out-of-scope rejection list | Semantic objects + single-program Hoare   |
| P4.2  | Hoare rules/VC/kernel integration                                                                          | Pure-function and loop-invariant examples |
| P4.3  | `RelHoare`/`Refines`/`Equiv`                                                                               | End-to-end `TotalOptEquiv`                |
| P4.4  | Scope/coverage/diagnostics                                                                                 | Bounded and property scopes               |
| P4.5  | `TransVal` interface                                                                                       | Per-pass obligations (no backend)         |
| P6    | `World`/resources/traces                                                                                   | IO and resource Hoare                     |

The goal of Stage 4 in the design outline is pure functions plus bounded/structural induction;
universal relational equivalence is extended after the induction templates mature. Trace equivalence
belongs to Stage 6.

### 9.2 Steps

1. Define `State`/`Outcome`/`Stmt`/`Program` and `Exec`; test small-step/big-step consistency.
2. Implement the `Hoare` rules and VC generation; pure functions/assignments/branches/loops.
3. Implement `RelHoare`; synchronized/one-sided loops and coupled invariants.
4. Connect the 011c kernel: proof-term checking and `Proved`/`Unproven`/`Disproved`.
5. Business/data/physics examples; the translation-validation interface.
6. Diagnostics/scope/coverage; performance and cached postconditions.

### 9.3 Dependencies

- 011c: core terms/kernel/`Defeq`/erasure; A0-A4.
- 027: `LogicSignature`/certificates/`Assert`/Γ.
- 027a: termination measures.
- 010b: pattern-matching completeness (coverage of loops/branches).
- 039: stages/obligation ledger/caching.
- 009/009a: q and resource layers for ownership/borrowing (Stage 6).
- P6: IO/resources/trace equivalence.

### 9.4 Risks

| Risk                         | Impact                                         | Mitigation                                                                |
| ---------------------------- | ---------------------------------------------- | ------------------------------------------------------------------------- |
| Incorrect lowering/VC        | A proof is attached to a different program     | Lowering tests/auditing; reconcile obligations with the source program    |
| Program-representation drift | Semantic objects diverge from the IR           | Stabilize the core IR interface; version it                               |
| Incomplete relational logic  | Universal equivalence is difficult to automate | Start with pure functions/bounded domains; use relational Hoare templates |
| Heap/aliasing                | Unstable contracts                             | Start with sequential programs without aliasing; add resources in Stage 6 |
| Divergence/trace equivalence | Semantic gap                                   | v1 partial correctness; add in Stage 6                                    |
| Performance                  | Slow compilation                               | Cache/incremental postconditions; prioritize correctness                  |
| Specification intent         | Wrong acceptance target                        | Humans confirm specifications; tools report scope                         |

### 9.5 Acceptance Criteria

- The examples in all domains pass kernel checking.

- Examples are obtained from YaoXiang source programs through actual lowering rather than by
  hand-writing `Stmt`; source-level forms outside the lowering scope produce `Unproven`.
- `Unproven` diagnostics contain the proposition/reason/location.
- Adversarial tests: forged proofs, incorrect invariants, out-of-range coverage, and forged
  counterexamples.
- Mutation tests: removing one rule must cause the corresponding test to fail.
- Existing accepted programs have zero drift (L2 is disabled by default).
- Documentation/baselines are updated in the same commit.

## 10. Open Questions

| #   | Question                     | Options                                           | Recommendation                                                     | Decision Required   |
| --- | ---------------------------- | ------------------------------------------------- | ------------------------------------------------------------------ | ------------------- |
| Q1  | Program representation       | Core IR / source AST                              | Core IR; version the interface                                     | Yes (scope)         |
| Q2  | Divergence/trace equivalence | Partial correctness / trace equivalence           | v1 partial correctness; traces in Stage 6                          | Yes (stage)         |
| Q3  | Heap/resources/ownership     | Abstract heap / separation logic                  | Abstract heap + frames; resources in Stage 6                       | Yes (scope)         |
| Q4  | Relational logic             | RelHoare / self-composition                       | RelHoare as the primary method; self-composition as an alternative | Yes (method)        |
| Q5  | Bounded coverage             | Enumeration / induction / abstract interpretation | Enumeration + induction; certificates enter the kernel             | Yes (method)        |
| Q6  | Translation validation       | Interface / backend pass                          | v1 interface; backend later                                        | Yes (scope)         |
| Q7  | SMT proof term               | Adapter / registered lemma                        | Registered lemma + adapter; finalized in the 027 revision          | Yes (027 scope)     |
| Q8  | Specification intent         | Human confirmation / tool inference               | Human confirmation; tools report scope                             | No (process)        |
| Q9  | Concurrency                  | Sequential / concurrent                           | Sequential first; concurrency in Stage 6                           | Yes (stage)         |
| Q10 | Performance/IR stability     | Interpreter / IR                                  | IR first; performance deferred                                     | No (implementation) |

## 11. Alternatives

| Alternative                 | Approach                                                  | Boundary                                                                 |
| --------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------ |
| Shallow embedding           | Programs as state functions; Hoare directly as predicates | Loops/mutations/calls are difficult to express; weak relational logic    |
| Hoare only                  | Single-program properties                                 | Lacks inter-program equivalence/translation validation; L2 is incomplete |
| External tools              | Export to Dafny/Why3/Coq                                  | Two languages/toolchains; the acceptance target diverges                 |
| Whole-compiler verification | Prove the entire compiler                                 | High cost; the translation-validation interface is more realistic        |
| Automatic VC + SMT          | Trust SMT’s `unsat`                                       | Conflicts with the trust model of 027; rejected                          |
| New keywords                | requires/ensures/invariant/equiv                          | Violates D12; rejected                                                   |

## 12. Appendix

### 12.1 Core Program Syntax (Summary)

```text
Program ::= funcs: Map(FuncName, Function)
Function ::= { params: List(VarName), body: Stmt }
Stmt ::= skip | assign(x, e) | seq(c1, c2) | if(e, c1, c2)
       | while(e, c) | call(x, f, args) | ret(e)
       | alloc(x, e) | read(x, e) | write(e1, e2)
Expr ::= lit(v) | var(x) | bin(op, e1, e2) | call(f, args)
```

### 12.2 Judgment Summary

```text
Exec    : (p: Program, c: Stmt, s: State, o: Outcome) -> Type
Hoare   : (P: State -> Type, c: Stmt, Q: State -> Type) -> Type
RelHoare: (R: (State, State) -> Type, c1: Stmt, c2: Stmt, S: (State, State) -> Type) -> Type
Refines : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
Equiv   : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
TransVal: (src: Program, e1: FuncName, ir: Program, e2: FuncName) -> Type
```

### 12.3 Terminology

| Term                 | Meaning                                                                           |
| -------------------- | --------------------------------------------------------------------------------- |
| L2                   | Inter-program relation layer: equivalence, refinement, and translation validation |
| State                | Local variables + heap + world                                                    |
| Exec                 | Big-step operational semantics; partial correctness                               |
| Hoare                | Single-program partial-correctness judgment                                       |
| RelHoare             | Two-program relational judgment                                                   |
| Refines              | Behavior-set containment (one-way)                                                |
| Equiv                | Bidirectional refinement                                                          |
| TransVal             | Translation-validation relation between source/IR                                 |
| Scope                | The three levels universal/bounded/property                                       |
| Coverage certificate | A proof that bounded verification covers its domain                               |

### 12.4 Cross-Reference with Existing RFCs

| Clause                           | Treatment in 027c                                           |
| -------------------------------- | ----------------------------------------------------------- |
| RFC-027 pre/post refinement      | Retained as a property/partial-correctness fragment of 027c |
| RFC-027 §6 loop invariants       | Retained and incorporated into the Hoare judgment           |
| RFC-027 §7 termination           | Retained; total correctness adds Terminates                 |
| RFC-027 §8 SMT trust             | Retained; `unsat` does not establish Proved                 |
| RFC-011c proof terms/kernel      | Dependency; relational proofs use the same kernel           |
| RFC-010b pattern matching        | Dependency; branch/loop coverage                            |
| RFC-039 stages/obligations       | New L2 obligations; Stages 4/6                              |
| Three-rule specification surface | Unchanged                                                   |

### 12.5 Example Index

- Shopping cart `TotalOptEquiv`: §4.2, §7.1;
- Loop invariant `SumAt`/`UpTo`: §7.2;
- Projectile momentum: §7.3;
- Translation-validation interface: §5.6, §7.4;
- Scope/coverage: §4.4, §6.8.

## 13. Lifecycle and Destination

This document is a **draft**. After approval:

- Move it to `rfc/review/`; update the RFC index and `TRACKING.md` (generated by a script).
- Review it alongside 011c; revisions to the dependent RFC-027 are applied directly to the main
  RFC-027 text rather than copied into this document.
- Add the implementation status/PR after implementation is complete; synchronize SPEC after the RFC
  is accepted.
- Clauses that are not accepted do not constitute commitments of the current language.

## 14. References

- RFC-027, RFC-011c, RFC-027a, RFC-010, RFC-010b, RFC-039 (this repository).
- C. A. R. Hoare, _An Axiomatic Basis for Computer Programming_ (1969).
- N. Benton, _Simple Relational Correctness Proofs for Static Analyses and Program Transformations_
  (POPL 2004).
- A. Pnueli, M. Siegel, E. Singerman, _Translation Validation_ (TACAS 1998).
- K. R. M. Leino, _Dafny_; J.-C. Filliâtre, A. Paskevich, _Why3_.
- Design outline `docs/src/dev/design/verification.md` (§2.2–§2.4, §5.2–§5.5, §9.7).
