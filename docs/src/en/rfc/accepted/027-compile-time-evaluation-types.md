---
title: 'RFC-027: Compile-Time Predicates and Unified Static Verification'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-06-07'
updated: '2026-12-12'
impl_status: 'in-progress'
impl_percent: 40
issue_number: 90
issue_url: 'https://github.com/ChenXu233/YaoXiang/issues/90'

issue: '#90'
---

# RFC-027: Compile-Time Predicates and Unified Static Verification

> **References**:
>
> - [RFC-009: Ownership Model](009-ownership-model.md)
> - [RFC-010: Unified Type Syntax - name: type = value Model](010-unified-type-syntax.md)
> - [RFC-011: Generic System Design](011-generic-type-system.md)
> - [RFC-024: Concurrency Model Based on spawn Blocks](024-concurrency-model.md)
>
> **Supersedes**:
> [RFC-022: Hoare Logic Static Verification Support (Specification Comments and Specification Types)](../deprecated/022-hoare-logic-static-verification.md)
> — Deprecated

## Abstract

This RFC proposes introducing **compile-time predicates** into YaoXiang as first-class citizens and
unifying all compile-time static verification into a single **proof pipeline**. Compile-time
predicates are not external specification comments—they are functions. A function that returns a
Type can be used in type positions; the compiler invokes it at compile time and checks its return
value. Types are propositions, and compile-time evaluation is proof.

**Core argument**: The sole job of type checking at compile time is to construct and verify proof
terms. Type equalities, token conflicts, dependent type reduction, compile-time predicate
evaluation, and Hoare-logic entailment are all different kinds of type checking within the
compile-time proof pipeline. They share one pipeline and one proof kernel, `Kernel::check`. Proof
terms and propositions inhabit the same **unified term world** (RFC-039); propositions are given
meaning by a **logic signature**, `LogicSignature`; proof terms are represented as core proof terms,
while external lemma and axiom libraries are encoded as **certificates**, `Certificate`. In both
forms, validity relative to a signature is determined solely by the kernel according to that
signature's rules. SMT solvers, tactics, and proof search are all **untrusted certificate
producers**: they only search for certificates; `unsat` is not `Proved`. When the kernel returns
Unproven, the programmer writes a YaoXiang proof function as explicit evidence—it is a proof term,
and the kernel verifies it in exactly the same way that it verifies any function return type.
Everything is YaoXiang code, and everything is verified by the proof kernel.

## Motivation

### Why Deprecate RFC-022?

RFC-022 designed specifications as `//!` comments:

```yaoxiang
max: (T: Ord) -> ((arr: Array(T, n)) -> T) = {
    //! requires: NonEmpty(n) = n > 0          ← this is a comment independent of the type
    //! ensures: ExistsMax(result, arr[0..n])   ← this is a comment independent of the type
}
```

This makes a fundamental error in the Curry–Howard correspondence: **it separates specifications and
types into two layers**. Comments are not types. Comments do not participate in type checking.
Comments embody the mental model of an "external tool."

The whitepaper states this plainly:

> "There are no `//!` comments. There is no separate specification language. Everything is inside
> the type system."

### Current Problems

- RFC-022's `//!` comments are an auxiliary syntax independent of the type system
- Specification types and ordinary types are two separate systems, causing conceptual redundancy
- The split between verification in Debug Builds and ignoring specifications in Release Builds
  undermines uniformity
- SMT solvers are conventionally perceived as external tools, or as "trusting Z3's unsat"—YaoXiang
  instead positions them as untrusted certificate producers: they produce candidate certificates,
  which are verified by the proof kernel
- Type checking, borrow checking, compile-time predicate checking, and macro expansion all follow
  different paths

### The Correct Mental Model

Type checking can be abstracted as a function:

```
Kernel::check(Γ, proof, proposition, signature) → Proved | Disproved(Model) | Unproven
```

All compile-time checks—simple type matching, borrow-conflict detection, and compile-time predicate
verification—are subtasks of this function. They share one proof pipeline and differ only in
proof-term complexity and construction strategy.

Every obligation carries the currently active `LogicSignature`. When the kernel returns Unproven,
the programmer supplies explicit evidence: a proof function whose return type equals the proposition
to be proved serves as a certificate. The kernel verifies it with the same signature—and this is the
same operation as ordinary type checking. Signatures are replaceable: changing the signature changes
the inference rules, but neither the kernel nor the three-valued result changes (§4.1).

## Proposal

### 1. `{}` Is the Proof Space: Types Are Assertions, and Verification Is Type Checking

YaoXiang's `{}` is the compile-time proof space. Everything inside it is an assertion, and the proof
kernel guarantees under the current `LogicSignature` that every item has a verifiable
certificate—either found automatically by a producer or supplied explicitly by the programmer
(§4.3).

```
Point: Type = { x: Float, y: Float }
#               ^^^^^^^^^^^^^^^^^^^^^  the compiler guarantees that x is Float and y is Float

List: (T: Type) -> Type = { data: Array(T) }
#                           ^^^^^^^^^^^^^^^  the compiler guarantees that data is Array(T)
```

**Generics are a special case of compile-time predicates.**

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }
#          ^^^^^^              ^^^^^^
#          parameter in the signature          {} contains only assertions
#          the compiler verifies x > 0 when it is called at compile time

List: (T: Type) -> Type = { data: Array(T) }
#      ^^^^^^^^              ^^^^^^^^^^^^^^^
#      parameter in the signature           the compiler verifies type_of(T) == Type and type_of(data) == Array(T)
```

The same pattern applies: `name: (params) -> Type = { assertions }`. The compiler does not
distinguish between "type assertions" and "value assertions"—both are evaluation goals in the proof
pipeline.

**Loop invariants do not need to be written separately. Type annotations on variables are
Floyd–Hoare invariants.**

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # the annotation references i—it tells the compiler that s's type depends on i
    mut i: UpTo(arr.len) = 0     # during initialization i=0, verify: 0 <= 0 <= arr.len → True
    while i < arr.len {
        s += arr[i]  # at this point the invariant temporarily does not hold: s == sum(arr[0..i+1])
        i += 1       # it is restored at the back edge: for the new i, s == sum(arr[0..i]) holds again
    }
    return s  # s: SumUpTo(arr, arr.len) = sum(arr[0..arr.len])
}
```

The compiler generates a verification condition for every exit from the loop body—the invariant at
the loop header and the loop condition imply that after executing the body to that exit, the
invariant holds again. A producer produces a candidate certificate for this inductive step; once
`Kernel::check` verifies it, all iterations are covered automatically. No `: decreases` is needed,
no `: Invariant` is needed, and no handwritten inductive proof is needed—the inductive step is
covered by this single verification condition for the entire iteration, rather than being
distributed across individual assignments in the body (§6).

### 2. Preconditions/Postconditions: Compile-Time Predicates on Parameter and Return Types

Abandon RFC-022's `//! requires`/`//! ensures`. Compile-time predicates become type annotations on
parameters or return values.

**On the parameter side, this is a function call.** A compile-time predicate is a function that
returns Type, so using it on the parameter side is a call—exactly like `factorial(5)`. The
return-value side introduces a new concept: the return-value parameter.

```yaoxiang
# Precondition: explicitly invoke a compile-time predicate in the parameter type
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b
#                       ^^^^^^^^^^  b is the current parameter name and is passed to Positive as an argument
#                       the compiler extracts the actual argument at the call site, substitutes it for b, and verifies Positive(actual argument)
#                       example: divide(10, 2) → verify Positive(2) = { 2 > 0 } → True
#                       example: divide(10, 0) → verify Positive(0) = { 0 > 0 } → False → compile error

# Postcondition: return-value parameter + compile-time predicate
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = {
    forall j in 0..arr.len: result >= arr[j]
}

NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
#                                            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
#                                            result is the return-value parameter, and its value is supplied by return
#                                            the compiler substitutes the returned value at the return point and verifies the postcondition
    ...
}
```

The postcondition at the `return` site requires evidence: a candidate value maintained by a loop
must carry an invariant annotation so that the compiler has an inductive hypothesis available. See
the complete loop with an invariant in the `max` example in §6.

**Key rules**:

- **Parameter side**: `b: Positive(b)`—`b` is the current parameter name and is passed to `Positive`
  as an argument. This is ordinary function-call syntax, with zero implicitness.
- **Return-value side**: `-> (result: IsMax(T, arr, result))`—`result` is the return-value
  parameter, and its value is supplied by a `return` statement. `result` exists only in the type
  signature, is referenced only by predicates, does not enter the function body's scope, and does
  not appear at the call site.
- **Return-value parameters are optional**: when there is no postcondition, it is omitted and the
  signature is identical to that of an ordinary function (`-> Int`).
- **Uniformity**: parameters and return-value parameters are the same
  concept—`parameter name: predicate call(actual argument)`—and differ only in whether the value is
  supplied by the caller or by `return`.

### 3. Path-Condition Propagation: Compile-Time Verification of Runtime Values

When a compile-time predicate is used at a binding position, its arguments are explicitly supplied
by the programmer. When a runtime value enters a refinement-type parameter, the producer collects
path conditions and produces a candidate certificate, which `Kernel::check` verifies under the
current `LogicSignature`; the programmer does not need to pass proof implicitly, and explicit
evidence is a first-class form used when filling such gaps (§4.3).

#### 3.1 Explicit Function Calls

When a compile-time predicate is used at a binding position, its arguments are explicitly supplied
by the programmer—this is simply a function call, with zero implicitness.

`Positive: (x: Int) -> Type = { x > 0 }` is a compile-time predicate constructor. When it appears at
a binding position (a parameter declaration, variable declaration, or return type), the programmer
explicitly supplies the name of an already-bound variable:

```yaoxiang
b: Positive(b)
// b is already declared as the current parameter; Positive(b) is a function call
// after normalization: b: { b > 0 }
```

The compiler need not implicitly fill in arguments—`b: Positive(b)` is a function call just like
`f(5)`. `b` is bound as a parameter name, and its type annotation `Positive(b)` refers to `b`
itself. This is the standard dependent-type pattern, not an implicit expansion rule.

**Unification with RFC-010's `self`**: RFC-010 establishes that `self` is not a keyword but merely a
naming convention for parameters ("writing `p`, `this`, or `x` has exactly the same effect").
`b: Positive(b)` shares the same mechanism—the name of a parameter can be referenced in a type
annotation. `self` appears in `self: Point`, while `b` appears in `b: Positive(b)`; both type
annotations refer to the parameter itself. The only difference is the complexity of the type
annotation; the mechanism is exactly the same—once a name is bound, a type may depend on that name.

Return types use explicit function calls in the same way:

```yaoxiang
Sorted: (arr: Array(T)) -> Type = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }

sort: (arr: Array(T)) -> (result: Sorted(result)) = { ... }
//                        ^^^^^^^^^^^^^^^^^^^^^^^
//                        result is the return-value parameter; Sorted(result) is a function call
//                        the compiler substitutes the returned value for result at the return point and verifies Sorted(returned value)
```

The same applies to local variable declarations:

```yaoxiang
let x: Positive(x) = 5
// x is bound to 5; Positive(5) → { 5 > 0 } → True → passes

// let y: Positive(y) = 0
// y is bound to 0; Positive(0) → { 0 > 0 } → False → compile error
```

#### 3.2 Path-Condition Collection

When a runtime value appears in a conditional branch, the compiler automatically collects path
conditions to form an **assumption set** for the current scope. These assumptions participate in
verification as background knowledge for compile-time Bool evaluation.

```yaoxiang
if y > 0 {
    // the compiler automatically obtains the assumption here: { y > 0 }
    let result = divide(x, y)
    // verification condition: (y > 0) ⇒ (y > 0)
    // the proof pipeline determines that the implication holds → Proved
} else {
// the assumption in this branch: { !(y > 0) }
// if divide(x, y) is called, the verification condition is !(y > 0) ⇒ y > 0
    // the proof pipeline determines that the implication does not hold → Disproved
}
```

This is not a hard-coded special mode in the compiler—it is the natural behavior of the compile-time
proof pipeline. At every type-checked call site, the pipeline receives:

```
{background assumptions} ⇒ {verification goal}
```

The proof pipeline determines entailment. Proved → pass; Disproved → compile error + counterexample;
Unproven → compile error + unresolved proposition. The background assumptions come from the path
conditions at the current program point.

#### 3.3 Assumption Stack

While analyzing control flow, the compiler maintains an assumption set for each basic block:

- **if-guard**: `if y > 0` → push `y > 0` onto the true branch and `!(y > 0)` onto the false branch
  (if an else branch is used)
- **match pattern**: `if let Some(v) = opt` → push `opt == Some(v)` within the branch
- **Logical conjunction**: `if x > 0 and y < 10` → push `x > 0` and `y < 10` within the branch
- **Function precondition**: when calling `divide(a, b)`, the evidence that `b` satisfies `Positive`
  must come either from the current assumptions or from the actual argument's own refinement-type
  annotation (if `b` is already annotated as `Positive`, its type carries `b > 0`)
- **Assignment**: when executing `let z = y`, existing refinement conditions on `y` are transferred
  to `z`

All assumptions are materialized as Proof variables in Γ during elaboration and are passed to
`Kernel::check` through the entry Γ. Only when a producer needs SMT does it translate the same Γ
into SMT-LIB background assertions. Certificates do not carry assumptions.

#### 3.4 Compilation Error When Static Evidence Is Unavailable

If the programmer directly writes:

```yaoxiang
divide_user_input: (x: Int, y: Int) -> Int = divide(x, y)
```

there is no `y > 0` assumption at the current program point, and the actual argument `y` itself has
no `Positive` type annotation. The verification condition is:

```
{} ⇒ { y > 0 }
```

The pipeline returns `Disproved` (the implication does not hold) → compile error:

> Unable to prove that argument `b` satisfies `Positive` in the `divide` call. `y` comes from a
> function input and has no proven bound. Consider guarding the call with an if branch:
> `if y > 0 { divide(x, y) }`.

YaoXiang requires static evidence whenever a runtime value enters a refinement-type parameter. This
is the core of the hard-safety philosophy: code for which `Kernel::check` cannot verify a
certificate under the current signature must not compile.

**Obligation generation must be exhaustive.** The verification condition above arises from the fact
that an actual argument enters a refinement-typed parameter, regardless of where the call appears
syntactically: `return divide(x, y)`, `divide(x, y) + 1`, or `divide(x, y)` nested in a condition or
in another call's actual arguments all generate the same obligation. If an obligation has more than
one free variable, its free variables include runtime values, or its shape exceeds the
verification-condition generator's supported forms, the result is `Unproven`—a compile error with an
unresolved proposition (§12.3). The verification-condition generator has no escape hatch for
postponing an obligation: shapes it cannot process must produce an error and must not be skipped.

#### 3.5 Relationship to the Unified Pipeline

Path-condition propagation is not an additional mechanism. It is a direct extension of the
compile-time proof pipeline to control-flow analysis:

| Stage                             | Responsibility                                                                                                                                        |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Path-condition collection         | During compiler control-flow analysis, annotate each basic block with an assumption set                                                               |
| Verification-condition generation | When encountering a type constraint that requires verification, combine path conditions + actual-argument type information                            |
| Proof-pipeline decision           | A certificate producer produces a candidate proof/certificate → `Kernel::check(Γ, proof, proposition, signature)` → three-valued result               |
| Result                            | `Proved` → pass; `Disproved` → compile error + counterexample; `Unproven` → compile error + unresolved proposition + suggestion for explicit evidence |

