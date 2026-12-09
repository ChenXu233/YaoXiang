---
title:
  'RFC-027c: L2 Relational Specifications (Program Equivalence, Refinement, and Translation
  Validation)'
status: 'draft'
author: 'Chenxu'
created: '2026-12-07'
updated: '2026-12-07'
issue: '#603'
group: 'rfc-027'
impl_status: 'not-started'
---

# RFC-027c: L2 Relational Specifications (Program Equivalence, Refinement, and Translation Validation)

> **Parent RFC**:
> [RFC-027: Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md)
>
> **Dependencies**: [RFC-011c: Complete Π/Σ Core](./011c-dependently-typed-core.md) (the vehicle for
> proof terms and program logic),
> [RFC-010: Unified Type Syntax](../accepted/010-unified-type-syntax.md),
> [RFC-010b: Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md),
> [RFC-027a: Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md),
> [RFC-039: Compiler Architecture](../accepted/039-compiler-architecture.md).
>
> **Status**: Draft. The 027 specification/kernel contract remains unchanged; this document defines
> L2 semantic objects and proof obligations.
>
> **Review prerequisite**: This document is reviewed in the same batch as RFC-011c. 011c provides
> the language/proof-term core, while 027c provides program logic and relational semantics.

## 1. Summary

This document defines the **L2 relational layer**: specifications between programs, including
observational equivalence, refinement, trace equivalence, and translation validation.

The specification surface continues to use the three existing rules:

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function that returns a proposition type;
3. The precondition is the parameter type; the postcondition is the return type.

What 027c adds is **semantic objects and proof obligations**: programs are lowered to the
compiler-internal sequential core `Stmt`, with the state `State`, transition relation `Exec`, Hoare
judgment `Hoare`, relational Hoare judgment `RelHoare`, behavioral refinement `Refines`, and
equivalence `Equiv` provided as prelude types. The source keyword set remains unchanged; names such
as `Hoare` and `Equiv` are prelude type names, while foundational specifications use only `Type`
families and proof functions.

Proof terms are checked by the RFC-011c kernel; symbolic execution, SMT, and proof search are
producers outside the TCB; `unsat` does not constitute `Proved`. The Hoare and relational Hoare
rules are given as inductive definitions whose derivations are checked by the kernel; the soundness
of those rules relative to `Exec` is a meta-theorem that is included in the trust surface and
subjected to adversarial testing.

## 2. Motivation

### 2.1 Coverage in the Existing RFC-027

RFC-027 covers refinement assertions and compile-time predicates for a single program: predicates
over parameters and return values, path conditions Γ, loop invariants, and termination measures. It
is sufficient to express properties such as “the input satisfies `Positive`, and the output
satisfies `NonNegative`.”

L2 addresses a different class of questions: **relations between two programs**. Typical scenarios
include:

- Business: the optimized implementation `total_opt` and the reference implementation `total_ref`
  produce the same total price for every shopping cart;
- Data structures: `append` preserves length, and `sort` preserves the multiset;
- Physics/control: two integrators maintain the same energy bound at the same time step, or an
  implementation is equivalent to a reference model within a tolerance;
- Compilers: step-by-step translation validation between a source program and IR, and between IR and
  machine code.

The bodies of these specifications contain multiple function calls and therefore exceed the scope of
RFC-027’s “single-program refinement” specification. Putting relational semantics into 027 would
make the 027 contract impossible to review; the design outline §9.7 has therefore decided that these
semantics belong in the sub-RFC RFC-027c.

### 2.2 Design Requirements

1. **Keep the three-rule specification surface**: relational specifications use `Type` families plus
   proof functions; do not introduce `theorem`/`requires`/`ensures`/`invariant`/`equiv` keywords.
2. **Put proof terms in the kernel**: relational proofs are 011c terms, checked by the same
   dependent type checker; do not create a separate verifier.
3. **Make semantic objects explicit**: programs, states, transitions, behaviors, refinements,
   equivalences, and translation validation all have types and judgments; implementations must not
   rely on implicit conventions.
4. **Keep automation replaceable**: symbolic execution, SMT, and proof search all produce candidate
   proofs or counterexamples; the kernel is the sole exit point.
5. **Make scopes declarable**: the universal, bounded/business-domain, and property tiers are
   expressed in specification types; bounded verification includes a coverage certificate.
6. **Maintain compatibility**: the existing pre/post/refinement specifications of RFC-027 become
   property/partial-correctness fragments of 027c; existing program behavior remains unchanged.

### 2.3 Non-Goals

- Do not implement a compiler backend or the concrete pass for translation validation; this document
  defines only interfaces and proof obligations;
- Do not implement a complete logic for concurrency, IO, or resource protocols (phase 6);
- Do not introduce new keywords or a second file suffix;
- Do not determine whether a specification matches the business intent; specifications are confirmed
  by people;