There are no new components and no special rules. Path conditions are a local assumption set `Γ` for
a `LogicSignature`; they share the same pipeline and budget system as type equalities and borrow
constraints.

### 4. Proof Kernel: `Kernel::check`

All compile-time checks share one pipeline and one **proof kernel**. The kernel's sole decision
entry point is:

```text
Kernel::check(
    Γ           : Context,
    proof       : ProofTerm | Certificate,
    proposition : Proposition,
    signature   : LogicSignature,
) -> CheckVerdict<Checked>
```

`check` is a **pure function**: given the same Γ, proof, proposition, and signature, it always
returns the same result; it does not read solver state, the clock, or filesystem paths. It does
exactly one thing—replay the derivation steps of `proof` according to the `rules` in `signature`,
checking each step's rule instance, premises, Γ membership, and substitutions for validity, and
confirming that the final conclusion is exactly `proposition`. The kernel does not search, guess, or
complete proofs; if the proof lacks a step, uses the wrong rule, or has a mismatched conclusion, it
must not return `Proved`.

- **Γ is the real type context**: variable bindings + Proof type assumptions. Path conditions are
  materialized as Proof variables in Γ during elaboration; assumptions come only from here.
- **proof has two forms**: internal proofs use core proof terms (011c); `Certificate` encodes the
  steps of external lemma and axiom libraries. Both forms use the same entry point and the same
  kernel; no second checker is created.
- **`Certificate` does not carry a `context` field**: certificates do not supply assumptions;
  `Assumption` only references variables in Γ.
- **The signature supplies rules and libraries**: sorts/rules/axioms/libraries/hash all reside in
  `signature`; `check` recognizes only rules and axioms registered in the signature.

This is the same picture as RFC-039's **unified term world**: type positions and value positions
share the same compile-time terms; propositions (`Proposition`), proof terms (`ProofTerm` /
`Certificate`), and the sorts/rules/axioms in the signature are all part of this one term system,
with no separate proof language. Equality checking (§12.1) is a pure decision procedure; the erased
reading of `q=0` follows 011c §5.6 (`n: N` remains pinned, and the call-side evidence obligation for
ordinary bindings is retired); Σ witnesses (§13) are construction-site obligations—all three feed
into the same `check` without opening separate trust channels.

The three values of `CheckVerdict<Checked>` are consistent with §4.1: `Proved(checked)` carries a
proof/certificate verified by the kernel, `Disproved(model)` carries a counterexample confirmed by
the kernel, and `Unproven` carries an unresolved proposition and a reason. Only `Proved(checked)`
allows an obligation to pass; `checked` is the proof/certificate that can be cached at compile time
and reused incrementally.

```
编译期义务（命题 + 当前 LogicSignature）
        │
        ├── producer 编排（都不可信，见 §8）
        │   ├── 内核直判规则：结构等价、βδι-归约、令牌活性事实
        │   ├── Γ 等式事实 / q 擦除读数（011c §5.6）
        │   ├── 显式证据：证明函数、axiom library / proof library 条目
        │   └── SMT / tactics / proof search：产出候选 Certificate
        │
        ▼
Kernel::check(Γ, proof, proposition, signature)
        │  按 signature.rules 重放每一步；不用「unsat」顶替检查
        ▼
 ┌──────────────────────────────────────────────┐
 │ Proved(checked)   → 编译通过（证书编译期留存）│
 │ Disproved(model)  → 编译错误 + 反例           │
 │ Unproven          → 未解命题 + 原因 + 补证据  │
 └──────────────────────────────────────────────┘
        │
        ▼
Unproven → 提示补显式证据（证明函数 / 换签名 / 补公理）
        │
        ▼
再次 check ──→ Proved(checked) ──→ 编译通过
```

#### 4.1 `CheckVerdict`: Three-Valued Algebra and Logic Signatures

`check` returns three possible results—an inevitable consequence of the halting problem and the
natural partition of proof theory:

```text
CheckVerdict<C> = Proved(checked: C) | Disproved(model: Model) | Unproven(reason, subject)
```

- **`Proved(checked)`** → halt; the proof has been verified step by step under `signature`, and its
  conclusion equals `proposition`. The obligation passes; `checked` is the proof/certificate that
  can be cached at compile time (§13).
- **`Disproved(model)`** → halt; a counterexample `model` exists. Compile error + counterexample +
  source location.
- **`Unproven(reason, subject)`** → within the current signature, evidence set, and resource limits,
  the producer did not provide a verifiable proof/certificate. Compile error + unresolved
  proposition + reason + **suggestion for explicit evidence** (the diagnostic shape in §12.3).

**Public result and implementation result**: the public type is `CheckVerdict<Checked>`, where
`Checked` is a kernel-verified `ProofTerm` or `Certificate`; the implementation-side
`ProofResult = Result<C, ProofFailure>` adapts the payload of the same result. `ProofFailure`
uniformly carries the failure side (Disproved / Unproven, etc.), so the diagnostic layer recognizes
only one failure algebra.

**Unproven ≠ False.** The kernel saying "cannot determine this" is not equivalent to the proposition
being false—it only means that there is no certificate under the current `signature` and current
evidence set that passes the check. This is honesty, not a defect.

**The logic signature `LogicSignature`** determines "what counts as a valid derivation step." It is
replaceable data:

```text
LogicSignature {
    sorts        : Map<SortName, SortDecl>          // categories of terms and propositions
    rules        : Map<RuleId, InferenceRule>       // derivation rules that the kernel can replay
    axioms       : Map<AxiomId, Proposition>        // axioms accepted by this signature
    libraries    : [LibraryRef]                     // all axiom/proof libraries; see below
    hash         : ContentHash                     // covers all entries in sorts/rules/axioms + libraries
}
LibraryRef {
    kind         : LibraryKind                     // Axiom | Proof
    id           : LibraryId                       // namespace for entry IDs within the library
    manifest     : Manifest                        // entry IDs + proposition/rule shapes + origins
    hash         : ContentHash                     // content hash over the canonical manifest bytes
}
SortDecl {
    space        : SpaceExpr                       // space template; see below
    arity        : [SortName]                      // argument sorts accepted by this sort constructor
}
SortSpace = Data | Proof | TypeLevel
SpaceExpr =
    Const(SortSpace)
  | Join(SpaceExpr, SpaceExpr)
  | Param(Index)
```

Each `SortDecl` in `sorts` has a `space` template, which is the **sole criterion for whether an
application of a type family is a proposition, data, or a type-level term**. `space = Proof` means
that inhabitants of the sort are proof terms (propositions / refinement types / results of proof
families); `Data` means that inhabitants are runtime data (`Int`, `Array`, `Vec`, ordinary records);
`TypeLevel` means compile-time type-level terms with runtime erasure. `Pos` (a refinement predicate
such as `{ v > 0 }`), `Assert`, `Terminates`, and `proof/type family` values that return
`space=Proof` have `space=Proof`; a **data type family** such as `Array: (T: Type, N: Int) -> Type`
has `space=Data`. The space of a record/Π is computed by joining the spaces of its fields/return
type, and the space of a type-family application is obtained by instantiating the template;
`Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and joining `Data` with any
template yields `Data`. `space` is registered as a template by library manifests / predicate
declarations; it is never guessed from field names, actual-argument shapes, or syntax that "looks
like a predicate." The evidence classification in §14.1 reads only this field. `And(P,Q)` takes
Proof when P/Q are Proof; `ExistsI` and `Acc` follow the singleton-elimination criterion in 011c
§5.7; if `space` cannot be resolved, elaboration reports an error, and the kernel accepts only the
resolved three-valued result.

`libraries` is a **list**: one signature may adopt multiple axiom libraries and multiple proof
libraries simultaneously—for example, the built-in `linarith` axiom library + a user's `zfc-core`
axiom library + the `std-proofs` proof library + project-private proof libraries. Each library
carries its own `kind`, `id`, `manifest`, and `hash`. Every entry in `axioms` belongs to a
`kind=Axiom` library by `LibraryId`, while proof-library entries belong to a `kind=Proof` library by
`LibraryId`. `signature.hash` covers `sorts/rules/axioms` **and all entries in `libraries`** (not
merely one); adding or removing any library or changing one byte of any manifest changes the
signature, invalidating cache keys, certificates, and incremental reuse. The proof-term mode and the
`Certificate` mode share the same signature-hash domain; changing the signature invalidates caches
and certificates in both modes.

- `sorts`, `rules`, and `axioms` are the signature proper; every entry in `axioms` must belong to a
  `kind=Axiom` library in `libraries` and be registered in that library's `manifest`. A certificate
  that references an axiom not registered by any library ⇒ `check` rejects it.
- Every `LibraryRef` in `libraries` has its own manifest and content hash: the manifest lists entry
  IDs, proposition/rule shapes, and origins, and `hash` is computed over the manifest's canonical
  bytes; `kind` distinguishes axiom libraries from proof libraries. The signature `hash` covers
  `sorts/rules/axioms` and **all** `LibraryRef`s (not two hashes).
- Built-in libraries (`Int` linear arithmetic, `Array` length, `Assert` bridging, etc.) are ordinary
  `LibraryRef`s in `libraries` that merely ship with the compiler; they are peers of user and
  project libraries and are **not hard-coded trust roots in the kernel**. Trust derives from the
  fact that "this signature and its `libraries` list were adopted by this compilation," not from the
  name of a library or solver.

Signatures are replaceable, and replacement is data replacement rather than kernel replacement:

| Signature                                    | sorts / rules values                                                   | Typical use                                              |
| -------------------------------------------- | ---------------------------------------------------------------------- | -------------------------------------------------------- |
| Classical arithmetic fragment                | Linear-arithmetic sorts + no quantifier rules                          | `x > 0`, `0 <= idx < arr.len`                            |
| Classical first order (with excluded middle) | Classical sequent rules + excluded-middle axiom                        | Classical entailment, proof by contradiction             |
| Constructive                                 | Constructive rules, no excluded middle, no double-negation elimination | Extracting witnesses and avoiding nonconstructive proofs |
| ZFC fragment                                 | Set-theory sorts + registered choice/extensionality axioms             | Propositions requiring set-theoretic vocabulary          |

`Proved` is always **signature-relative**: the same proposition may be `Proved` under a classical
signature and `Unproven` under a constructive signature. A certificate carries `signature_hash`;
`check` first verifies that the hashes match and then replays the certificate; a hash mismatch
immediately yields `Unproven`, with no attempt at "roughly compatible" interpretation.

**Cross-signature use must be explicit.** Let `A`/`B` be two signatures, `P` a proposition in `A`,
and `certA` a certificate verified under `A`. To use the conclusion in `B`, there are exactly three
legal paths, each of which must leave an inspectable trace:

1. **Translation term**: provide `translate: A.Proposition → B.Proposition` and a certificate
   verifying it under `B`; obtain `Q = translate(P)`, and then prove `Q` under `B`.
2. **Bridging axiom**: register an explicit bridging axiom in a `kind=Axiom` library in
   `B.libraries` (for example, "A's corresponding rule has an interpretation on B's corresponding
   sort"); the certificate references `(LibraryId, AxiomId)`; `B.hash` changes with that
   registration.
3. **Reproof**: directly construct a new certificate for `P` under `B`.

An implicit transfer of "`Proved` under `A` ⇒ `Proved` under `B`" is never permitted, nor may
`certA` be reused merely by replacing its signature hash. Σ cross-module exports (§13) and the
cross-module form of erased `q` readings follow these same three paths.

A hard budget limit is the engineering solution to the halting problem (the numerical values appear
in §8.4). There is no knob—offering one amounts to asking the user, "Do you think your program will
halt?" The user does not know, and neither does the compiler. Exhausting the budget yields
`Unproven(reason=BudgetExceeded)`, not `Disproved`.

#### 4.2 `ProofTerm` / `Certificate`: Signature-Relative Proof Terms

A **certificate** encodes the proof steps of an external lemma / axiom library and has meaning only
relative to a `LogicSignature`. Internal proofs use core proof terms directly (011c); both forms
enter the same kernel:

```text
Certificate {
    signature_hash : ContentHash            // must equal signature.hash
    proposition    : Proposition           // conclusion, a term in the unified term world
    steps          : [ProofStep]           // derivation sequence according to signature.rules
    evidence_refs  : [EvidenceRef]         // references to explicit evidence
}
ProofStep {
    rule       : RuleId                   // must match signature.rules
    premises   : [StepId | AxiomId | GammaVar | EvidenceId]
    conclusion : Proposition
    subst      : Substitution            // term substitution, a term in the unified term world
}
EvidenceRef = ExplicitProof(ProofTerm)     // proof function / explicit evidence written by the user; AstNodeId is for diagnostics only
            | LibraryAxiom(LibraryId, AxiomId)
            | LibraryProof(LibraryId, ProofId)
            | ProducerHint(bytes)          // hints for SMT/tactics/proof search; not trusted directly
```

For each `ProofStep`, `check` performs four mechanical tasks: ① `rule` exists in `signature.rules`;
② `premises` point to earlier steps, registered axioms, Γ variables, or explicit evidence and are
individually resolvable; `GammaVar` must match an entry Γ, and certificates do not supply
assumptions; ③ applying `subst` to the rule pattern yields the same term as `conclusion` (equality
follows the pure decision procedure in §12.1); ④ the final step's `conclusion` is the same as the
proof's conclusion. If any of these does not hold ⇒ `Unproven`, with the failing step identified; a
producer's `unsat` does not bypass these four checks.

`ProducerHint` is only a hint: a producer may attach it to a candidate certificate—for example, an
SMT-LIB script, model, or tactic trace—but the kernel neither executes it nor treats it as a rule;
it only serves to indicate "how to complete the candidate into a checkable set of `steps`." Failure
to complete it still results in `Unproven`.

#### 4.3 After Unproven: Supply Explicit Evidence (Proof Functions Are First-Class)

When the kernel returns `Unproven`, the diagnostic must suggest **supplying evidence** and
distinguish "cannot determine this" from "not true" (see the diagnostic shape in §12.3). Legal forms
of supplied evidence are treated as **first-class**—they are proof terms in the unified term world:

- **Proof function**: a YaoXiang function whose return type equals the proposition to be proved.
  Elaboration converts it into a core proof term; `EvidenceRef::ExplicitProof(ProofTerm)` carries
  that term, and `AstNodeId` is used only for diagnostics. The kernel verifies it through exactly
  the same mechanism as verifying `add(a, b): Int`. During migration, a Bool-execution form is
  permitted, provided the trust assumptions and migration inventory are registered in the signature;
  new code must return a proof term representing the proposition.
- **Axiom-library entry**: an axiom registered in the signature, `EvidenceRef::LibraryAxiom`.
- **Proof-library entry**: a named proof (reusable, unit-testable, and carrying a manifest hash),
  `EvidenceRef::LibraryProof`.
- **Existing kernel certificate**: a certificate already `Proved(checked)` under the same
  `signature_hash`, reused directly or used as a premise.
- **Change signature / add an axiom / write a translation term**: follow the three cross-signature
  paths in §4.1, explicitly register the relevant item, and run `check` again.

```text
命题    = 类型（统一项世界里的 Proposition）
证明    = 程序（该类型的一个值，即 core proof term / Certificate 的 steps）
验证    = Kernel::check(Γ, proof, proposition, signature)
信任    = 该签名被本次编译采用 + 证明逐步可重放；不来自求解器
```

If a candidate certificate produced by SMT/tactics/proof search cannot be completed into `steps`,
the result falls back to `Unproven`—the programmer supplies explicit evidence or asks the producer
to try a different search path. No AI is needed, no export to Coq is needed, and no new concept is
needed.

```yaoxiang
# Proposition: a refinement property that the compiler cannot prove automatically
FirstIsMin: (T: Ord, arr: Sorted(T)) -> Type = {
    forall i in 0..arr.len: arr[0] <= arr[i]
}

# Explicit evidence: the programmer writes a function whose return type is the proposition above
# The kernel verifies it—exactly as it verifies add(a,b): Int
first_is_min: (T: Ord, arr: Sorted(T)) -> FirstIsMin(T, arr) = {
    ...
}
```

**A property that cannot be proved automatically at compile time → the programmer supplies explicit
evidence (a first-class proof term) → the kernel verifies it under the signature.** The entire
process is a smooth continuum—the producer finds easy certificates for you, leaving the difficult
ones to you.

#### 4.4 Layered Dependencies Within the Pipeline

The producers above share the same `Kernel::check` interface, but there is an orchestration order.
Type equality is a prerequisite for all subsequent analyses; ownership/token checks depend on type
information; refinement-predicate verification depends on the results of the preceding two layers.
The compiler orchestrates the layers, and an expression with a lower-layer failure does not enter
the upper layers, avoiding wasted search budget on programs that already have type errors. **Every
layer's conclusion must still be verified by `check`; the layer order only determines which
candidate certificate is requested from which producer first.**

```
编排顺序（同一内核，分层调度）
├── 第 0 层：类型等式（T1 == T2）
│   └── 内核直判规则（defeq）→ 产出候选证书 → check
├── 第 1 层：所有权/令牌冲突
│   └── 流敏感活性事实 → 产出候选证书 → check
└── 第 2 层：精化谓词/霍尔蕴含
    └── producer（Γ 证据 / proof library / SMT 搜索）→ 候选证书 → check
```

Every layer still returns `Proved/Disproved/Unproven` and shares the same interface, the same
`signature`, and the same budget system.

### 5. Unification of the Three Layers of Functions

| Layer                  | Execution time | Input      | Output | Example                                        |
| ---------------------- | -------------- | ---------- | ------ | ---------------------------------------------- |
| Value-level function   | Runtime        | Value      | Value  | `add: (a: Int, b: Int) -> Int = a + b`         |
| Type constructor       | Compile-time   | Type/value | Type   | `List: (T: Type) -> Type = { data: Array(T) }` |
| Compile-time predicate | Compile-time   | Value      | Type   | `Positive: (x: Int) -> Type = { x > 0 }`       |

All use the same `name: type = value` syntax. Compile-time predicates and type constructors use the
same compile-time proof pipeline—`{}` is the proof space.

### 6. Loops: Floyd–Hoare Verification-Condition Generation

Loops do not need separate `: Invariant(...)` or `: decreases(...)` annotations. Compile-time
predicate type annotations on variables define Floyd–Hoare-style assertions—the compiler generates
verification conditions from the type annotations, and the proof pipeline decides them.

The core mechanism is that a loop invariant `Inv` is the conjunction of refinement constraints at
the loop header **that are affected by the loop body**. Let the set of variables assigned in the
loop body be `W`: `Inv` includes the refinement constraints of every variable that is still in scope
at the loop header and whose type constraint's free variables either belong to `W` or intersect `W`;
constraints on all other variables are unaffected by the loop and remain available as usual. The
compiler generates one verification condition for every exit from the loop body:

| Exit                                                       | Verification condition                              | Meaning                                                       |
| ---------------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------- |
| Back edge (normal completion of the body, `continue`)      | `Inv ∧ cond ⇒ wp(path reaching the back edge, Inv)` | Inductive step: the invariant holds again after one iteration |
| `break` (refinement variables remain observable afterward) | `Inv ∧ cond ⇒ wp(path reaching break, Inv)`         | The invariant holds on an early exit                          |

`wp(s, Q)` is the weakest precondition of statement `s`. The assumption set after normal loop
completion is `Inv ∧ ¬cond`; a `return` that exits the function has its return-site obligation
decided according to the local assumption set at the `return` program point.

**`Inv` is not an assumption within the loop body.** Between two assignments, the invariant may
temporarily fail—this is the prerequisite for verifying multivariable invariants: after
`s += arr[i]` and before `i += 1`, `s == sum(arr[0..i])` does not hold for the old `i`. The
assumption set at each program point in the loop body contains only path conditions and assignment
facts established within the current iteration, plus constraints unaffected by the loop; obligations
for call arguments, return values, and similar constructs in the body are decided according to this
local assumption set.

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # the annotation references i; during initialization i=0, verify: 0 == sum(arr[0..0]) → True
    mut i: UpTo(arr.len) = 0     # verify: 0 <= 0 <= arr.len → True
    while i < arr.len {
        # The body assigns s and i, so Inv = { s == sum(arr[0..i]), 0 <= i <= arr.len }.
        # Back-edge verification condition (one condition for the whole body):
        #   Inv ∧ i < arr.len ⇒ s + arr[i] == sum(arr[0..i+1]) ∧ 0 <= i + 1 <= arr.len
        #   s + arr[i] == sum(arr[0..i]) + arr[i] == sum(arr[0..i+1])   follows from Inv
        #   0 <= i + 1 <= arr.len                                        follows from Inv and i < arr.len
        # Compiler + SMT: linear arithmetic, milliseconds → Proved
        s += arr[i]
        i += 1
    }
    return s  # at this point s: SumUpTo(arr, arr.len), that is, s == sum(arr[0..arr.len])
}
```

A loop invariant is exactly the type annotation on a variable—the programmer writes the type, and
the compiler checks the inductive step. The compiler need not "discover" the invariant or "perform
induction automatically"; it generates one verification condition for each exit and hands it to the
proof pipeline.

**The invariant must be verified over the entire loop body.** Verifying assignments one at a time is
unsuitable for multivariable invariants: it classifies the correct multivariable update above as a
violation. After `s += arr[i]`, `s == sum(arr[0..i])` should not hold for the old `i`. To accept
correct multivariable updates, the body must not be re-verified assignment by assignment; but
without such re-verification, a separate criterion is needed to determine whether the invariant is
actually preserved. Otherwise, the following loop body that breaks the invariant would also pass:

```yaoxiang
Inv: (i: Int, s: Int) -> Type = { s == i }

f: (n: Int) -> Int = {
    mut i: Int = 0
    mut s: Inv(i, s) = 0
    while i < n {
        s = s + 5   # at this point s ≠ i
        i = i + 1   # at the back edge s = i + 5 ≠ i
    }
    return s       # the type claims s == i, while in fact s == 5 * n
}
```

The back-edge verification condition `Inv ∧ i < n ⇒ s + 5 == i + 1` does not hold under `s == i`, so
compilation fails with a counterexample. Overall verification also does not mean "anything goes in
the loop body": if the `sum` loop body above is changed to advance `i` first and then add `arr[i]`
to `s`, the back-edge verification condition becomes `s + arr[i+1] == sum(arr[0..i+2])`, which
likewise cannot be derived from `Inv`.

**Comprehensive example: `max`.** The postcondition in §2 requires evidence at the `return` site,
and that evidence comes from the loop variables' own invariant annotations:

```yaoxiang
NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }
IsMaxUpTo: (T: Ord, arr: Array(T), n: Int, result: T) -> Type = {
    forall j in 0..n: result >= arr[j]
}
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = { IsMaxUpTo(T, arr, arr.len, result) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
    mut i: UpTo(arr.len) = 1
    mut candidate: IsMaxUpTo(T, arr, i, candidate) = arr[0]   # initial i = 1: candidate >= arr[0] → True
    while i < arr.len {
        if arr[i] > candidate { candidate = arr[i] }
        i += 1
    }
    return candidate   # Inv ∧ i >= arr.len ⇒ IsMax(T, arr, candidate)
}
```

The back-edge verification condition is computed once for each of the two paths. On the path where
`candidate = arr[i]` is executed, the new `candidate` is greater than the old value, is not less
than any element of `arr[0..i]`, and is not less than `arr[i]`; on the path where it is not
executed, the branch condition gives `arr[i] <= candidate`. On both paths, `0 <= i + 1 <= arr.len`
follows from `Inv` and `i < arr.len`.

#### 6.1 Dependency Tracking: Dependent Types on Mutable Variables

The mechanism above presupposes that the compiler knows that the type annotation `SumUpTo(arr, i)`
of `s` refers to `i`—when `i` changes, the type constraint of `s` changes accordingly. This requires
the compiler to maintain a **type-dependency graph between variables**.

**Data structure**:

```
TypeDepGraph: Map<VarName, Set<VarName>>
# The key is the depended-on variable; the value is the set of variables whose type annotations refer to it
# Example: { i: {s}, j: {s, t}, ... }
```

**Construction**: when the type checker processes `mut v: Pred(... x ...) = init`, it resolves
free-variable references in the arguments of `Pred(...)`. If an argument refers to a mutable
variable `x` in the current scope, it records `x → v` in the dependency graph. **`v` itself also
counts**: when the constraint's free variables include `v` (for example, `b: Positive(b)`), it
records the self-loop `v → v`. When a variable with a refinement type is assigned, the newly
assigned value must satisfy its own type constraint again—after `mut b: Positive(b) = 1`, writing
`b = v` (where `v` is a function parameter) produces the verification condition `Positive(v)`. If
there is no evidence at the current program point, compilation fails as described in §3.4.

**Trigger**: when a depended-on variable `x` is assigned, the compiler:

1. Finds every variable in the dependency graph that depends on `x` (including `x` itself when there
   is a self-loop)
2. Outside a loop: immediately generates a verification condition for each `v` stating that "`v`'s
   current value satisfies the updated type `Pred(... x_new ...)`" and sends it to the proof
   pipeline; any result other than `Proved` is a compile error (§3.4)