- Do not claim that the soundness of relational Hoare logic with respect to operational semantics
  has already been formally proved; this document gives the rules and trust boundary.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                                      |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressiveness  | Can express `total_opt ≡ total_ref`, length preservation for `append`, a momentum postcondition for `step`, and a `source ≡ IR` interface                      |
| Checkability    | A relational proof is a core term; the kernel checks it according to the 011c rules                                                                            |
| Automatability  | Pure functions, bounded verification, and structural induction come first; universal equivalence follows                                                       |
| Trustworthiness | Producers are outside the TCB; `unsat` does not constitute `Proved`; counterexamples are confirmed by the kernel                                               |
| Compatibility   | The three rules and the 027 contract remain unchanged; existing accepted program behavior remains unchanged                                                    |
| Diagnostics     | A missing invariant/contract, insufficient scope coverage, and a relational failure each produce a general rule, a minimal counterexample, and a suggested fix |

### 3.2 Rule Budget

The goal of this document is **zero new syntax**. New content is limited to prelude types and proof
obligations:

1. **The set of syntax rules remains unchanged**: the three specification rules and two conventions
   from the design outline §5.1a continue to apply.
2. **New prelude type names**: `State`, `Stmt`, `Exec`, `Hoare`, `RelHoare`, `Refines`, `Equiv`, and
   `TransVal`. These names belong to the library; the source keyword set remains unchanged.
3. **No restrictions are removed**: 027c adds no keywords and removes no rules from 027.

The rule-budget gate is answered point by point below:

| Question                                                                              | Answer                                                                                                                                                                          |
| ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added? Which old rule was removed?                                     | There are zero new syntax rules; the additions are prelude semantic objects and proof obligations; the set of 027 rules remains unchanged                                       |
| Is this a local desugaring of an existing rule?                                       | Yes: relational specifications are written as `Type` families, proofs are written as functions, and Hoare/relational Hoare are prelude judgments that do not extend the surface |
| Can three cross-domain examples be written?                                           | Yes: §7 provides shopping carts (business), `sum/append` (data structures), and projectiles (physics); translation validation provides an interface                             |
| What is the prediction cost for new users or AI systems?                              | The basic specification surface retains the three rules; relational judgments belong to the library/automation and need not be written by business authors                      |
| Can each error be explained in one sentence with a general rule and a counterexample? | Yes: §8.6 gives the shape of each error class                                                                                                                                   |

**Known costs**:

- Program lowering and VC generation are in the trust surface; an incorrect lowering can attach a
  proof to a different program;
- Automation for relational Hoare logic is incomplete; universal equivalence and trace equivalence
  are expensive;
- Bounded verification requires a coverage certificate; business-domain boundaries are supplied by
  people;
- Soundness of the program-logic rules relative to `Exec` is a meta-theorem and requires
  auditing/testing;
- Specification intent is confirmed by people; the compiler accepts only correctness relative to the
  specification.

## 4. Specification Surface

### 4.1 Three Rules and Two Conventions

Following the design outline §5.1a:

| Category     | Content                                                                               |
| ------------ | ------------------------------------------------------------------------------------- |
| Rule 1       | `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family |
| Rule 2       | A proof is a function that returns a proposition type                                 |
| Rule 3       | The precondition is the parameter type; the postcondition is the return type          |
| Convention 1 | Uppercase names for types; lowercase names for functions                              |
| Convention 2 | One way to express each concept; retain only the canonical form                       |

Relational specifications use Rule 1 for proposition types and Rule 2 for proof functions. Names
such as `Hoare` and `Equiv` belong to the prelude types; business specifications use only `Type`
families.

### 4.2 Program Equivalence Specifications

Business equivalence is written as a value-level proposition:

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
  and relational proof obligations;
- The proof function is an 011c term and is checked by the kernel;
- The specification does not introduce an `equiv` keyword; `==` denotes value equality.

### 4.3 Precondition/Postcondition Specifications

Single-program specifications continue to use RFC-027’s refinement types:

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }
NonNegative: (x: Int) -> Type = { x >= 0 }

g: (x: Positive(x)) -> Int = { ... }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

- The implementation body serves as the vehicle for a partial-correctness proof; the compiler
  generates Hoare obligations;
- Loop invariants are written using variable refinement types (RFC-027 §6); no `invariant` keyword
  is introduced;
- Termination uses measures or structural recursion (RFC-027a); no `decreases` keyword is
  introduced.

### 4.4 Scope: Universal, Bounded, and Property

The three scope tiers are expressed by the specification type, and tools report them in diagnostics:

| Scope     | Specification form                                                                  | Proof obligation                                    |
| --------- | ----------------------------------------------------------------------------------- | --------------------------------------------------- |
| Universal | Prove the relation for every input                                                  | Induction/invariant/relational Hoare; hardest       |
| Bounded   | The specification type carries a domain predicate, such as `cart.items.length <= N` | Proof within the domain plus a coverage certificate |
| Property  | Prove only an invariant, such as nonnegative inventory or total = sum of line items | Single-program Hoare; cheapest                      |

The producer of a bounded verification produces the coverage certificate, and the kernel checks its
proposition; if the certificate is missing, the result is `Unproven` and is not accepted.

### 4.5 Three Forms of Relational Specification

1. **Value-level relation**: `f(x) == g(x)` or `Eq(f(x), g(x))`; suitable for pure functions and
   observable results;
2. **Behavioral refinement**: `Refines(f, g)` (a library type); suitable when the reference
   implementation permits more behaviors;
3. **Translation validation**: `TransVal(source, ir)` (a library type); suitable for compiler
   pass-by-pass verification.

Business authors usually write only the first form; the second and third are used by library authors
and compiler implementers.

## 5. Semantic Objects

### 5.1 Layering

The semantic objects of L2 are divided into three layers:

| Layer        | Content                                                                | Ownership                           |
| ------------ | ---------------------------------------------------------------------- | ----------------------------------- |
| Source level | Functions, records, refinement types, `Type` families, proof functions | Specification surface (three rules) |
| Core         | `Stmt`/`Expr`/`Program`; the sequential core after compiler lowering   | Compiler internals; erased at q=0   |
| Judgment     | `Exec`/`Hoare`/`RelHoare`/`Refines`/`Equiv`/`TransVal`                 | Prelude types; Proof space          |

Source-level function bodies are lowered by the compiler to `Stmt`. L2 proof obligations target the
lowered program; source-level types/refinements continue to serve as the specification surface.
Lowering and VC generation belong to the compiler trust surface (§8.1); the kernel checks proof
terms over the lowered program.

### 5.2 State, Outcome, and Heap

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
World: Type = { ... }         # Phase 6: IO/resources; empty in v1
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

- `State` is a data record; `Exec` is a state-transition relation; `World` is extended to a
  resource/IO world in phase 6;
- Heap operations are given through the abstract interface of `Heap`: `alloc`, `read`, `write`, and
  `valid`; the concrete layout belongs to a later implementation round;
- The runtime representation is determined by the erasure rules of 011c: `State`/`Outcome` are Data;
  `Exec`/`Hoare` are Proof and are erased;
- While `World` is empty, L2 covers sequential programs with pure functions and a heap; IO/resources
  are covered in phase 6.

### 5.3 Expr, Stmt, and Program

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
  layout;
- `Value`/`State`/`Outcome`/`Heap` are runtime data;
- Constructor shapes follow the variant rules of RFC-010; the core syntax is provided by the
  prelude, and source authors do not write it directly;
- `Stmt` is the sequential core; concurrency, IO, and resources are phase 6 extensions.

### 5.4 Exec: Operational Semantics

`Exec(p, c, s, o)` is the big-step relation stating that “statement `c` in program `p` executes from
state `s` to outcome `o`” and belongs to the Proof space:

```text
Exec : (p: Program, c: Stmt, s: State, o: Outcome) -> Type
```

The rules (constructors) cover:

| Statement              | Rule                                                                                |
| ---------------------- | ----------------------------------------------------------------------------------- |
| `skip`                 | `Exec(p, skip, s, Outcome(s, void))`                                                |
| `assign`               | Evaluate `e` to obtain `v`; update locals; kill Γ facts that depend on the variable |
| `seq`                  | `Exec(p,c1,s,o1)` + `Exec(p,c2,o1.state,o)` ⇒ `Exec(p,seq(c1,c2),s,o)`              |
| `if`                   | Take the then branch when the guard is true and the else branch when it is false    |
| `while`                | Terminate directly when the guard is false; otherwise execute the body and recurse  |
| `call`                 | Use the function body and arguments from `p.funcs` to construct the new state       |
| `ret`                  | Produce an `Outcome`                                                                |
| `alloc`/`read`/`write` | Heap interface, including validity and ownership obligations (extended in phase 6)  |

`Exec` is an inductive relation: a divergent program has no finite derivation, so v1’s `Hoare`
defaults to **partial correctness** (the postcondition holds whenever a derivation exists). Total
correctness additionally requires `Terminates` (using the measures/structural recursion of
RFC-027a).

### 5.5 Behavior, Refinement, and Equivalence

```text
Beh : (p: Program, entry: FuncName, s: State, o: Outcome) -> Type
Refines : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
Equiv : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
```

- `Beh(p, entry, s, o)` means that the body of `entry` runs from the initial state `s` to `o`;
- `Refines(p1,e1,p2,e2)` = `(s: State) -> (o: Outcome) -> Beh(p1,e1,s,o) -> Beh(p2,e2,s,o)`; the
  behavior set of the implementation is allowed to be contained in the behavior set permitted by the
  reference implementation;
- `Equiv` = `{ fwd: Refines(p1,e1,p2,e2), bwd: Refines(p2,e2,p1,e1) }`; bidirectional refinement;
- For deterministic pure functions, `Equiv` is equivalent to producing the same output for the same
  input; when the reference implementation permits more behaviors, `Refines` is a unidirectional
  relation;
- Divergence/trace equivalence: v1 assigns `Beh` only to terminating executions; `Trace`/`TraceEq`
  are defined in phase 6 (§10 Q2).

### 5.6 TransVal: Translation Validation

```text
TransVal : (src: Program, entry1: FuncName, ir: Program, entry2: FuncName) -> Type
```

`TransVal` is an instance of `Equiv` over compiler passes: the source program and IR behave
identically for the same inputs. Translation validation proceeds pass by pass; each proof is checked
by the kernel. The prerequisite for moving the backend outside the TCB is successful pass-by-pass
verification; the relation itself is a specification and must be confirmed by people (§8.3).

v1 defines only the interface and proof obligations; concrete backend passes, LLVM semantics, and
the machine-code model belong to later work.

### 5.7 Hoare and RelHoare: Prelude Judgments

```text
Hoare : (P: (State) -> Type, c: Stmt, Q: (State) -> Type) -> Type
RelHoare : (R: (State, State) -> Type, c1: Stmt, c2: Stmt, S: (State, State) -> Type) -> Type
```

- `Hoare` is a single-program partial-correctness judgment; its constructors correspond to the rules
  in §6.1;
- `RelHoare` is a relational judgment over two programs; its constructors correspond to the rules in
  §6.2;
- Both are **prelude inductive types**, and a proof term is a term composed of their constructors;
  the kernel checks them according to the 011c rules;
- Soundness relative to `Exec` is a meta-theorem and belongs to the trust surface (§8.2); the kernel
  checks derivations, not the meta-theorem.

### 5.8 Lowering and VC Generation

The compiler lowers source-level function bodies to `Stmt` and generates `Hoare`/`RelHoare`
obligations:

1. Source-level pre/post refinements → entry/exit state predicates;
2. Loops/recursion → invariants plus termination obligations;
3. Calls → contract instances;
4. Relational specifications → `RelHoare`/`Refines` obligations;
5. Obligations are handed to producers for search; after success they are checked by the kernel;
   failure yields `Unproven`.

Lowering/VC generation belongs to the compiler trust surface (§8.1). If the obligations generated by
the VC generator do not correspond to the source program, a proof checked by the kernel may be
attached to a different program; this risk is addressed through testing/auditing of the lowering.

## 6. Program Logic

### 6.1 Hoare Rules

The constructors of `Hoare(P, c, Q)` correspond to the following rules (partial correctness):

| Rule             | Premises                                                                     | Conclusion                    |
| ---------------- | ---------------------------------------------------------------------------- | ----------------------------- |
| skip             | `P -> Q`                                                                     | `Hoare(P, skip, Q)`           |
| assign           | `P -> Q[e/x]`                                                                | `Hoare(P, x := e, Q)`         |
| seq              | `Hoare(P,c1,R)`, `Hoare(R,c2,Q)`                                             | `Hoare(P, seq(c1,c2), Q)`     |
| if               | Each of the two branches preserves the postcondition                         | `Hoare(P, if(b,c1,c2), Q)`    |
| while            | Invariant `I`; `Hoare(I ∧ b, body, I)`; `I ∧ ¬b -> Q`                        | `Hoare(P, while(b,body), Q)`  |
| call             | The arguments satisfy the callee’s precondition; its postcondition implies Q | `Hoare(P, call(x,f,args), Q)` |
| conseq           | `P' -> P`, `Hoare(P,c,Q)`, `Q -> Q'`                                         | `Hoare(P', c, Q')`            |
| frame            | `Hoare(P,c,Q)`; `R` is disjoint from the read/write set of `c`               | `Hoare(P ∧ R, c, Q ∧ R)`      |
| alloc/read/write | Preconditions/postconditions of the heap interface (phase 6)                 | Resource Hoare                |

- The assignment rule generates a verification condition through postcondition substitution;
  type-level refinements and path conditions Γ are supplied by elaboration;
- Loop invariants come from variable refinement types (RFC-027 §6); termination is proved separately
  (§6.6);
- The call rule requires the callee’s contract to have been registered; recursive calls use
  measures/structural recursion;
- `Hoare` is a partial-correctness judgment; total correctness = `Hoare ∧ Terminates`.

### 6.2 RelHoare Rules

`RelHoare(R, c1, c2, S)` describes the relation between two programs:

| Rule      | Premises                                                                    | Conclusion                                       |
| --------- | --------------------------------------------------------------------------- | ------------------------------------------------ |
| seq       | `RelHoare(R,c1,c1',S)`, `RelHoare(S,c2,c2',T)`                              | `RelHoare(R, seq(c1,c2), seq(c1',c2'), T)`       |
| if        | Corresponding branches; guard relation                                      | `RelHoare(R, if(b,c1,c2), if(b',c1',c2'), S)`    |
| while     | Coupled invariant `I`; the two loops are synchronized or one-sided          | `RelHoare(R, while(b,body), while(b',body'), S)` |
| call      | Contract relation between the two callees                                   | `RelHoare(R, call(...), call(...), S)`           |
| one-sided | One side is a pure expression; the evaluation result refines the other side | One-sided rule                                   |
| conseq    | Strengthening/weakening of preconditions and postconditions                 | Relational postcondition                         |
| frame     | Disjoint shared state on both sides                                         | Relational frame                                 |

- Synchronized loops execute the same number of iterations and use a coupled invariant; a one-sided
  loop pairs pure computation on one side with a loop on the other; the rules require the invariant
  to cover every iteration;
- A coupled invariant is a binary state predicate `(State, State) -> Type`; business authors
  generally do not write it, and automation generates it;
- Relational Hoare is an internal judgment of 027c; business authors write propositions as `Type`
  families.

### 6.3 Proofs of Refines/Equiv

- Deterministic pure functions: `Equiv(f,g)` is proved by function extensionality plus induction
  over the input; relational Hoare provides the loop version;
- `Equiv` is obtained from `RelHoare(Eq, body1, body2, Eq)`; `Refines` uses a unidirectional
  relation;
- When the reference implementation permits more behaviors, `Refines` requires only that the
  implementation’s behaviors fall within the reference behavior set; `Equiv` is bidirectional;
- Trace equivalence: `TraceEq` in phase 6; v1’s `Equiv` covers the observed outcomes of terminating
  executions;
- Proof terms are checked by the kernel; relational rules are prelude constructors.

### 6.4 Translation Validation

The proof of `TransVal(src, e1, ir, e2)` is generated for each pass:

1. The source program and IR are each lowered to a `Program`;
2. `Equiv`/`Refines` obligations are generated;
3. A producer searches for a relational proof;
4. The kernel checks the proof;
5. On success, translation validation for that pass holds; moving the backend outside the TCB is
   limited to verified passes.

v1 defines only the interface and obligations; backend passes, LLVM semantics, and the machine-code
model belong to later work.

### 6.5 VC Generation and the Kernel

- The VC generator converts source-level pre/postconditions, loops, calls, and relational
  specifications into `Hoare`/`RelHoare`/`Refines` propositions;
- Producers (symbolic execution/SMT/proof search) search for proofs or counterexamples;
- The kernel checks proof terms; the only route to `Proved` is through the kernel;
- `unsat` is only a hint; an SMT adapter must produce a kernel-checkable proof term, lemma, or
  certificate;
- A `sat` model must be converted into a kernel-decidable counterexample before it becomes
  `Disproved`;
- Search failure = `Unproven`: include the unresolved proposition, reason, and location; `Unproven`
  is not accepted and must not be rendered as “false.”

### 6.6 Termination and Total Correctness

- v1 defaults to partial correctness; `Hoare` asserts only that “the postcondition holds whenever a
  derivation exists”;
- Total correctness = `Hoare ∧ Terminates`; `Terminates` is provided by the measures/structural
  recursion of RFC-027a;
- Loop termination: a bound in a refinement type (such as `UpTo(n)`) plus strict decrease on every
  iteration;
- Recursive termination: structural recursion or an explicit measure;
- Divergence/trace equivalence: phase 6; for divergent programs, v1 guarantees only partial
  correctness, not equivalence.

### 6.7 Heaps, Frames, and Resources

- Heap predicates `heap_pts(l, v)` and `heap_valid(l)`; the read/write rules guarantee validity and
  typing;
- The `frame` rule requires disjoint read/write sets; aliasing/ownership is provided by the q/borrow
  layer of RFC-009/009a;
- Resource protocols (files, locks, handles) belong to phase 6; L2’s `frame` interface reserves
  `World`/resource predicates;
- Resource Hoare shares the kernel with sequential Hoare; no separate prover is created.

### 6.8 Scope and Coverage

- Universal: the specification has no domain restriction; the proof covers every input;
- Bounded: the specification type carries a domain predicate; the proof covers the property within
  the domain together with a coverage certificate (produced by enumeration/induction/abstract
  interpretation and checked by the kernel);
- Property: prove only an invariant; a single-program Hoare is sufficient;
- The coverage certificate is a proposition; if it is missing, the result is `Unproven`; the
  producer generates it and the kernel checks it.

### 6.9 Automation Boundary

- Implement first: pure functions, structural induction, bounded domains, linear arithmetic, and
  loop-invariant templates;
- Extend later: universal relational equivalence, nonlinear arithmetic, heap aliasing, and
  concurrency;
- When automation fails, users can write proof functions (three rules plus prelude lemmas); business
  authors are not required to write relational Hoare manually;
- Specification intent is confirmed by people; tools report scope, coverage, and unresolved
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

- Perform structural induction over `cart.items`; alternatively, use `RelHoare` over the loops of
  the two implementations;
- Coupled invariant: the processed prefixes are identical, the accumulated amounts are identical,
  and the discount has been applied;
- Delegate arithmetic/currency normalization to the SMT producer; the kernel checks the relational
  proof;
- The specification states only the result relation; relational Hoare is an internal judgment.

### 7.2 Data Structures: Loop Invariants

```yaoxiang
UpTo: (n: Int, i: Int) -> Type = { 0 <= i <= n }
SumAt: (arr: Array(Int), i: Int, s: Int) -> Type = { s == sum(arr[0..i]) }
sum: (arr: Array(Int)) -> (r: SumAt(arr, arr.len, r)) = { ... }
```

- `SumAt`/`UpTo` are variable refinement types; assignments in the loop body generate `Hoare`
  obligations;
- Inductive step: `s + arr[i] == sum(arr[0..i+1])`; termination: `i` increases strictly and is
  bounded by `arr.len`;
- This example is the L2 fragment of RFC-027 §6; 027c incorporates it into the `Hoare` judgment, and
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
  generates a `Hoare` obligation;
- Floating-point error/tolerance is defined by the P7 domain library; v1 uses the exact version of
  `Eq`, and the tolerant version is a library relation;
- Relational version: `Refines`/`Equiv` between a reference integrator and an optimized integrator.

### 7.4 Translation-Validation Interface

```text
TransVal(src, entry1, ir, entry2)
```

- Each pass generates one `TransVal` obligation;
- Once the proof succeeds, translation validation for that pass holds;
- Backend-pass implementations belong to later work; v1 accepts only the interface and proof
  obligations.

### 7.5 Summary of the Three Domains

| Domain          | Specification                 | Proof technique                               |
| --------------- | ----------------------------- | --------------------------------------------- |
| Business        | `TotalOptEquiv`               | Structural induction / relational Hoare + SMT |
| Data structures | `SumAt`/`UpTo`                | Loop invariants + termination measure         |
| Physics         | `HorizontalMomentumConserved` | Postcondition Hoare + algebra                 |
| Compiler        | `TransVal`                    | Relational Hoare + pass validation            |

## 8. Trust and Boundaries

### 8.1 TCB

| Layer                      | Content                                                                                  | Rationale for trust                                             | Consequence of failure                               |
| -------------------------- | ---------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ---------------------------------------------------- |
| L0 kernel                  | 011c dependent type checker / defeq / universes / positivity / elimination               | Small, pure, and auditable                                      | A false proof may be accepted                        |
| L1 prelude                 | Definitions and rules for `State`/`Exec`/`Hoare`/`RelHoare`/`Refines`/`Equiv`/`TransVal` | Explicitly defined, audited, and adversarially tested           | Incorrect rules cause unsoundness                    |
| L2 lowering/VC             | Source level → core; obligation generation                                               | Testing/auditing; the kernel checks proofs over the obligations | The source program and obligations do not correspond |
| L3 erasure/code generation | Core → IR/machine code                                                                   | Testing/auditing                                                | Incorrect runtime behavior                           |

Producers (symbolic execution/SMT/proof search) are outside the TCB: they submit only candidates; a
certificate affects `Proved` only after it passes the kernel.

### 8.2 Rule Soundness

- The soundness of the `Hoare`/`RelHoare` rules relative to `Exec` is a meta-theorem; v1 relies on
  adversarial testing, mutation testing, and auditing rather than a formal proof;
- The rules are defined as prelude inductive types; the kernel checks derivations; errors in the
  rule implementation belong to the L1 trust surface;
- The semantic definitions of `Exec`/`State`/`Heap` belong to L1; changes to the heap model/alias
  rules require corresponding updates to tests and documentation in the same commit;
- The soundness of relational Hoare depends on the coupled-invariant rules; the one-sided and
  synchronized loop rules are tested separately.

### 8.3 Specification Intent and Translation Validation

- The compiler accepts correctness relative to the specification; whether the specification matches
  the business intent is confirmed by people;
- The `TransVal` relation is itself a specification; the scope for moving the backend outside the
  TCB is determined by successful verification of each pass;
- The domain/tolerance/observation boundary of a relational specification is supplied by people;
  tools report scope and coverage;
- Specification/domain errors produce user-facing diagnostics and are never silently accepted.

### 8.4 Producers and Three-Valued Outcomes

- The only route to `Proved` is through the kernel;
- `unsat` is only a hint; an `unsat` result from an unregistered theory does not enter `Proved`;
- A `sat` model must be confirmed as a counterexample by the kernel; `Disproved` includes a concrete
  counterexample;
- `Unproven` includes the unresolved proposition, reason, and location; `Unproven` is not equivalent
  to “the proposition is false”;
- Diagnostic codes should preferentially reuse E4018/E4023; new codes are registered during the
  implementation round according to RFC-013.

### 8.5 Compatibility

- RFC-027’s pre/post/refinement specifications are property/partial-correctness fragments of 027c;
  the 027 contract remains unchanged;
- 011c provides proof terms; 027a provides termination measures; 010b provides pattern-matching
  completeness; 039 provides phases;
- The source keyword set remains unchanged; names such as `Hoare`/`Equiv` are prelude type names;
- Existing accepted program behavior remains unchanged; L2 specifications are a new capability and
  are disabled by default.

### 8.6 Diagnostics

| Category               | Shape                                  | Fix                                                        |
| ---------------------- | -------------------------------------- | ---------------------------------------------------------- |
| Missing loop invariant | Loop + variable + failed postcondition | Add the invariant in the variable refinement type          |
| Missing contract       | Call site + callee                     | Add a pre/postcondition or register an axiom               |
| Relational failure     | Two programs + counterexample          | Strengthen the coupled invariant or fix the implementation |
| Insufficient coverage  | Scope + uncovered domain               | Add a certificate or narrow the domain                     |
| Termination failure    | Loop/recursion + measure               | Add a measure or use structural recursion                  |
| `Unproven`             | Proposition + reason + location        | Add a proof or change the producer                         |

## 9. Implementation Strategy

### 9.1 Phases

| Phase | Content                                                    | Output                                  |
| ----- | ---------------------------------------------------------- | --------------------------------------- |
| P4.1  | `State`/`Outcome`/`Stmt`/`Exec` and the lowering interface | Semantic objects + single-program Hoare |
| P4.2  | Hoare rules/VC/kernel integration                          | Pure-function + loop-invariant examples |
| P4.3  | `RelHoare`/`Refines`/`Equiv`                               | End-to-end `TotalOptEquiv`              |
| P4.4  | Scope/coverage/diagnostics                                 | Bounded and property tiers              |
| P4.5  | `TransVal` interface                                       | Per-pass obligations (no backend)       |
| P6    | `World`/resources/traces                                   | IO and resource Hoare                   |

The goal of phase 4 in the design outline is pure functions plus bounded/structural induction;
universal relational equivalence is extended after the inductive templates mature. Trace equivalence
belongs to phase 6.

### 9.2 Steps

1. Define `State`/`Outcome`/`Stmt`/`Program` and `Exec`; test small-step/big-step consistency;
2. Implement the `Hoare` rules and VC generation for pure functions, assignments, branches, and
   loops;
3. Implement `RelHoare`, including synchronized/one-sided loops and coupled invariants;
4. Integrate with the 011c kernel: proof-term checking and `Proved`/`Unproven`/`Disproved`;
5. Add business/data/physics examples and the translation-validation interface;
6. Add diagnostics/scope/coverage, plus performance and cached postconditions.

### 9.3 Dependencies

- 011c: core terms/kernel/`Defeq`/erasure; A0-A4;
- 027: `LogicSignature`/certificates/`Assert`/Γ;
- 027a: termination measures;
- 010b: pattern-matching completeness (coverage of loops/branches);
- 039: phases/obligation ledger/cache;
- 009/009a: ownership/borrowing q and resource layer (phase 6);
- P6: IO/resources/trace equivalence.

### 9.4 Risks

| Risk                         | Impact                                           | Mitigation                                                                |
| ---------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------- |
| Incorrect lowering/VC        | A proof is attached to a different program       | Lowering tests/auditing; reconcile obligations with the source program    |
| Program-representation drift | Semantic objects become disconnected from the IR | Fix the core IR interface; version it                                     |
| Incomplete relational logic  | Universal equivalence is difficult to automate   | Start with pure functions/bounded domains; use relational Hoare templates |
| Heap/aliasing                | Unstable contracts                               | Start with sequential programs without aliasing; add resources in phase 6 |
| Divergence/trace equivalence | Semantic gap                                     | Use v1 partial correctness; fill the gap in phase 6                       |
| Performance                  | Slow compilation                                 | Cache/incremental postconditions; prioritize correctness                  |
| Specification intent         | The wrong object is accepted                     | Have people confirm the specification; have tools report scope            |

### 9.5 Acceptance Criteria

- The three-domain examples pass kernel checking;
- `Unproven` diagnostics contain the proposition, reason, and location;
- Adversarial tests cover forged proofs, incorrect invariants, coverage beyond the domain, and
  forged counterexamples;
- Mutation tests ensure that deleting a rule causes the corresponding test to fail;
- Existing accepted programs exhibit zero drift (L2 is disabled by default);
- Documentation and baselines are updated in the same commit.

## 10. Open Questions

| #   | Question                     | Options                                           | Recommendation                                                  | Decision required   |
| --- | ---------------------------- | ------------------------------------------------- | --------------------------------------------------------------- | ------------------- |
| Q1  | Program representation       | Core IR / source AST                              | Core IR; version the interface                                  | Yes (scope)         |
| Q2  | Divergence/trace equivalence | Partial correctness / trace equivalence           | v1 partial correctness; traces in phase 6                       | Yes (phase)         |
| Q3  | Heap/resources/ownership     | Abstract heap / separation logic                  | Abstract heap + frames; resources in phase 6                    | Yes (scope)         |
| Q4  | Relational logic             | RelHoare / self-composition                       | RelHoare primarily; self-composition as an alternative          | Yes (method)        |
| Q5  | Bounded coverage             | Enumeration / induction / abstract interpretation | Enumeration + induction; certificates enter the kernel          | Yes (method)        |
| Q6  | Translation validation       | Interface / backend pass                          | v1 interface; backend later                                     | Yes (scope)         |
| Q7  | SMT proof term               | Adapter / registered lemma                        | Registered lemma + adapter; to be finalized by the 027 revision | Yes (027 scope)     |
| Q8  | Specification intent         | Human confirmation / tool inference               | Human confirmation; tools report scope                          | No (process)        |
| Q9  | Concurrency                  | Sequential / concurrent                           | Sequential first; concurrency in phase 6                        | Yes (phase)         |
| Q10 | Performance/IR stability     | Interpreter / IR                                  | IR first; performance later                                     | No (implementation) |

## 11. Alternatives

| Alternative                 | Approach                                                  | Boundary                                                                 |
| --------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------ |
| Shallow embedding           | Programs are state functions; Hoare is a direct predicate | Loops/mutations/calls are difficult to express; relational logic is weak |
| Hoare only                  | Single-program properties                                 | No interprogram equivalence/translation validation; L2 is incomplete     |
| External tools              | Export to Dafny/Why3/Coq                                  | Two languages/toolchains; the acceptance target diverges                 |
| Whole-compiler verification | Verify the entire compiler                                | High cost; the translation-validation interface is more realistic        |
| Automatic VC + SMT          | Trust SMT’s `unsat`                                       | Conflicts with 027’s trust model; rejected                               |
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

### 12.2 Summary of Judgments

```text
Exec    : (p: Program, c: Stmt, s: State, o: Outcome) -> Type
Hoare   : (P: State -> Type, c: Stmt, Q: State -> Type) -> Type
RelHoare: (R: (State, State) -> Type, c1: Stmt, c2: Stmt, S: (State, State) -> Type) -> Type
Refines : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
Equiv   : (p1: Program, e1: FuncName, p2: Program, e2: FuncName) -> Type
TransVal: (src: Program, e1: FuncName, ir: Program, e2: FuncName) -> Type
```

### 12.3 Terminology

| Term                 | Meaning                                                                            |
| -------------------- | ---------------------------------------------------------------------------------- |
| L2                   | Interprogram relational layer: equivalence, refinement, and translation validation |
| State                | Local variables + heap + world                                                     |
| Exec                 | Big-step operational semantics; partial correctness                                |
| Hoare                | Single-program partial-correctness judgment                                        |
| RelHoare             | Relational judgment over two programs                                              |
| Refines              | Behavior-set inclusion (unidirectional)                                            |
| Equiv                | Bidirectional refinement                                                           |
| TransVal             | Source/IR translation-validation relation                                          |
| Scope                | The universal, bounded, and property tiers                                         |
| Coverage certificate | A proof that bounded verification covers its domain                                |

### 12.4 Cross-Reference to Existing RFC Clauses

| Clause                           | Treatment in 027c                                            |
| -------------------------------- | ------------------------------------------------------------ |
| RFC-027 pre/post refinement      | Retained as a property/partial-correctness fragment of 027c  |
| RFC-027 §6 loop invariants       | Retained and incorporated into the Hoare judgment            |
| RFC-027 §7 termination           | Retained; total correctness additionally requires Terminates |
| RFC-027 §8 SMT trust             | Retained; `unsat` does not imply Proved                      |
| RFC-011c proof terms/kernel      | Dependency; relational proofs use the same kernel            |
| RFC-010b pattern matching        | Dependency; branch/loop coverage                             |
| RFC-039 phases/obligations       | Add L2 obligations; phases 4/6                               |
| Three-rule specification surface | Unchanged                                                    |

### 12.5 Example Index

- Shopping cart `TotalOptEquiv`: §4.2, §7.1;
- Loop invariants `SumAt`/`UpTo`: §7.2;
- Projectile momentum: §7.3;
- Translation-validation interface: §5.6, §7.4;
- Scope/coverage: §4.4, §6.8.

## 13. Lifecycle and Destination

This document is a **draft**. After approval:

- Move it to `rfc/review/`; update the RFC index and `TRACKING.md` (generated by a script);
- Review it in the same batch as 011c; land the dependent RFC-027 revision in the main RFC text
  rather than copying it into this document;
- Add the implementation status and PR after implementation is complete; synchronize SPEC after the
  RFC is accepted;
- Clauses that are not accepted do not constitute commitments of the current language.

## 14. References

- RFC-027, RFC-011c, RFC-027a, RFC-010, RFC-010b, and RFC-039 (this repository).
- C. A. R. Hoare, _An Axiomatic Basis for Computer Programming_ (1969).
- N. Benton, _Simple Relational Correctness Proofs for Static Analyses and Program Transformations_
  (POPL 2004).
- A. Pnueli, M. Siegel, E. Singerman, _Translation Validation_ (TACAS 1998).
- K. R. M. Leino, _Dafny_; J.-C. Filliâtre, A. Paskevich, _Why3_.
- Design outline `docs/src/dev/design/verification.md` (§2.2–§2.4, §5.2–§5.5, §9.7).