3. Inside a loop: does not re-verify each assignment separately; the exit verification conditions
   described at the beginning of this section cover it uniformly. Here the dependency graph only
   answers "does this loop need to generate an invariant verification condition?"—if a variable
   assigned in the loop body appears in the free variables of some refinement constraint (including
   the constraint's own variable), one is generated

**Combined dependencies**: a variable may depend on multiple variables. A type annotation such as
`{ v: Int; v == x + y }` depends on both `x` and `y`—a change to either triggers re-verification.

**Relationship to the proof pipeline**: dependency tracking is a trigger for VC generation, not an
independent verification mechanism. It answers "when must a VC be generated?"—the proof pipeline
answers "does the VC hold?" Assignment order in a loop body is decided by the exit verification
conditions (see the two counterexamples at the beginning of this section), not by re-verification
after each assignment.

### 7. Termination Checking

**Scope: refinement types.** Termination is not an independent switch; it is part of the
**verification mode**: once a type is refined (`Refined { base, constraint }`), the computation it
annotates enters verification mode, and termination is required within that mode. Ordinary types
that have not been refined do not enter verification mode and generate no termination obligations.

This yields two corollaries:

- **Loops**: a bare `while` does not enter verification mode; when a measure variable has a
  refinement annotation (such as `i: UpTo(n)`), verification mode is entered and termination must be
  proved.
- **Recursion**: when a function signature contains a refinement (a refined parameter or a return
  type containing a refinement), verification mode is entered, and strict decrease of the measure
  must be proved at every recursive call site.

Automation takes priority within the mode: the compiler first explores for a measure automatically,
and programs for which it can prove termination pass; if exploration fails and no explicit measure
has been given, compilation fails. There is no **annotation syntax** escape hatch—the measure and
termination proposition are written in the type position, introducing no `decreases`-style syntax.
See §6.9 for the shapes of measures and explicit fallbacks.

#### 6.1 Design Principles

The compiler automatically extracts the information needed for termination proofs from two places:

1. **Variable type annotations**: bounds in refinement types (for example, `UpTo(n)` provides the
   upper bound `n` and lower bound `0`)
2. **Loop-body operations**: the operation applied to variables on each iteration

The compiler tries four measure-synthesis strategies in priority order and stops when it finds one.
The four strategies are a **restricted template sequence for measure exploration**. Their input
consists of refinement constraints (strategies 1–4 all begin with "a variable of a bounded type"),
not "compile-time-evaluated code"; they are the automatic and manual faces of the same explicit
measure described in §6.9.

**The four strategies only propose candidate measures; there is only one set of acceptance
obligations.** Regardless of the source of a candidate, the obligations are always the same: when
the loop condition holds, the measure is nonnegative, and on **every path in the loop body that
reaches the back edge**, the measure strictly decreases (paths are enumerated by branches in the
body, with the guard taken from the branch condition on that path). When an assignment occurs in a
conditional branch, only paths that pass through that branch obtain the decrease from that
assignment; paths that do not pass through it must satisfy the decrease through another basis of the
same measure, and no path may be omitted. Thus, "decreases on every execution" in strategies 3 and 4
means that every path decreases, not merely that "the assignment appears somewhere in the loop
body":

```yaoxiang
while i > 0 {
    if c { i = i - 1 }   # on the path where c is false, i does not change: any measure that looks only at i does not decrease
}
```

The example has no provable measure (the loop does not terminate when `c` is always false), so both
automatic exploration and an explicit measure can only end with "termination cannot be proved."

> **Measure exploration is exploration, not inference.** Exploration only enumerates templates
> (linear rank, violation count, bounded patterns, multiplicative scaling) and does not guarantee
> that a solution exists—general measure inference is generally undecidable (it reduces to the
> halting problem). Cases outside the templates must therefore be supported by an explicit measure
> supplied by the programmer (§6.9); otherwise compilation fails.

#### 6.2 Strategy 1: Automatic Synthesis of Linear Rank Functions

When a variable has a linear-bound annotation, the producer enumerates candidate linear measures and
produces candidate certificates for the decrease obligations, which `Kernel::check` verifies.

```
输入：
  变量 v₁: UpTo(u₁), v₂: UpTo(u₂), ...（有上下界的变量）
  循环条件 cond
  循环体中的赋值集合

算法：
  1. 从类型标注提取每个变量的界：[low_i, high_i]
  2. 枚举候选度量：v_i, u_i - v_i, v_i - v_j, 等线性组合
  3. 对每个候选度量 m：
     - 产出 m ≥ 0 的候选证书（从类型界推导）→ check
     - 对循环体的每条执行路径，产出 m' < m 的候选证书 → check
  4. 找到符合条件的线性组合 → 终止得证
```

Coverage: loops in which any variable is assigned a linear expression (`v = a·v + b`) and has a
bounded type annotation. This includes `i += const`, `i -= const`, and interval contraction in
binary search:

```yaoxiang
# 二分查找：low = mid + 1 或 high = mid
# 度量 high - low 在两条路径上都严格递减
binary_search: (arr: Sorted(Int, arr), key: Int) -> Option(Int) = {
    mut low: UpTo(arr.len) = 0
    mut high: UpTo(arr.len) = arr.len
    while low < high {
        let mid = (low + high) / 2
        if arr.data[mid] < key { low = mid + 1 }
        else if arr.data[mid] > key { high = mid }
        else { return Some(mid) }
    }
    return None
}
```

#### 6.3 Strategy 2: Predicate Violation Count—Automatically Extracting a Measure from the Target Type <span style="color:orange">【Experimental Strategy】</span>

> ⚠️ **Current status: experimental strategy; whether to include it will be decided during Stage 3
> implementation according to practical feasibility.** This strategy is effective for adjacent swap
> operations (bubble sort, insertion sort), but cannot automatically prove non-adjacent operations
> (quick-sort partition, heap-sort sift-down). See the table below for the coverage boundary. If
> Stage 3 validation shows that it is infeasible, the strategy will be removed or downgraded to
> future work.

Core insight: **the specifications written by the user are material for compiler reasoning.** The
compiler need not have a built-in definition of "what sorting means"—it reads the definition of
`Sorted` and automatically extracts a measure from it.

```
输入：
  目标类型：Sorted(arr) = { forall i in range: cond(i, arr) }
  循环体操作：相邻元素交换

算法：
  1. 解析谓词定义：forall i in range: cond(i, arr)
  2. 自动生成度量：violation_count = |{ i | ¬cond(i, arr) }|
  3. 分析操作对度量的影响：
     - 相邻交换 arr[j], arr[j+1] = arr[j+1], arr[j]
     - 只影响索引 j-1, j, j+1 三对
     - 如果 arr[j] > arr[j+1]（违反谓词），交换后这对满足谓词
     - violation_count 至少减 1
  4. 上界：n·(n-1)/2（最大相邻逆序数），下界：0
  → 终止得证
```

**Current coverage**:

| Algorithm      | Operation pattern  | Provable by Strategy 2? | Reason                                                 |
| -------------- | ------------------ | :---------------------: | ------------------------------------------------------ |
| Bubble sort    | Adjacent swaps     |           ✅            | violation_count strictly decreases on each swap        |
| Insertion sort | Adjacent moves     |           ✅            | Each shift eliminates one violating pair               |
| Selection sort | Non-adjacent swaps |           ❌            | A single swap may increase violation_count             |
| Quick sort     | partition          |           ❌            | Non-adjacent swaps do not guarantee monotonic decrease |
| Heap sort      | sift-down          |           ❌            | Tree operations are not monotonic in violation_count   |

**Complementary strategies**: for quick sort, contraction of the `low < high` interval can be
covered by Strategy 1 (linear rank functions)—the outer partition recursion halves the interval each
time. Strategies 1 and 2 provide complementary coverage, and most practical algorithms can be proved
by one of them. Generalizing Strategy 2 to non-adjacent and tree-shaped operations remains an open
problem.

```yaoxiang
sort: (arr: Array(Int)) -> (result: Sorted(result)) = {
    mut i: UpTo(arr.len) = 0
    while i < arr.len - 1 {
        mut j: UpTo(arr.len - i - 1) = 0
        while j < arr.len - i - 1 {
            if arr.data[j] > arr.data[j+1] {
                arr.data[j], arr.data[j+1] = arr.data[j+1], arr.data[j]
            }
            j += 1
        }
        i += 1
    }
    return arr
}
```

#### 6.4 Strategy 4: Bounded Increment/Decrement Patterns

`v += const` (a positive constant), with the variable carrying an upper-bound type annotation → the
measure `upper_bound - v` decreases by `const` on each iteration, with lower bound 0. This is a
degenerate case of Strategy 1, which the compiler handles first as a fast path.

A prerequisite is that the assignment executes on every path in the loop body that reaches the back
edge (see the acceptance obligations in "6.1 Design Principles"). A `v += const` placed in a
conditional branch does not qualify for this strategy.

#### 6.5 Strategy 4: Multiplicative Scaling Measure Templates

`v *= const` (`const > 1`), with the variable carrying upper- and lower-bound type annotations. The
compiler includes the logarithmic measure template `ceil(log_const(upper/v))`, which decreases by 1
each time the value is multiplied by `const`.

This likewise requires the multiplication to execute on every path in the loop body that reaches the
back edge.

```yaoxiang
mut i: Positive(i) = 1
while i < n {
    # The compiler automatically derives the measure ceil(log₂(n/i)); multiplying by 2 decreases the measure by 1
    i *= 2
}
```

#### 6.6 Separation of Termination and Correctness

Termination proof and correctness proof are independent:

- **Termination**: the four strategies above automatically prove that the loop exits in finitely
  many steps; when exploration fails, the programmer supplies a measure in the type position (§6.9)
- **Correctness**: whether the loop body makes progress toward the target type is checked by the
  compile-time proof pipeline through verification conditions

When both pass, compilation succeeds. If termination is proved but correctness fails → compile
error + counterexample. If correctness is proved but termination cannot be proved → compile error
identifying the variable or operation that cannot be analyzed. If both fail → compile error
reporting the two failure causes separately.

#### 6.7 Termination Checking for Recursive Functions

For recursive functions with refined signatures, the compiler checks that the parameters decrease at
every recursive call site:

```yaoxiang
gcd: (a: NonNegative(a), b: NonNegative(b)) -> Int = {
    if b == 0 { return a }
    return gcd(b, a % b)  // the compiler explores: the well-founded-order measure of (b, a % b) decreases → termination
}
```

Parameter decrease is the strongest automatic path (structural recursion). When exploration fails,
the programmer explicitly supplies a measure in the type position (§6.9).

#### 6.8 Hard Boundaries

For `i = f(i)`, where `f` is not invertible, does not form a closed set, and preserves no
monotonicity, automatic termination proof is mathematically impossible. Compilation fails:

> This loop cannot automatically prove termination. The loop variable depends on the unanalyzable
> function `f`. Use an iteration pattern that the compiler can analyze, or bind a name to the loop
> and provide a measure in the type position (§6.9).

Static proof failure is an expected capability boundary. Code that cannot be statically proved safe
must not compile. Even when an explicit measure is supplied, it must provide a certificate verified
by `Kernel::check` for both decrease and well-foundedness—an incorrect measure is rejected with a
counterexample; a human can fail to prove something, but cannot prove something false.

#### 6.9 Explicit Measures: `Terminates`

When automatic exploration cannot find a measure, the programmer writes the measure in the **type
position**—through the same mechanism as `Positive(b)` and `IsMax(T, arr, result)` (a predicate
application), with no new syntax:

```yaoxiang
// Measure: an ordinary function that is unit-testable, reusable, and absent from runtime
gcd_measure: (a: Int, b: Int) -> Int = { b }

// The termination component grows in the function's own type position
gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}

// Loop: the binding name is the anchor, and the measure obtains the value in scope by name
loop: (n: Int) -> Int = {
    mut i = 0
    acc: Terminates(n - i) = while i < n {
        i = i + 1
        i
    }
    return acc
}
```

The rationale for the loop form is that `Terminates(m)` refines the value type of the loop body's
tail expression, and the binding name `acc` provides the anchor—the loop can therefore be referred
to, eliminating the "an anonymous construct has no referent" corner case.

> **The tail must produce a value**: the loop's value = the value of the loop body block (§2.9), and
> the block's value = its tail expression. If the tail is an assignment statement (such as
> `{ i = i + 1 }`), the block value is `Void`, so `return acc` returns `Void` from `-> Int`, and the
> types do not agree. The example therefore explicitly writes `i` as its tail. This does not change
> the measure's semantics—the measure `n - i` is a **state expression**, independent of the loop's
> value type.

**`Terminates` is a built-in predicate**, at the same level as the core primitives `Int` and
`Never`. It is the only predicate for which the **compiler writes the function body**—its assertion
("the measure strictly decreases at every recursive call site / loop back edge") is embedded in the
computational structure. User-written predicates cannot refer to the function body or loop body, so
this cannot be expressed using the predicate-definition syntax in the "Syntax" section. The built-in
surface converges on this single name.

**Arity**. `Terminates(FnType, m)` and `Terminates(m)` are two arities of the same predicate, not
two different constructs:

| Form                    | Anchor                         | Use                                                           |
| ----------------------- | ------------------------------ | ------------------------------------------------------------- |
| `Terminates(m)`         | Name of the containing binding | Self-recursive functions and loops—the default form           |
| `Terminates(FnType, m)` | Explicit function type         | Cases such as mutual recursion where the anchor is not unique |

The two are essentially identical: a termination obligation always falls on "the computation
annotated in the type position of the refinement."

**The measure does not constrain the return type.** A measure may be an expression of any type (it
need not be a natural number); strict decrease is determined by the well-founded order available on
that type. Whether the measure is well-founded—for example, whether an `Int` measure is `>= 0`—is an
**independent obligation**, just like the decrease obligation, with the producer producing a
candidate certificate and `Kernel::check` verifying it. **Both obligations must be `Proved`**: if
either is disproved, compilation fails with a counterexample; if either cannot be proved,
compilation fails with a diagnostic that indicates the direction to check (whether the measure has a
valid lower bound and whether recursive parameters actually move in that direction). If a measure is
written but its well-foundedness cannot be proved, "termination" is merely an unproved assertion and
must be reported as `Unproven` according to §12.2; it must not be silently accepted. On platforms
where the solver is unavailable, an undecided obligation is likewise treated as unproved.

**Relationship to automatic exploration**: an explicit measure is input to the producer after
exploration fails; it does not open a separate pipeline. Once the measure is supplied, the producer
still produces a candidate certificate and hands it to the same `Kernel::check` to verify decrease
and well-foundedness; if they do not hold, compilation fails with a counterexample.

The shared implementation mechanisms for obligation generation, decision pipeline, diagnostic
direction, and mutual-recursion measures (SCC) are described in
[RFC-027a: Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md).

### 8. Certificate Producers: SMT / Tactics / Proof Search Are All Untrusted

SMT solvers, tactic scripts, and proof-search procedures all play the same role in this design:
**certificate producers**. They are untrusted: the compiler does not treat their return values as
proofs, but only as hints for "finding a candidate certificate." The only trusted component is
`Kernel::check(Γ, proof, proposition, signature)` (§4).

#### 8.1 Trust Model

- **The kernel is the verifier**: `check` replays the steps of `proof` according to
  `signature.rules` (§4.2) and verifies that every `GammaVar` matches an entry Γ. It does not invoke
  a solver, parse `unsat`, or read producer logs.
- **The producer is the searcher**: given Γ, `proposition`, and `signature`, the producer makes a
  best effort to deliver a core proof term or `Certificate`. Whatever it returns or claims does not
  constitute `Proved`.
- **Forbidden: `Unsat ⇒ Proved`**: `unsat` says at most that "under the producer's own translation
  and theory, no negative model was found." It does not constitute a proof and does not guarantee
  that the steps of `proof` exist. Mapping `unsat` directly to `Proved` outsources the trust root to
  the solver, directly conflicting with the pure-function kernel in §4. **This RFC explicitly
  forbids that mapping.**
- **`sat` is not sufficient for `Disproved` either**: `sat + model` is only a candidate
  counterexample supplied by the producer; it must become a falsification certificate that
  `Kernel::check` can decide (replayed according to the signature's falsification rules, or computed
  by a direct kernel rule showing that "the two sides differ after normalization"; see §12.1) before
  it can yield `Disproved(model)`. A model not confirmed by the kernel returns `Unproven`.
  Translation distortion—for example, fidelity issues for integer literals in issue #561—can cause
  `sat` to carry a spurious model; trusting it blindly would falsely reject valid programs.
- **`unknown` / timeout / exhausted budget ⇒ `Unproven`**: the diagnostic includes the unresolved
  proposition, reason, and suggestion for explicit evidence (§8.3); it must not be downgraded to an
  internal compiler error (E8001).

#### 8.2 Data Flow from Producer to Kernel

```text
Γ + proposition + signature
        │
        ▼
┌───────────────────────────────────────────────┐
│ certificate producer（不可信）                  │
│  · 内核直判规则（结构等价、βδι、defeq）         │
│  · Γ 等式事实 / q 擦除读数（011c §5.6）        │
│  · axiom library / proof library 条目           │
│  · 证明函数（core proof term，§4.3）            │
│  · SMT-LIB 2.6 / Z3 / CVC5                     │
│  · tactics / proof search                       │
└───────────────────────────────────────────────┘
        │  候选 proof term / Certificate（steps 可能为空 / 只带 ProducerHint）
        ▼
Kernel::check(Γ, proof, proposition, signature)
        │
        ├── steps 齐备且逐步合法、结论同一 → Proved(checked)
        ├── 证伪证书经 check 确认（或内核直判）→ Disproved(model)
        └── 证书缺步 / 规则未登记 / 哈希不符 → Unproven（补证据提示）
```

Producers may run in parallel, may cache, and may switch backends; none of these freedoms changes
the single requirement to deliver a replayable certificate. SMT-LIB 2.6 remains the translation
target (an ISO standard supported natively by Z3 / CVC5 / MathSAT / Yices), with Z3 as the default
backend and CVC5 as an alternative switchable at compile time—**SMT-LIB is an input format for
producers, not a trust boundary**. There is no "generic solver abstraction layer" and no "generic
producer abstraction layer": the producer's output contract is "deliver a core proof term or
`Certificate`."

#### 8.3 From `unsat` to a Valid Certificate: Translation Rule Registration

For `unsat` to become useful, the producer's theory must first be folded into rules registered in
`signature`. For example, the linear-arithmetic fragment registers a set of `linarith` rules in the
`manifest` of some `kind=Axiom` library in `libraries` (including their applicable sorts and premise
shapes); an SMT-LIB `unsat` result is expanded by a **proof-producing adapter** into a sequence of
`ProofStep`s for those rules and then handed to `check`. The adapter is itself an untrusted
producer: its steps are still replayed one by one. The proof format (Alethe or a proprietary step
format) is decided in the implementation round; the kernel recognizes only rules registered in the
signature.

This requirement transforms "trust Z3's unsat" into "trust that the `linarith` rules are registered
in the signature and that the certificate is step-by-step checkable." Translation bugs are no longer
papered over by the hope that "other tests will expose them"—if the adapter produces missing steps
or uses the wrong rule, `check` immediately yields `Unproven`. An `unsat` result from an
unregistered theory must never enter the `Proved` path.

**Translation fidelity is a prerequisite obligation of the producer.** The SMT-LIB encoding of each
operator must have the same semantics as the language's evaluation semantics for all inputs. Rule
registration and certificate replay guarantee only that "the rules are used correctly"; they cannot
guarantee that "the proposition was translated correctly." Example: for the predicate
`{ a >= a / 2 }`, the path condition on `a` is `-1 <= a <= 0`. In the language, `-1 / 2 = 0`, and
`-1 >= 0` is false; SMT-LIB's integer `div` is Euclidean division, so `-1 div 2 = -1`, and
`-1 >= -1` is true—the "holds" result obtained from the SMT encoding is false under the language's
semantics. Therefore, each operator's encoding is pinned by dual testing: the same batch of inputs
must produce identical results under compile-time evaluation and SMT evaluation. An operator whose
semantics differ from its SMT-LIB counterpart must either be explicitly rewritten within a
registered rule fragment or be listed as untranslatable—obligations containing that operator return
`Unproven` and must not be approximated with a "nearby SMT-LIB operator." The semantics of integer
`/` and `%` for negative operands are specified by SPEC; until SPEC specifies them, they are
untranslatable operators.

Before the proof-producing adapter is implemented, **conservative degradation** is permitted: the
arithmetic fragment uses direct kernel rules (structural equivalence, constant folding,
βδι-reduction) and registered proof-library entries; a producer's `unsat` is attached only as a
`ProducerHint` to the candidate proof and does not independently trigger `Proved`. Any missing
certificate yields `Unproven`; the degradation scope, duration, and user-visible diagnostics must be
clearly documented, and class-D behavioral changes require adjudication.

#### 8.4 Budgets (The Producer's, Not the Kernel's)

Budgets constrain producer search, not the correctness of `check`—`check` is deterministic replay,
and its step count is determined by the certificate length.

| Budget dimension               | Default    | Description                                                          |
| ------------------------------ | ---------- | -------------------------------------------------------------------- |
| Search steps                   | 10,000     | Maximum producer solve/search steps; exceeding it returns `Unproven` |
| Time                           | 100ms      | Maximum search time per obligation                                   |
| Quantifier instantiation depth | 3          | Maximum depth of nested quantifiers translated by the producer       |
| Certificate replay steps       | Hard limit | Maximum `steps.len()` for `check`; exceeding it ⇒ `Unproven`         |

Exceeding the budget returns `Unproven`, a compile error + predicate location + a one-line budget
summary (§12.3). There is no degradation, no runtime check, and no silent pass. Dependent-type
pre-reduction (`factorial(5) → 120`, `append([1,2],[3]) → [1,2,3]`) uses direct kernel rules and
does not consume producer budget.

Producer search budgets and the kernel's replay-step limit are independent: the kernel
deterministically replays according to certificate length and does not scale with the producer
budget; exceeding the replay-step limit likewise returns `Unproven`.

#### 8.5 Relationship to the Three-Valued Result, Γ, and Erased `q` Readings

Constant-equality facts in `Γ` (§12) are Γ facts available to producers; `q` is an erased/ownership
reading (011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings is retired, while
the `n: N` pin remains; `q=0` evidence is no longer an independent source of `EvidenceRef`. Section
3.5's statement that "path conditions are background knowledge" is refined here to mean that "path
conditions form the local Γ context of the `signature` and are passed to `check` through the entry
Γ"; certificates do not carry a `context` field.

#### 8.6 wasm and Backend Differences

When Z3 is unavailable under wasm (the SMT code is excluded by `cfg(not(target_arch = "wasm32"))`),
the producer has one fewer search path and degrades to `Unproven` (conservatively accepting less).
This is unrelated to "whether the signature matches": under the same `signature`, native has one
more producer candidate, wasm has one fewer, and the behavior of `Kernel::check` is exactly the
same. The existing native/wasm difference table (§Open Questions) is now interpreted in terms of
"producer availability," not "decision precision."

Programmers do not need to know that SMT exists. The mental model is: **if the compiler can verify
the proof under the current signature, it passes; otherwise, it reports Unproven and suggests
supplying evidence—if the automatic producer cannot find one, write a proof function (a first-class
form of explicit evidence) and let the kernel inspect it.**

#### 8.7 Acceptance Tests

R-22's four groups of acceptance tests:

- **Adversarial testing**: forged Γ assumptions, forged `GammaVar`, forged `unsat`, fake models,
  unregistered axioms, cross-signature reuse, unknown `space`, and incorrect proof-function types
- **Mutation testing**: deleting any check (Γ membership, signature hash, final conclusion,
  counterexample confirmation) must make the corresponding test fail
- **Regression**: old accepted programs + corpus differential testing; class-D changes regenerate
  the baseline in the same commit
- **Scope/diagnostics**: the three elements of `Unproven` (proposition/reason/location), verifiable
  `Disproved` counterexamples, and a one-line budget summary

Acceptance goals: zero false acceptances; permanently failing tests cover all the entry points
above; identical signatures and conclusions on native and wasm.

### 9. Composition of Compile-Time Predicates

Compile-time predicates are functions that return Type, and composition is naturally implemented
through function composition:

```yaoxiang
SortedNonEmpty: (T: Ord, arr: Array(T)) -> Type = {
    Sorted(T, arr) and NonEmpty(arr)
}
```

### 10. Code Examples

The `forall … in …` quantifier bodies and `{ s: Int; … }` bound-variable bodies in this section are
target forms that the current parser does not accept; see "Detailed Design → Syntax" for the current
status.

#### 9.1 Division Safety

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b

result = divide(10, 2)   # ✅ the compiler verifies Positive(2) = { 2 > 0 } → True
# result = divide(10, 0)  # ❌ the compiler verifies Positive(0) = { 0 > 0 } → False
```

#### 9.2 Array Access Safety

```yaoxiang
InBounds: (idx: Int, arr: Array(T)) -> Type = { 0 <= idx and idx < arr.len }

get: (arr: Array(T), idx: InBounds(idx, arr)) -> T = arr.data[idx]

arr = Array(Int)(1, 2, 3)
x = get(arr, 1)   # ✅ the compiler verifies InBounds(1, arr) = { 0 <= 1 and 1 < 3 } → True
# y = get(arr, 5)  # ❌ the compiler verifies InBounds(5, arr) = { 0 <= 5 and 5 < 3 } → False
```

#### 9.3 Sorting Correctness

```yaoxiang
Sorted: (T: Ord, arr: Array(T)) -> Type = {
    forall i in 0..arr.len-1: arr[i] <= arr[i+1]
}

sort: (T: Ord) -> ((arr: Array(T))) -> (result: Sorted(T, result)) = {
    result = arr.clone()
    # ... sorting algorithm implementation ...
    return result
}
```

#### 9.4 Loops: Compiler VC Generation

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0
    mut i: UpTo(arr.len) = 0
    while i < arr.len {
        s += arr[i]
        i += 1
    }
    return s
}
```

### 11. `dispatch` Routing Pipeline: Unified Routing Between Compile Time and Runtime

**Implementation status**: automatic dispatch (`dispatch`) is not implemented, and the current
compiler has no Runtime mode. Currently, all runtime free variables are handled in CompileTime
mode—if they cannot be proved, compilation fails (§3.4), and no runtime check is inserted. This
section, along with Runtime mode in "Runtime Representation" and "Backward Compatibility," is a
design goal rather than current behavior.

`assert` and `Assert` are two sides of the same refinement-type primitive. The dispatch pipeline
`dispatch` automatically chooses between compile-time proof and a runtime check according to
**whether the predicate's free variables are accessible at compile time**:

| Criterion                                                                                     | Mode            | Behavior                                                                                                                                                                         |
| --------------------------------------------------------------------------------------------- | --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| All free variables are known at compile time (generic parameters, compile-time constants)     | **CompileTime** | Enter the proof pipeline: producer supplies a candidate proof term/certificate → `Kernel::check` → Proved erased / Disproved compile error / Unproven explicit evidence required |
| Some free variables come from runtime (function parameters, external inputs, `mut` variables) | **Runtime**     | Insert a runtime check and inject refinement facts into the flow-sensitive assumption set Γ; runtime Bool checks do not enter certificates                                       |

**Key point**: "cannot determine" and "disproved" are two different outcomes. In CompileTime mode,
Unknown requires proof (there is no silent downgrade); in Runtime mode, the proposition has no truth
value at compile time—no prover, however strong, can prove that "the user might enter a negative
number," so a runtime check is the only sound choice. Runtime checks are value-layer behavior, do
not enter certificates, and do not replace kernel proof.

### 12. Flow-Sensitive Assumption Set Γ: Strongest Postcondition Propagation

The compiler maintains a flow-sensitive assumption set Γ that tracks the propositions known to hold
at each control-flow point.

**SP (strongest-postcondition) propagation**:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
y = x + 1           // Γ = {x > 0, y > 1}  ← SP propagation
```

**Kill set for `mut` variables**: after a `mut` variable is reassigned, every assumption involving
that variable is removed from Γ:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
mut x = x - 5       // Γ = {}  ← x > 0 is killed
```

This is a hard soundness requirement—once a variable's value changes, old assumptions are invalid.

**Branch confluence**: when IF/ELSE or match branches are merged, Γ takes the intersection of the
branches' assumptions. Only propositions that hold on every path are carried out of the branch.

**Equality bridge (Γ equality facts)**: constant-equality facts in Γ are background knowledge for
elaboration and type equality. In `if y == 42 { f(y)(y) }`, Γ records `y == 42` within the guard
branch, and the call is checked along the existing path for `f(42)`; the verification condition
`{y == 42} ⇒ {y ≡ 42}` uses the existing entailment decision procedure. `q` is an erased/ownership
reading (011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings is retired, while
the `n: N` pin remains; Γ facts are passed to the kernel through the entry Γ, and certificates do
not carry `context`.

#### 12.1 Definition of Equality (`defeq`)

This section was added by RFC-039: the equality bridge above supplies Γ equality facts; `q` follows
011c §5.6. This section completes the definition of equality itself, the place where Unproven
appears for type equality, and the diagnostic shape.

Equality is the sole equivalence relation on types. It is defined by one rule: the two sides are
**identical** after each is normalized.

- **Normalization** consists of three kinds of reduction: δ unfolds type aliases and definitions; β
  reduces type families and dependent-type applications; ι normalizes literal types—the identity of
  a literal type is determined solely by its value, and source spelling is irrelevant (`03` and `3`
  are the same type).
- **Identity** is fully structural: type constructors have the same name, and actual arguments are
  individually identical. Equality does not read cache keys, rendered text, or perform any reasoning
  about refinement predicates.
- **Subtyping is an independent relation**: `A <: B` is decided by the subtyping rules; the fact
  that `A <: B` and `B <: A` both hold does not define equality. Bidirectional subtyping would mix
  covariance and interface duck-typing rules into equivalence, allowing "assignability" and
  "equivalence" to contaminate each other.
- **Different predicates on `Refined` ⇒ Unproven**: when the base types are identical but the
  predicates differ, the compiler returns Unproven rather than Disproved. Predicate equivalence
  belongs to the assumption-set Γ layer (the equality bridge above and the subsequent Γ equality
  rules); until that layer is implemented, the compiler can only say "cannot determine this."

The failure surface of equality is consistent with the three-valued algebra in §4.1: both sides
normalize successfully and are identical ⇒ `Proved`; both sides normalize successfully but differ ⇒
`Disproved`; if either side fails to normalize ⇒ `Unproven` (budget exhausted or capability
boundary). **Reduction failure does not produce `Disproved`**—inability to compute does not mean
inequality.

Equality is a pure decision procedure: it **does not bind** type variables, and success immediately
accepts without leaving an instantiation. Decision points (assignments, actual arguments, return
sites) use unification first; after unification fails, equality may be used, but any partial
bindings produced by the unification attempt must first be rolled back. Without rollback, an attempt
judged unequal leaves bindings that pollute subsequent inference.

#### 12.2 Unproven ≠ False: Where Type Equality Lands

The three-valued algebra in §4.1 applies to every obligation point, and type equality is one of
them. This section grounds "Unproven ≠ False" at this layer.

- When an obligation point returns `Unproven`, the compiler **must** report a compile error and must
  not admit the program. The diagnostic must suggest supplying evidence: in the refinement domain,
  write a proof function or reference a proof-library entry (§4.3); in the equality domain, provide
  a normalizable form; changing the signature / adding a bridging axiom follows the three
  cross-signature paths in §4.1.
- `Unproven` and `Disproved` must be distinguishable: `Disproved` carries a counterexample (a
  concrete assignment or the two unequal sides), while `Unproven` carries an unresolved proposition
  and its reason. Rendering `Unproven` as "does not hold" is an incorrect report.
- `Unproven` **must not** be downgraded to an internal compiler error (E8001). E8001 represents only
  a consistency failure in the compiler itself; budget exhaustion and capability boundaries are
  limits of the compiler's reasoning ability and belong to user-domain diagnostics (RFC-013 "Message
  Quality Specification" §5).
- `Unproven` **must not** be silently accepted. When a decision point ends in failure, the user's
  diagnostic may come only from the existing failure path; no second diagnostic is added, and the
  program is not accepted merely because the result could not be determined.

#### 12.3 Diagnostic Shape

The diagnostic for `Unproven` must carry all three of the following; if any is missing, it is
incomplete:

- **Unresolved proposition**: renderable proposition text (refinement constraints, the two sides of
  an equality, or a termination measure)
- **Reason**: capability boundary (beyond the kernel's inference rules), budget exhaustion, or an
  unbound symbol name—one of these
- **Location**: source location. If a decision point genuinely has no location, use the default
  location and state the reason in an implementation comment

Budget details are presented as a **one-line summary** (for example, "Budget 10000 steps, 10000
steps used"). The complete step count, solver-internal trace, and failure shape belong in verbose
output or logs, not in default output.

This section formally relaxes §4.1's "Unproven → compile error + unresolved proposition +
budget-consumption report": the substance is unchanged—the user must still distinguish "cannot
compute" from "does not hold"; only the granularity of the "budget-consumption report" is relaxed.
The reason is that the full step count has no actionable value for the user (the user cannot use it
to modify the program) and drifts with implementation details; limiting it to a one-line summary
improves diagnostic stability and readability, with distinguishability guaranteed by the "Reason"
field.

The `Unproven` "suggestion for explicit evidence" belongs to the diagnostic's **Reason** field: a
capability boundary explains that the current `signature.rules` are insufficient, budget exhaustion
includes a one-line summary, and an unbound symbol name identifies the name for which evidence is
needed. The division of labor between general `Unproven` and refinement-specific codes is described
in RFC-013's draft code table (E4023 / E2031).

### 13. Erasure Model: Proofs/Certificates Retained at Compile Time and Erased at Runtime

Four kinds of "erasure" must be distinguished because they apply to different objects:

| Object                                                                        | Compile-time                                                                                                           | Runtime                                                                                          | Basis                 |
| ----------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | --------------------- |
| `ProofTerm` / `Certificate` (a proof verified by `Kernel::check`)             | Retained: `Proved(checked)` enters the compile-time cache for incremental reuse and Σ construction-obligation checking | Completely erased: no runtime code is generated and no data slot is occupied                     | §4.1, §4.2            |
| `q=0` compile-time value parameters / `n: N` pins / Σ witness fields          | Compile-time values/erased readings exist; Σ witnesses exist as evidence obligations (§14)                             | Occupy no slots; `CreateStruct` contains only data fields; value-level `b.w` is rejected (E1114) | 011c §5.6, I4/I6, §14 |
| `TypeLevel` type-level terms / indices                                        | Exist as type/index information                                                                                        | Completely erased; do not enter the runtime layout                                               | 011c §5.7             |
| Bool checks inserted by dispatch in Runtime mode (design goal, unimplemented) | Are value-layer checks and do not constitute a witness/certificate                                                     | Retained and executed at the value layer                                                         | §11                   |

**Proofs/certificates are compile-time objects.** After `check` succeeds, `Proved(checked)` lives
only at compile time: it pins "this obligation has been verified under `signature.hash`," and its
cache key contains `signature_hash + proposition + proof`, so changing the signature invalidates it
(§4.1). The runtime neither needs nor may carry proofs—type-level proofs are erased, and `q=0`
slots, `n: N` pins, TypeLevel terms, and Σ witnesses likewise occupy no runtime layout (quantifier
reading I4 "complete erasure," I6 "witness erasure ≠ runtime check").

**Runtime checks are unrelated to proofs.** When §11 routes to Runtime mode, what is inserted is a
value-layer Bool check that inspects runtime values; it is value-layer behavior and does not enter
certificates. Retaining it does not violate "proofs are erased at runtime"; the two apply to
different objects and neither replaces the other: witness erasure, proof erasure, and check
retention.

**Consistency with the unified term world**: propositions, proof/certificate, `q=0` terms, TypeLevel
terms, and Σ witnesses are all part of the same compile-time term system; erasure is uniformly
defined by the single rule "compile-time terms do not enter the runtime layout," with no separate
rule. See §14 for how Σ record fields become evidence obligations, how constructors produce proofs,
and how `b.w` is used at the type level. `Proved(checked)` is cached by
`signature_hash + proposition + proof`, and changing the signature invalidates it.

### 14. Dependent Record Σ: Evidence Fields, Construction, and Type-Level Use

A Σ dependent record is a **record type** in the unified term world: later fields may refer to the
names of earlier fields. The record described here is one source of obligations for the §4 proof
kernel—constructors must provide a proof/certificate verified by
`Kernel::check(Γ, proof, proposition, signature)` for every evidence field; proofs are retained at
compile time and erased at runtime according to §13.

This section defines the complete semantics: field-location rules (§14.1), construction and layout
(§14.2), generics (§14.3), cross-module export (§14.4), type-level use (§14.5), and immutability and
diagnostics (§14.6). Generics, cross-module behavior, and type-level use are defined here and are
not deferred to later work.

#### 14.1 Field-Location Rules: The `space` Template Criterion

Let the fields of record declaration `R` be `f₀, f₁, …, fₙ₋₁` in source order, with field `fᵢ`
having type `Tᵢ`. Classification has three steps: **first determine `space` (Data / Proof /
TypeLevel), then determine actual-argument location (prior / self / forward), and finally determine
the field category**. It does not infer across fields or guess from field names:

**First step (the `space` template criterion—the sole criterion).** Normalize `Tᵢ`, then take the
value obtained by instantiating the `SortDecl.space` template (§4.1):

- `space = Proof` (`Tᵢ` reduces to a proposition / refinement type / `Assert` / `Terminates` /
  result of a proof family) ⇒ enter evidence classification
- `space = Data` (`Tᵢ` is `Int`, `Array`, `Vec`, an ordinary record, or a **data type-family
  application**) ⇒ **data field**, regardless of how many prior fields it refers to
- `space = TypeLevel` (type-level record/term or index) ⇒ **compile-time field**, used at the type
  level and erased at runtime; it does not enter the evidence-location rules
- If `space` cannot be resolved ⇒ report an error at declaration time; the kernel and field
  classifier read only the resolved three-valued result

`Array(Int, n)` has an `n` that refers to a prior data field and changes only the "length of the
data slot"; it does not generate proof. Classifying it as a witness would erase the buffer from the
runtime layout—the misclassification this section is intended to eliminate. `space` is computed from
the templates in `signature.sorts` / library manifests, and `Kernel::check` and field classification
read the same registration; `And(P,Q)`, `ExistsI`, and `Acc` follow the singleton-elimination
criterion in 011c §5.7.

**Second step (location criterion).** This applies only to `space = Proof` and `Tᵢ = P(a₀,…,aₖ)`,
and is divided into three cases according to the location referenced by the actual arguments:

- If all actual arguments are **strictly prior data fields** `fₕ (h < i)`, **compile-time
  constants**, **compile-time value parameters** (RFC-011 §4.1 / SPEC §4.3 q=0 parameters such as
  `Rows` and `Cols` for `Matrix`), or **type parameters**, then the third step classifies the field
  as evidence. A compile-time value parameter takes a concrete constant value after instantiation
  and is counted as a compile-time constant (exactly as in SPEC §8.3.1); an uninstantiated open term
  is left to be judged `Unproven` at the construction site (§14.3)
- If an actual argument **is `fᵢ` itself** (a self-referential refinement such as `v: Pos(v)`), the
  third step classifies it as a **data field (admission)**: the field carries the value, and the
  `Refined` constraint checks only its own value rather than proving facts elsewhere
- **Forward references** to later fields `fₕ (h > i)`, **references to another evidence field**, or
  **using `fᵢ` itself as an evidence actual argument while mixing it with other fields** (SelfMixed:
  `P(fᵢ, fₕ)`; pure self-reference `P(fᵢ)` is the admission case above, and the two are not
  confused) ⇒ reject at declaration time. A `P` whose kind is a data family is a separate category,
  judged in §14.3 at declaration/instantiation

**Third step (category criterion).** `space=Data` ⇒ data field; `space=Proof` + prior actual
arguments (including compile-time value parameters / compile-time constants / type parameters) ⇒
evidence; `space=Proof` + self-reference ⇒ data field (admission); `space=TypeLevel` ⇒ compile-time
field (type-level, erased).

| #   | Shape                                                                                                                                                                                                                                                    | Classification                                                        | Quantity               | Runtime layout                                                                                                                   |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof`, and all actual arguments are strictly prior data fields / compile-time constants / compile-time value parameters / type parameters (positive example `w: Pos(v)`)                                                                         | **Evidence / witness field**                                          | `Some(Quantity::Zero)` | Occupies no slot, does not enter `CreateStruct`, and `base` does not enter the runtime layout                                    |
| 2   | `space=Data`: ordinary value types (`n: Int`), data type-family applications (positive example `data: Array(Int, n)`), and ordinary records                                                                                                              | **Data field**                                                        | `None`                 | Occupies a data slot and enters `CreateStruct`                                                                                   |
| 3   | `space=Proof`, but an actual argument is `fᵢ` itself (self-referential refinement `v: Pos(v)`)                                                                                                                                                           | **Data field (admission)**                                            | `None`                 | Occupies a data slot; the `Refined` constraint is checked at the construction site under the existing obligations in §3.1 / §3.3 |
| 4   | `space=Proof`, but there is a **forward reference** to a later field `fₕ (h > i)`, a **reference to another evidence field**, or **use of `fᵢ` itself as an evidence actual argument mixed with other fields** (SelfMixed; pure self-reference is row 3) | **Illegal**: rejected at declaration time, with no silent degradation | —                      | Produces no field                                                                                                                |
| 5   | `space=TypeLevel` (type-level record/term or index)                                                                                                                                                                                                      | **Compile-time field (type-level)**                                   | `Some(Quantity::Zero)` | Occupies no slot and does not enter `CreateStruct`; does not enter the evidence-location rules                                   |

The five rows are not conflated: row 2 says that every "ordinary value type / data family" is a data
field; row 3 says that a "proposition family with **pure** self-reference" is an admission data
field; row 4 says that every "proposition family with an illegal location" is rejected at
declaration time; and row 5 covers type-level/index compile-time fields. **SelfMixed falls under row
4**: pure self-reference `P(fᵢ)` is the admission data field in row 3, whereas `P(fᵢ, fₕ)` treats
the field itself as an evidence actual argument mixed with another field and is rejected at
declaration time. The two are distinguished by whether the free-name set is exactly `{fᵢ}`. **There
is no path in which "a forward reference also counts as a data field"**—a forward reference occupies
neither a data slot nor `runtime_field_index`.

**A witness may depend only on strictly prior data fields.** The actual arguments of an evidence
field `fᵢ: P(fₕ,…)` must not refer to another evidence field, a later field, or `fᵢ` itself as an
evidence actual argument (pure self-reference is the admission data field in row 3 of §14.1, and
self-mixing is the declaration-time SelfMixed rejection in row 4); the kind criterion for `P` is
given in §14.3. This combination of "the `space` template + strict precedence + data fields only"
guarantees that, when construction reaches `fᵢ` in declaration order, all actual arguments already
have compile-time values, the proposition is closed, and it can be handed to `check`.

**Positive example (evidence) and negative example (data family):**

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }        // space=Proof

Box: Type = {                            // positive example: w is evidence
    v: Int,          // f0 data field
    w: Pos(v),       // f1 evidence: P=Pos is Proof, and the actual argument v is a strictly prior data field => q=0
    z: Int,          // f2 data field; runtime index = 1 (skipping w)
}

Buf: Type = {                            // negative example: data is still a data field
    n: Int,                 // f0 data field
    data: Array(Int, n),    // f1 data field: Array is a Data family, and n only determines the length; it does not generate proof
                            // runtime index = 1, occupies a slot, and enters CreateStruct
}

Admission: Type = {                      // self-referential refinement: data field, not evidence
    v: Pos(v),              // Proof family, but the actual argument is itself => admission (row 3 of the table)
}

// Compile-time value parameters as evidence actual arguments (RFC-011 §4.1 / SPEC §4.3, §8.3.1)
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    _assert_rows: Assert(Rows > 0),   // Rows is a compile-time value parameter (q=0) => evidence
    data: Array(Array(T, Cols), Rows), // Array is a Data family => data field
}
```

`Rows` and `Cols` in `Matrix` are compile-time value parameters (taking concrete constants after
instantiation). `Assert(Rows > 0)` has `space=Proof` and an actual argument that is a compile-time
value parameter, so `_assert_rows` is an evidence field; `data` refers to the same compile-time
value parameters, but `Array` has `space=Data`, so it remains a data field. The criterion in B.2 for
"compile-time value parameter" is therefore clear: inspect whether it is referenced in the type
position (the strength declaration in RFC-011 §4.1), and never guess from the field name.

**`base` does not enter the runtime layout**: `w` in `w: Pos(v)` is the proof of `Pos(v)` and does
not carry an Int value. Its `Refined.base` (`Int`) is merely type information for kernel
equality/normalization and must never receive a runtime slot. `StructType.fields` uses
`Vec<StructFieldInfo>{ name, ty, quantity, is_mut, has_default }` to represent this explicitly:
`quantity == Some(Quantity::Zero)` denotes a witness, and `None` denotes a data field; here `None`
means "data field," not "unresolved."

**Evidence fields must not have default values (source-level rule).** An evidence field has no
runtime value to supply, and the construction view in §14.2 has no actual-argument slot for it;
therefore, the `field: Type = expression` form must not appear on an evidence field, and
`StructFieldInfo.has_default` is always `false` for a witness. Giving an evidence field a default
value (`w: Pos(v) = expr`) is rejected at declaration time (DefaultOnEvidence); it is neither
silently treated as a data field with a default nor included in the constructor's default-value
filling. The default-value rules for data fields (optional at construction / required when no
default is provided) apply only to data fields; the corresponding provisions in SPEC §3.1.1 and
§8.3.1 use this rule as their basis.

Representation-layer interfaces: `ast::StructField.quantity`, `mono::StructFieldInfo.quantity`, and
`ir::TypeDeclField.quantity` have the same type; `mono::quantity_is_witness` /
`StructFieldInfo::is_witness` / `is_witness_bearing` are the sole decision procedures; and
`mono::runtime_field_index` is the **sole mapping point** from declaration order to runtime data
order (returning `None` for witnesses). Before classification, the `space` lookup reads the
templates in `signature.sorts` / `LibraryRef.manifest`, rather than consulting a second
classification table.

#### 14.2 Constructors: Data-Only at the Source Level, Evidence Automatically Synthesized at Compile Time

**The source-level constructor has only one form: `Box(v, z)` (data arguments in declaration
order).** Evidence fields **occupy no constructor-argument slots**—there is neither a form that
"passes a witness as a value" nor an "evidence argument slot"; `Box`'s arity counts only the data
fields `v` / `z`, not `w`. **Evidence does not come from constructor arguments; it comes from proof
obligations automatically generated at the construction site.** This distinguishes three views:

| View                                                                              | Form        | Arity                                                                         | Who produces the evidence                                                                                                                                                         |
| --------------------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source-level / compile-time construction view                                     | `Box(3, 5)` | **Compile-time arity = runtime arity = number of data fields (2 here: v, z)** | The construction site automatically generates a `FieldObligation`; the producer supplies a candidate `Certificate` → `Kernel::check`                                              |
| Runtime construction view (`translator::synthesize_constructor` / `CreateStruct`) | `Box(3, 5)` | runtime arity = 2                                                             | None: `CreateStruct.operands` contains only the data-field local slots `v=3, z=5` (the runtime index of `z` = 1, skipping `w`), and `local_count` counts data fields, with no `w` |

The automatic-synthesis path substitutes the compile-time values of strictly prior data fields into
`P` to obtain a closed proposition. The producer (§8: direct kernel rules / Γ evidence / proof
library / SMT search) supplies a candidate proof/certificate, and
`Kernel::check(Γ, proof, proposition, signature)` verifies it; `Proved(checked)` is retained at
compile time and erased at runtime according to §13.

**Default values serve only data fields.** Under the source-level rule in §14.1, evidence fields
must not have default values: the `optional` list generated by `bind_args_to_params` comes only from
the `has_default` values of **data fields**. Witness fields enter neither `param_names` nor
`optional`; default-value filling in `translator::synthesize_constructor` and default-field slicing
in `ir_gen` follow the non-witness field order, so no default-value expression or zero register is
generated for an evidence field. Omitting a data field in `Box(3, 5)` uses that data field's default
value or zero value; omitting an evidence field is not applicable because it has no argument slot to
omit.

**Explicit evidence is not a constructor argument; it is an independent declaration.** When the
automatic producer cannot supply a verifiable certificate (`Unproven`), the programmer supplies
explicit evidence according to §4.3—either by writing an **independent proof function** (whose
return type equals the proposition to be proved) or by registering a named proof in the
`proof library`, referenced as `EvidenceRef::ExplicitProof` / `LibraryProof` by `FieldObligation`.
The construction expression is not rewritten, no `Box(..., proof)` form is introduced, and no
default value is written for an evidence field (§14.1's DefaultOnEvidence is rejected at declaration
time). **Passing one additional evidence argument to a source-level constructor**
(`Box(3, 5, evidence)`) is **not allowed**: under the six binding rules for actual-argument binding,
the extra argument cannot be bound to any data-parameter slot, producing an E1010 / E1014-family
parameter error; it is not silently ignored.

`FieldObligation` must represent both "certificate not yet produced" and "verified certificate"
states. Therefore, the original `evidence: EvidenceRef` (which could refer only to explicit evidence
and could not hold a producer-synthesized `Certificate`) is split into two slots:

```text
FieldObligation {
    record         : TypeId,
    field          : FieldId,
    proposition    : Proposition,
    evidence_ref   : Option<EvidenceRef>,   // explicit evidence supplied by the programmer; None during automatic synthesis
    certificate_ref: Option<CertificateRef>,// certificate synthesized by the producer and checked; None before verification
    signature_hash : ContentHash,
}
CertificateRef { id: CertId, signature_hash: ContentHash }  // points to Proved(checked) in the compile-time cache from §13
```

The legal combinations of the two slots are: `(Some(ev), None)` = explicit evidence awaiting replay;
`(None, Some(cr))` = automatically synthesized and verified; `(None, None)` = awaiting producer
search; `(Some, Some)` is illegal (one obligation must not consume two proofs). After `check`
succeeds, `certificate_ref` is written, while `evidence_ref` is retained as provenance.

`FieldObligation` is generated during the refined walk in `checker/refinement.rs`; field binding
reuses `bind_args_to_params` (the six rules for actual-argument binding at a single point), and
classification reuses the sole unit `judge_refined_obligation`. **No value is supplied when proof
fails**: under §4.3, the programmer supplies explicit evidence or the result is `Unproven` (E2031 /
general E4023); there is no such thing as an incorrectly written witness value.

A self-referential refinement field (`v: Pos(v)`) is a data field: its `Refined` constraint is
judged at the construction site under the existing call-site obligations (§3.1 / §3.3). It is not an
evidence field, does not generate a `FieldObligation`, and does not change `runtime_field_index`.

#### 14.3 Generic Records: Proof-Family Parameter `P` (kind `T -> Proposition`)

A type is a "parameterized record + a **proof-family parameter**." The kind of `P` has the same
source as the `space` template criterion in §14.1: **the result sort must have `space=Proof`**,
meaning that `P` is a proof/type family (a family of propositions); the kind of a data family (data
type family) does not satisfy this criterion. `T -> Proposition` is kind notation (`Proposition` is
the sort alias for §4.1's `SortSpace::Proof`), and **it does not appear in a source-level type-name
position**: the `yaoxiang` block below uses the currently parseable form `P: (T: Type) -> Type`,
with the kind constraint decided at declaration and instantiation rather than written in parseable
code.

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

// Source-level form: P is a type-level function parameter; the kind constraint (result space=Proof) is explained in the prose
Cell: (T: Type, P: (T: Type) -> Type) -> Type = {
    v: T,            // data field
    w: P(v),         // evidence: P is a Proof family, and the actual argument v is a strictly prior data field
}
```

- **Kind criterion** (prose notation, not source-level syntax): in `P: T -> Proposition`,
  `Proposition` is the sort alias for `SortSpace::Proof` (§4.1); equivalently, the application
  result of `P` has `space=Proof`. The `space=Data` of `Array: (T: Type, N: Int) -> Type` means that
  passing it to `Cell` is a **kind mismatch, rejected at declaration time** (the parameter
  declaration's kind is `T -> Proposition`, so binding a data family is a type error, not a case
  where `w` "degenerates into a data field"; §14.1 row 2 applies only to fields that **directly**
  name a data type family). The multivariable form `(T, U) -> Proposition` is analogous, with all
  actual arguments placed on strictly prior data fields in declaration order.
- `P` and `T: Type` occupy compile-time parameter positions (q=0, RFC-011 §4.1). When
  `Cell(Int, Pos)` is instantiated, `P` is bound to the concrete predicate `Pos` (`space=Proof`),
  and the proposition of `w` becomes `Pos(v)`; the location rules are exactly those in §14.1.
  `Cell(Int, Array)` is rejected at declaration/instantiation because of the kind mismatch.
- `P` is not a value parameter and occupies no runtime slot. While `P` is unbound (before generic
  instantiation), the result sort of `w` remains `Proof` (the kind has been declared), but the
  proposition is open and the **construction site returns `Unproven`** (not a declaration-time
  rejection), with no silent acceptance and no degradation into a data field. After instantiation,
  classification runs again according to §14.1.
- Evidence classification for a generic record runs again according to §14.1 **after
  instantiation**: as `P` is substituted into `StructType`, the `quantity` of a field remains
  `Some(Zero)`; the Struct arm of `mono::substitute` and `types::solver` transmits the field's
  `quantity` and does not introduce a second classification procedure.
- The export of generic `Cell` carries the kind of `P` (`T -> Proposition` notation) and the
  field-obligation template in `TypeDefPayload` (§14.4); the correspondence between source-level
  `(T) -> Type` and kind notation is supplied by the criteria at declaration/instantiation.

#### 14.4 Cross-Module Export: `TypeDefPayload` Carries Proposition/Evidence Slots

When a record containing evidence fields is used across modules, its propositions and evidence slots
must be exported with the type definition, so that the importer does not "re-guess by field name."
The carrier is `frontend::module::TypeDefPayload`:

```text
TypeDefPayload {
    // …existing fields…
    type_params      : [TypeParam { name, kind }]        // includes P: T -> Proposition (§14.3)
    field_obligations: [FieldObligation]                 // see §14.2; [] for records without witnesses
    evidence_slots   : [EvidenceSlot {
        field          : FieldId,
        quantity       : Quantity,                       // always Zero
        proposition    : Proposition,                    // may contain prior FieldPath references
        evidence_ref   : Option<EvidenceRef>,            // explicit-evidence source; None during automatic synthesis
        certificate_ref: Option<CertificateRef>,         // verified-certificate reference; None before verification
        signature_hash : ContentHash,                    // invalidated according to the signature in §4.1
    }]
    libraries        : [LibraryRef]                      // libraries referenced by propositions/evidence; carried across modules on export
}
```

- Export surface: when `checker.rs` constructs `TypeDefPayload`, it fills one `EvidenceSlot` for
  every field whose `quantity == Some(Zero)`; `field_obligations` and `evidence_slots` have the same
  source and are not written separately.
- Import surface: after receiving an `EvidenceSlot`, the importer verifies it with **its own current
  `LogicSignature`**. If `signature_hash` does not match, §4.1's three cross-signature paths apply
  (translation term / bridging axiom / reproof), and the exporter's `Proved` must not be reused
  directly. Libraries referenced from `libraries` must appear in the importer's `libraries` list;
  otherwise the result is `Unproven`, with a prompt to register the library or write a bridge.
- Construction sites in multiple files/modules reuse the same `judge_refined_obligation`;
  cross-module use does not introduce a second decision entry point (RFC-039's prohibition on silent
  channels).

#### 14.5 Type-Level `b.w`: `ConstExpr::FieldPath` + Evidence Term

Witness fields **may only be used at the type level** (`b.w` is user-writable type-level syntax, as
discussed at the end of this section regarding the supersession of 4A); value-level reads are always
rejected:

- **Term representation**: `ConstExpr::FieldPath { base: Box<ConstExpr>, field: FieldId }` is a
  field-path term in the unified term world. `b.w` in a type position parses as
  `FieldPath(NamedVar("b"), "w")`; it denotes the **evidence term** corresponding to
  `EvidenceSlot.evidence_ref` (the proof term).
- **Evidence term**: `EvidenceTerm(FieldPath, EvidenceRef, signature_hash)` is one source of
  `EvidenceRef` for a `Certificate` (§4.2), corresponding to the explicit-evidence or
  verified-certificate slot among `FieldObligation.evidence_ref` / `certificate_ref` (§14.2). When
  `b.w` is used in another proposition (such as `Q(b.w)`), the producer uses `EvidenceTerm` as a
  premise of the candidate certificate, and `Kernel::check` replays it under the signature; it is
  not reused if `signature_hash` does not match.
- **Type-level uses**: `FieldPath` may appear as a predicate actual argument, a type-constructor
  actual argument, an evidence-term premise in another proposition, and in
  `TypeDefPayload.evidence_slots[i].proposition` (indexed per slot). Note that when `FieldPath`
  points to a witness, it is a **proof-term premise** and lies outside data-field actual
  arguments—the §14.1 constraint that "evidence-field actual arguments accept only strictly prior
  data fields" governs the data arguments of `P`; it does not prohibit using a prior evidence
  field's proof term as a premise of a new proposition (the latter is replayed through `check` via
  `EvidenceTerm`). `b.w` produces no runtime value and occupies no data slot.
- **Value-level rejection**: when `b.w` appears in a value expression (the `Struct` arm of
  `FieldAccess` and the `TypeRef→Struct` arm), report **E1114** (`witness_field_not_readable`).
  `FieldPath` is not a value term, and neither `Evaluator` nor IR generation produces a value for
  it.
- The exhaustive `match` on `ConstExpr` must handle `FieldPath` at its completion points
  (`const_eval::substitute`, `free_names`, `Display`, the `translate::` family, `proof_execution`,
  `fold_proof_call_arg`, etc.); an evaluator in an unsupported term language returns `Unproven` for
  `FieldPath` and must not silently treat it as `NamedVar`.

```text
// Design sketch: b.w in a type position parses as FieldPath + evidence term
// Type-level use: use b.w as an evidence premise
useWitness: (b: Box) -> Type = { Proved(b.w) }   // b.w parses as FieldPath + evidence term
// Value-level b.w => E1114
```

#### 14.6 Immutability, Erasure, and Diagnostic Codes

- **5A is wholly immutable**: a record containing any evidence field is wholly immutable—data fields
  must not be declared `mut`, assigned as fields, mutably borrowed with `&mut`, or used as the
  receiver of a write method (including automatic `WriteBorrow`). Otherwise, the witness proposition
  might become invalid after a field is rewritten, and there is currently no runtime check /
  revalidation; violations report **E1115** (`witness_record_immutable`). Finer-grained
  linearity/uniqueness designs are deferred.
- **Erasure**: an evidence field's `quantity=Zero` ⇒ it occupies no runtime slot; `CreateStruct` /
  `GetField` / `SetField` / `resolve_field_index` recognize only the data order of
  `runtime_field_index`; the `Proved(checked)` certificate is retained at compile time and erased at
  runtime according to §13; Runtime-mode Bool checks are unrelated to witnesses.
- **Division of responsibility among diagnostic codes** (each code handles one aspect, with no
  borrowing of codes and no silent handling):

| Code      | Trigger                                                                                                                          | Meaning                                                                   |
| --------- | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| **E4018** | The evidence proposition at a construction site is disproved (a counterexample confirmed by `check` / direct kernel decision)    | Refinement-predicate violation, with counterexample                       |
| **E2031** | The evidence proposition at a construction site is `Unproven` (refinement channel, with the `assigned`/`var`/`constraint` slots) | Refinement constraint cannot be proved; suggests explicit evidence (§4.3) |
| **E1114** | Value-level read of witness field `b.w`                                                                                          | Witness fields cannot be read at the value level                          |
| **E1115** | `mut` / field assignment / `&mut` / write receiver on a witness-bearing record                                                   | The record is wholly immutable                                            |
| **E4023** | General `Unproven` outside the refinement channel (for example, a `FieldPath` evaluator that lacks support)                      | General inability to prove, with proposition/reason/location (§12.3)      |

`ProofFunctionRequired` still uses E4020; the division of responsibility between general `Unproven`
and E2031 remains unchanged (§12.3, RFC-013). The **declaration-time rejection list** (aligned item
by item with row 4 of §14.1 and the kind criterion in §14.3, comprising four categories) is:

| #   | Rejected shape                                                                                         | Explanation                                                                                                     |
| --- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` but a **forward reference** to a later field `fₕ (h > i)`                                | Illegal location                                                                                                |
| 2   | **Reference to another evidence field** as an actual argument                                          | Illegal location                                                                                                |
| 3   | **Use of `fᵢ` itself as an evidence actual argument mixed with other fields** (SelfMixed: `P(fᵢ, fₕ)`) | Illegal location; pure self-reference `P(fᵢ)` is the admission data field in row 3 of §14.1 and is not rejected |
| 4   | The **kind of `P` is a data family** (§14.3)                                                           | Kind mismatch; a type error at declaration/instantiation                                                        |

In addition, assigning a default value to an evidence field (`w: Pos(v) = expr`, DefaultOnEvidence,
§14.1 source-level rule / §14.2 construction rule) is rejected at declaration time—it has no runtime
value to supply and is not silently treated as a data field. Items (1)–(3) above are the
illegal-location shapes in row 4 of §14.1 (item 3 is SelfMixed), and item (4) is the kind mismatch
in §14.3; together, the four constitute the four declaration-time rejection categories. Default
values are an independent field-declaration check and are not combined with the four categories.

All of these are rejected directly at declaration, do not proceed to the construction site, and are
not silently degraded into data fields. `space=Data` data type-family applications (including
`Array(Int, n)`) and `space=Proof` pure self-referential refinements (`v: Pos(v)`, admission) are
legal data fields. **An uninstantiated generic is not a declaration-time rejection**: according to
§14.3, while `P` is unbound, the result sort of `w` remains `Proof` and the proposition is open, so
the **construction site** returns `Unproven` (E2031 / E4023), with no silent acceptance and no
degradation into a data field. Assignment of declaration-time diagnostic codes (new codes or reuse
of E1001/E1114/E1092) is adjudicated during implementation round D2; this section defines only the
rejection list and semantics and does not reserve code numbers.

## Detailed Design

### Syntax Changes

| Before (RFC-022)                                | After (This RFC)                                                                                                                                                          |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `//! requires: NonEmpty(n) = n > 0`             | Compile-time predicate as a parameter type `(b: Positive(b))`                                                                                                             |
| `//! ensures: ExistsMax(result, arr)`           | Return type uses a return-value parameter `-> (result: IsMax(T, arr, result))`                                                                                            |
| `/*! invariant: ... !*/`                        | Compile-time predicate type annotation on a variable—a Floyd–Hoare invariant                                                                                              |
| `//! decreases: n`                              | Measure is written in the refinement-type position (`Terminates`); the compiler explores automatically first and requires an explicit measure only when exploration fails |
| Specifications are comments                     | Specifications are part of the type system                                                                                                                                |
| `/*! invariant: ... !*/` and no record evidence | Dependent record Σ: evidence fields (quantity Zero / q=0) are distinguished from data-family fields using the `space` template; see §14                                   |

### Syntax

**Compile-time predicates have no new keywords.** `{}` is the proof space and is completely
consistent with the existing type-definition syntax. A compile-time predicate is a function that
returns Type—`name: (params) -> Type = { assertions }`. Its uses are function calls—`Positive(b)`,
`IsMax(T, arr, result)`.

```bnf
# Compile-time predicate = a function returning Type, with assertions in {} that the compiler verifies
# Uses existing function/type syntax; no new BNF rules are needed
predicate ::= identifier ':' params '->' 'Type' '=' '{' assertions '}'
```

**Implementation status: parseable forms of predicate bodies.** The predicate bodies currently
accepted by the parser are `{ name comparison expression }` and conjunctions of the same form
connected by `and`; when the left side of the comparison is an arithmetic expression, E0010 is
reported. The quantified bodies in this RFC (`forall j in …: …`, as in `IsMax` and `Sorted`) and
predicate bodies with bound variables (`{ s: Int; … }`, as in `SumUpTo` and `UpTo`) are target forms
and currently also report E0010. Both forms are registered in the WBS of the Verification Core
Design Outline (`docs/src/dev/design/verification.md` §10.0).

**The actual arguments of a predicate application must have compile-time constant forms**—literals,
variables (bound by name), type applications (recursively extracted), or **compiletime referable
function references** (function names). An actual-argument shape that cannot be converted to a
constant expression reports **E1092**, and a mismatch between the number of actual arguments and the
predicate declaration's number of parameters reports **E1093**. Actual arguments are bound
positionally to the parameter list, and predicate arity is determined by the
declaration—`Positive(x)` is unary, `IsMax(T, arr, result)` is ternary, and `Terminates(m)` and
`Terminates(FnType, m)` are unary and binary. Refinement constraints are **never silently
discarded** (previously, actual arguments that could not be converted caused the constraint to
disappear silently, allowing a binding that violated the constraint to pass).

**New syntactic concept: the return-value parameter**—in `-> (name: Type)`, `name` is the
return-value parameter.

The return-value parameter is one of the syntactic concepts YaoXiang introduces over its existing
function syntax (record evidence fields reuse the existing field syntax; see §14). Its semantics
are:

- The value of `name` is supplied by a `return` statement
- `name` exists only in the type signature and is referenced by postcondition predicates (such as
  `-> (result: IsMax(T, arr, result))`)
- `name` does not enter the function body's scope and does not appear at the call site
- The return-value parameter is **optional**—when there is no postcondition, the signature is
  identical to that of an ordinary function (`-> Int`), with no additional burden

The reason for introducing it is that a postcondition must refer to "the value the function is about
to return." Without a return-value parameter, the compiler could only enable a predicate to refer to
the return value through a special rule, such as an implicit variable `$result` or `__retval__`. The
return-value parameter makes this reference explicit—it is simply a parameter whose value is
supplied by `return` rather than by the caller.

**A proof function** is not a new concept—it is simply a YaoXiang function whose return type is the
asserted proposition. When the compiler returns Unproven, the programmer supplies a proof function,
and the type checker verifies it in exactly the same way as it verifies any function return type. No
new syntax, keywords, or rules are needed.

> **The boundary between the two.** In the correctness domain (predicate Unproven), proof is
> supplied in the **body**: write a function whose return type is the proposition to be proved. In
> the termination domain (§6.9), the measure is supplied in the **type position**: write
> `Terminates(measure)` as the type of a binding or function signature. The former means "write a
> proof for a proposition that cannot be proved," whereas the latter means "explicitly declare a
> measure that cannot be discovered by exploration"—the mechanism is the same (both are
> refinement-type applications), but their locations differ. The termination domain does **not**
> require writing a `_proof` function.

### Type System Impact

- **Type universe**: compile-time predicates reside at the Type₂ layer—functions accepting values
  and returning Type, at the same layer as type constructors
- **Interaction with generics**: compile-time predicates may carry generic parameters, such as
  `NonEmpty: (T: Type) -> (arr: Array(T)) -> Type`
- **Interaction with ownership**: expressions in compile-time predicates obey ownership rules and
  may only be read, not written
- **Type inference**: compile-time predicate parameters participate in HM type inference
- **Dependent record Σ**: record fields are divided into data fields and evidence fields according
  to §14's `space` template and location rules (`Quantity::Zero`); the proof-family parameter
  `P: T -> Proposition` and `TypeDefPayload.evidence_slots` provide the complete semantics for
  generics and cross-module use

### Runtime Representation

Compile-time predicates are handled at runtime **according to the dispatch result**. Automatic
dispatch is not implemented: currently, all runtime free variables are handled in CompileTime mode,
and failure to prove them is a compilation error (§11's implementation status):

- **CompileTime mode** (all free variables known at compile time): after
  `Kernel::check(Γ, proof, proposition, signature)` verifies the proof, `Proved(checked)` is
  retained at compile time and completely erased at runtime. In
  `Positive: (x: Int) -> Type = { x > 0 }`, the runtime representation of a parameter
  `b: Positive(5)` is simply `Int`; the refinement condition `{ 5 > 0 }` has already been verified,
  and the proof/certificate does not enter the runtime layout. Σ evidence fields behave the same way
  according to §14: `base` does not enter the layout, `CreateStruct` is data-only, and a value-level
  `b.w` reports E1114.
- **Runtime mode** (some free variables come from runtime): retain the runtime check—execute a Bool
  check at the value layer and inject facts into the flow-sensitive assumption set Γ. See the
  dispatch routing pipeline in §11 and the erasure model in §13.

Placing a compile-time predicate in a type position (such as `f(x: Positive(x))`) produces no
wrapper type and allocates no extra memory. However, when `x` comes from runtime input, a runtime
Bool check **is** inserted.

**Interaction constraint with `ref`**: compile-time predicates may refer only to immutable borrows
or values whose ownership has been transferred. A compile-time predicate that refers to a mutable
borrow cannot guarantee at compile time that the verification result remains valid at runtime—any
such use is a compile error.

### Compiler Changes

1. **Parser**: compile-time predicates and proof functions use standard function syntax and require
   no additional parsing rules
2. **Proof kernel**: `Kernel::check(Γ, proof, proposition, signature)` and `CheckVerdict`; replay
   the steps of a proof (core proof term or `Certificate`) according to `signature.rules`, verify
   that `GammaVar` matches an entry Γ, and provide the sole exit for `Proved`
3. **Logic signatures and libraries**: `LogicSignature` (sorts / rules / axioms /
   `libraries: [LibraryRef]` / hash), with each `LibraryRef` carrying `kind/id/manifest/hash`; the
   signature hash covers every library; signatures are replaceable, and cross-signature use requires
   explicit translation or a bridging axiom
4. **Certificate producers** (untrusted): direct kernel rules, Γ equality facts, erased `q`
   readings, proof functions, SMT-LIB 2.6 translation (Z3 by default, CVC5 as an alternative),
   tactics, and proof search; all supply only candidate proof terms / `Certificate`s, and `unsat`
   never reaches `Proved` directly (§8)
5. **Verification-condition generation**: WP/SP calculi, loop invariants, and the `FieldObligation`s
   for record construction in §14 (field-location rules / `bind_args_to_params` /
   `judge_refined_obligation`), producing propositions and candidate proof/certificates without
   deciding them itself
6. **Error reporting**: counterexamples (confirmed by `check`) + unresolved proposition + reason +
   suggestion for explicit evidence + associated source location (§12.3)

### Backward Compatibility

- ✅ Code that does not use compile-time predicates remains completely unchanged
- ✅ Compile-time predicates have zero runtime overhead in CompileTime mode; Runtime mode (retaining
  only the necessary Bool checks) is a design goal and remains unimplemented (§11)
- ⚠️ RFC-022's `//!` syntax is no longer supported—but 022 was never implemented, so there is no
  migration burden
- ⚠️ Record types gain §14's evidence-field location rules: programs in which "a field name happened
  to be a predicate application and was silently treated as a data field" now receive compile-time
  witness classification (value-level reads report E1114, and witness-bearing records are immutable
  under E1115). This is an externally visible behavioral change and is registered as a
  semantic-correction class-D/E change
- ⚠️ The kernel entry point changes to `Kernel::check(Γ, proof, proposition, signature)`: old
  three-argument call sites use a compatibility layer for one version; `Certificate.context` is
  retired, and assumptions come only from Γ
- ⚠️ `space` expands to `Data/Proof/TypeLevel` plus templates: programs using the previously binary
  `SortSpace` for family registration must be reclassified; unknown space is an error
- ⚠️ The call-side `q=0` evidence obligation is retired, while the `n: N` pin remains; the `q` view
  migrates according to 011c §5.6
- ✅ Existing accepted programs retain their behavior; class-D changes are registered individually,
  and baselines are regenerated and manually reviewed in the same commit

## Trade-offs

### Advantages

- **Complete realization of the Curry–Howard correspondence**: types are propositions, programs are
  proofs, `name: Proposition = Proof`; propositions and certificates inhabit the unified term world
- **Uniformity**: compile-time predicates and ordinary functions use exactly the same syntax, with
  no conceptual split
- **Producer transparency**: programmers do not need to know that SMT exists; the mental model is
  "supply explicit evidence → the kernel verifies it under the signature"; backends are replaceable
- **Incremental adoption**: begin with one compile-time predicate and expand coverage gradually
- **Minimal runtime overhead**: proofs/certificates and `q=0`/`n:N`/TypeLevel terms are retained at
  compile time and erased at runtime; Runtime mode retains only the necessary Bool checks

### Disadvantages

- **Compilation time**: both certificate-producer search and kernel replay increase compilation
  time, but the producer budget (§8.4) and certificate-step limit keep it under control
- **Limits of automatic proof**: when a producer cannot supply a verifiable certificate, the kernel
  returns `Unproven` and suggests supplying evidence. This is an inevitable consequence of the
  halting problem. The kernel honestly distinguishes "cannot determine this" from "does not hold"
- **Learning curve**: writing effective compile-time predicates and proof functions, and choosing a
  logic signature, require an understanding of the Curry–Howard correspondence and the basic
  intuition of being "signature-relative"
- **Implementation complexity**: unifying the compile-time proof pipeline requires careful design

### Risk Mitigation

- Hard producer budget limits (10,000 search steps / 100ms / instantiation depth 3) and a
  certificate-replay step limit; exceeding the budget returns `Unproven` (§8.4)
- Dependent-type pre-reduction: deterministic value computations are handled first by direct kernel
  rules, leaving only nondeterministic work for producers
- `Unproven` is not a dead end: supply explicit evidence (proof functions, proof-library entries, or
  a changed signature / bridging axiom; §4.3); in the termination domain, provide a measure in the
  type position (§6.9)—all are verified by `Kernel::check`
- Incremental verification: `Proved(checked)` is cached by
  `signature_hash + proposition + certificate`, and only modules whose signature changed or whose
  certificate was invalidated are recomputed
- Clear error messages + counterexamples confirmed by `check` + unresolved proposition + reason +
  suggestion for explicit evidence + one-line budget summary (§12.3)

## Alternatives

| Option                                                             | Why It Was Not Chosen                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| RFC-022: `//!` comment-style specifications                        | Separates specifications from types and violates the Curry–Howard correspondence                                                                                                                                                                            |
| Separate specification files (such as CVL)                         | Separates specifications from code and increases maintenance cost                                                                                                                                                                                           |
| Runtime assertions only                                            | Cannot provide static correctness guarantees                                                                                                                                                                                                                |
| External proof assistants (such as Coq)                            | Are disconnected from the compiler and require a separate proof language and trust boundary. YaoXiang's choice is that proof is YaoXiang code and certificates are verified by `Kernel::check` under a replaceable signature, with no hard-coded trust root |
| **This proposal: compile-time predicates as first-class citizens** | ✅                                                                                                                                                                                                                                                          |

## Implementation Strategy

### Phase Division

| Phase       | Content                                                                                                                                                                                                                                                                                                                         |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Phase 1** | `Kernel::check(Γ, proof, proposition, signature)` + `LogicSignature` + `ProofTerm`/`Certificate` + `CheckVerdict`; three-valued space and templates; direct kernel rules (structural equivalence, βδι-reduction, defeq)                                                                                                         |
| **Phase 2** | Manifests and hashes for axiom libraries / proof libraries; conversion of proof functions into core proof terms; expansion of `unsat` by a proof-producing adapter into registered-rule `ProofStep`s; per-operator fidelity dual tests for SMT translation (§8.3); conservative degradation of SMT to `ProducerHint` in Phase 1 |
| **Phase 3** | Exhaustive obligation generation (§3.4); loop-exit verification conditions + termination checking (§6, §6.9) + dependent record Σ field-location rules, construction obligations, and type-level `FieldPath` use (§14), all using the same `check`                                                                              |
| **Phase 4** | Certificate caching by `signature_hash` + incremental verification + cross-module evidence slots in `TypeDefPayload` + cross-signature translation/bridging axioms + IDE support (§14.4)                                                                                                                                        |

### Dependencies

- RFC-010: Unified Type Syntax—compile-time predicates are based on `name: type = value`
- RFC-011: Generic System—compile-time predicates may carry generic parameters
- RFC-009: Ownership Model—expressions in compile-time predicates obey ownership rules
- RFC-011c: Complete Π/Σ Core—proof terms, three-valued space, erasure, and the kernel (draft)
- RFC-027a: Termination Measure—`Terminates` and explicit measures (draft/accepted)
- RFC-027c: L2 Relational Specification—State/Hoare/relational verification (draft)

## Open Questions

- [x] **Z3 availability for the wasm32 target**: Z3 is unavailable under wasm (all SMT code is
      excluded by `cfg(not(target_arch = "wasm32"))`). Scope and degradation direction: -
      `ownership.rs`'s `smt_cut` always returns `false` → back-edge traversal → **conservative
      rejection** (the sound direction, merely less precision) - Termination-check Strategy 1 and
      refinement levels 2b/3 are skipped entirely

  Differences between wasm and native:

  | Path | native | wasm | Degradation direction | | --------------------------------- | ------ |
  ---------- | ---------------------------------------- | | Termination-check explicit-measure
  decision | Decided | `Unjudged` | Report as unprovable (§6.9), without a counterexample | |
  Well-foundedness decision | Decided | `Unjudged` | Report as unprovable (§6.9), with the checking
  direction | | SMT entailment level for refinement predicates | Executed | Skipped | Falls back to
  `Unproven` |

  wasm merely lacks a producer search path: anything that cannot be determined falls back to
  `Unproven` and produces a compile error (§12.2); `Kernel::check` itself is unchanged. Under the
  terminology of §8.6, the difference is interpreted as "producer availability": the difference
  between native and wasm lies only in "whether proof can be found automatically," not in "whether
  an unproved result is accepted." To achieve equal precision on both targets, see the options and
  costs in issue #376 (the conclusion is to prioritize a JS-side Z3 instance rather than linking Z3
  into the main wasm build—the latter would require replacing the emcc build system and growing the
  artifact from 3 MB to approximately 20 MB).

- [x] **SMT solver selection**: Z3 by default (MIT license and the broadest verification support).
      CVC5 as an SMT-LIB-compatible alternative, switchable through a compiler flag. SMT-LIB 2.6 is
      the producer's translation target—it serves only as the input format for candidate
      certificates, while the trust boundary lies in the signature and kernel; the sole exit for
      `Proved` remains `Kernel::check` (§8). No custom generic solver interface is implemented, and
      `unsat` is never treated as a decision result.
- [x] **Specific solver-budget values**: producer search steps 10,000 / time 100ms / quantifier
      instantiation depth 3, plus a certificate-replay step limit (§8.4). Fixed internally by the
      compiler, with no knob. If actual use cases demonstrate that these values are insufficient
      (and not merely that "the user wrote it incorrectly"), they may be adjusted later.
- [x] **Quantifier support scope**: the language layer does not restrict quantifier order.
      Compile-time predicates accept Type parameters—Type includes function types—so higher-order
      quantifiers are a natural consequence of the type system and need no special syntax. The
      producer can handle first-order quantifiers (forall/exists, including interleaved nesting,
      limited by budget depth 3) and supply a candidate certificate; when it cannot supply a
      verifiable certificate for a higher-order quantifier, the kernel returns `Unproven` and
      suggests explicit evidence—write a YaoXiang proof function whose return type equals the
      proposition (§4.3), verified by `Kernel::check` under the current signature. No external
      export, AI, or interactive proof mode is needed. Everything is YaoXiang code, and everything
      is verified by the proof kernel.
- [x] **Counterexample formatting**: source variable names are used directly as SMT variable names,
      with module prefixes added to avoid collisions. The `sat + model` returned by a producer is a
      candidate counterexample and must be confirmed by `Kernel::check` before the proposition is
      rendered as false. Output format: variable name = concrete value + source location +
      predicate-definition location. No complex mapping layer is implemented.
- [x] ~~**Interaction between compile-time predicates and the `ref` smart pointer?**~~ → Decision:
      compile-time predicates may refer only to immutable borrows or values whose ownership has been
      transferred. A value borrowed mutably may not appear in a compile-time predicate.
- [x] **Extending the `forall` predicate violation-count measure to non-adjacent operations?** → Do
      not extend the template sequence. Non-structural recursion (gcd-style non-direct decrease,
      mutual recursion, merge partitioning) requires the programmer to provide an explicit measure
      in the type position (§6.9); the hard-safety philosophy remains unchanged (an incorrect
      measure is still rejected by a counterexample confirmed by `check`; a human can fail to prove
      something but cannot prove something false).
- [x] **Combinatorial explosion when enumerating linear rank functions**: the enumeration limit is
      three bounded variables. For three or fewer, all linear combinations are enumerated, and a
      candidate certificate is produced for each and handed to `Kernel::check`. For more than three,
      only single-variable measures are attempted (`v_i`, `u_i - v_i`), and failure immediately
      reports a compile error, prompting the programmer with "the loop has more than three bounded
      variables, so the automatic producer cannot synthesize a multivariable measure; please supply
      explicit evidence." This forces programmers to write simpler loops.

## References

- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011: Generic System Design](011-generic-type-system.md)
- [RFC-009: Ownership Model](009-ownership-model.md)
- Howard, W. A. (1969). The Formulae-as-Types Notion of Construction.
- Swamy, N. et al. (2016). Dependent Types and Multi-Monadic Effects in F\*. _POPL 2016_.
- Vazou, N. et al. (2014). Refinement Types for Haskell. _ICFP 2014_.
- Leino, K. R. M. (2010). Dafny: An Automatic Program Verifier for Functional Correctness. _LPAR
  2010_.
- De Moura, L. & Bjørner, N. (2008). Z3: An Efficient SMT Solver. _TACAS 2008_.

---

## Lifecycle and Destination

```
┌─────────────┐
│   草案      │  ← 作者创建
└──────┬──────┘
       │
       ▼
┌─────────────┐
│  审核中     │  ← 当前状态：社区讨论
└──────┬──────┘
       │
       ├──────────────────┐
       ▼                  ▼
┌─────────────┐    ┌─────────────┐
│  已接受     │    │  已拒绝     │
└──────┬──────┘    └──────┬──────┘
       │                  │
       ▼                  ▼
┌─────────────┐    ┌─────────────┐
│ accepted/   │    │ rejected/  │
│ (正式设计)  │    │ (保留原位)  │
└─────────────┘    └─────────────┘
```
