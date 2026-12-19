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
> - [RFC-011: Generic Type System Design](011-generic-type-system.md)
> - [RFC-024: Concurrency Model Based on spawn Blocks](024-concurrency-model.md)
>
> **Supersedes**:
> [RFC-022: Hoare Logic Static Verification Support (Specification Comments and Specification Types)](../deprecated/022-hoare-logic-static-verification.md)
> — Deprecated

## Summary

This document proposes introducing **compile-time predicates** into YaoXiang as first-class citizens
and unifying all compile-time static verification into a single **proof pipeline**. Compile-time
predicates are not externally attached specification comments—they are functions. A function that
returns a Type can be used in type position; the compiler invokes it at compile time and checks its
result. Types are propositions, and compile-time evaluation is proof.

**Core argument**: the sole responsibility of type checking at compile time is to construct and
verify proof terms. Type equalities, token conflicts, dependent-type reduction, compile-time
predicate evaluation, and Hoare-logic implication are all different type-checking tasks within the
same compile-time proof pipeline, sharing the same pipeline and the same proof kernel,
`Kernel::check`. Proof terms and propositions inhabit the same **unified term world** (RFC-039);
propositions are given meaning by a **logic signature**, `LogicSignature`; proof terms are
represented by core proof terms, while external lemmas and axiom libraries are encoded as
**certificates**, `Certificate`. Relative to a signature, both forms are verified only by the kernel
according to the signature's rules. SMT solvers, tactics, and proof search are all **untrusted
certificate producers**: they merely search for certificates; `unsat` is not `Proved`. When the
kernel returns Unproven, the programmer writes a YaoXiang proof function as explicit evidence —which
is itself a proof term—and the kernel verifies it in exactly the same way that it verifies any
function's return type. Everything is YaoXiang code, and everything is verified by the proof kernel.

## Motivation

### Why Is RFC-022 Deprecated?

RFC-022 designed specifications in the form of `//!` comments:

```yaoxiang
max: (T: Ord) -> ((arr: Array(T, n)) -> T) = {
    //! requires: NonEmpty(n) = n > 0          ← This is a comment independent of the type
    //! ensures: ExistsMax(result, arr[0..n])   ← This is a comment independent of the type
}
```

This makes a fundamental mistake in the Curry-Howard correspondence: **it separates specifications
and types into two layers**. Comments are not types. Comments do not participate in type checking.
Comments embody the mental model of an "external tool."

The whitepaper states this clearly:

> "There are no `//!` comments. There is no separate specification language. Everything is within
> the type system."

### Current Problems

- RFC-022's `//!` comments are external syntax independent of the type system
- Specification types and ordinary types form two separate systems, causing conceptual redundancy
- The split between verification in Debug Builds and ignoring specifications in Release Builds
  undermines uniformity
- SMT solvers are traditionally viewed as external tools, or as an instance of "trusting Z3's
  `unsat`"—YaoXiang instead positions them as untrusted certificate producers: they produce
  candidate certificates, which are verified by the proof kernel
- Type checking, borrow checking, compile-time predicate checking, and macro expansion all follow
  separate paths

### The Correct Mental Model

Type checking can be abstracted as a function:

```
Kernel::check(Γ, proof, proposition, signature) → Proved | Disproved(Model) | Unproven
```

All compile-time checks—simple type matching, borrow-conflict detection, and compile-time predicate
verification—are subtasks of this function. They share the same proof pipeline and differ only in
the complexity of the proof term and the construction strategy.

Every obligation carries the currently effective `LogicSignature`. When the kernel returns Unproven,
the programmer supplies explicit evidence: provide a proof function (whose return type equals the
proposition to be proved) as a certificate. The kernel verifies it using the same signature—this is
the same operation as ordinary type checking. Signatures are replaceable: changing the signature
changes the inference rules, but neither the kernel nor the three-valued result changes (§4.1).

## Proposal

### 1. `{}` Is the Proof Space: Types Are Assertions, and Verification Is Type Checking

YaoXiang's `{}` is the compile-time proof space. Everything inside it is an assertion, and the proof
kernel guarantees under the current `LogicSignature` that every item has a verifiable
certificate—either found automatically by a producer or supplied explicitly by the programmer
(§4.3).

```
Point: Type = { x: Float, y: Float }
#               ^^^^^^^^^^^^^^^^^^^^^  The compiler guarantees that x is Float and y is Float

List: (T: Type) -> Type = { data: Array(T) }
#                           ^^^^^^^^^^^^^^^  The compiler guarantees that data is Array(T)
```

**Generics are a special case of compile-time predicates.**

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }
#          ^^^^^^              ^^^^^^
#          The parameter is in the signature      {} contains only assertions
#          The compiler verifies x > 0 when invoking it at compile time

List: (T: Type) -> Type = { data: Array(T) }
#      ^^^^^^^^              ^^^^^^^^^^^^^^^
#      The parameter is in the signature           The compiler verifies type_of(T) == Type and type_of(data) == Array(T)
```

The pattern is the same: `name: (params) -> Type = { assertions }`. The compiler does not
distinguish "type assertions" from "value assertions"—both are evaluation targets in the proof
pipeline.

**Loop invariants do not need to be written separately. Type annotations on variables are
Floyd-Hoare invariants.**

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation references i, telling the compiler that s's type depends on i
    mut i: UpTo(arr.len) = 0     # During initialization i=0; verification: 0 <= 0 <= arr.len → True
    while i < arr.len {
        s += arr[i]  # The invariant temporarily does not hold here: s == sum(arr[0..i+1])
        i += 1       # It is restored at the back edge: s == sum(arr[0..i]) holds again for the new i
    }
    return s  # s: SumUpTo(arr, arr.len) = sum(arr[0..arr.len])
}
```

The compiler generates one verification condition for every exit from the loop body—the loop-head
invariant and loop condition imply that after executing the body to that exit, the invariant holds
again. A producer produces a candidate certificate for this inductive step; once `Kernel::check`
verifies it, all iterations are covered automatically. There is no need for `: decreases`, no need
for `: Invariant`, and no need to write an inductive proof manually—the inductive step is covered by
this single verification condition for the entire iteration, rather than being apportioned among
individual assignments in the loop body (§6).

### 2. Preconditions/Postconditions: Compile-Time Predicates on Parameter and Return Types

Abandon RFC-022's `//! requires`/`//! ensures`. Compile-time predicates become type annotations on
parameters or return values.

**On the parameter side, this is a function call.** A compile-time predicate is a function that
returns a Type, and using it on the parameter side means calling it—just like `factorial(5)`. The
return-value side introduces a new concept: the return-value parameter.

```yaoxiang
# Precondition: explicitly invoke a compile-time predicate in the parameter type
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b
#                       ^^^^^^^^^^  b is the current parameter name and is passed to Positive as an argument
#                       The compiler extracts the argument value at the call site, substitutes b, and verifies Positive(argument)
#                       Example: divide(10, 2) → verifies Positive(2) = { 2 > 0 } → True
#                       Example: divide(10, 0) → verifies Positive(0) = { 0 > 0 } → False → compile error

# Postcondition: return-value parameter + compile-time predicate
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = {
    forall j in 0..arr.len: result >= arr[j]
}

NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
#                                            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
#                                            result is the return-value parameter, and its value is supplied by return
#                                            The compiler substitutes the return value at the return point and verifies the postcondition
    ...
}
```

The postcondition at the `return` requires evidence: the candidate value maintained by the loop must
carry an invariant annotation so that the compiler has an induction hypothesis to use. See the
complete `max` loop with its invariant in §6.

**Key rules**:

- **Parameter side**: `b: Positive(b)`—`b` is the current parameter name and is passed to `Positive`
  as an argument. This uses function-call syntax, with zero implicitness.
- **Return side**: `-> (result: IsMax(T, arr, result))`—`result` is a return-value parameter whose
  value is supplied by a `return` statement. `result` exists only in the type signature and is
  referenced only by predicates; it does not enter the function body's scope and does not appear at
  the call site.
- **Return-value parameters are optional**: when there is no postcondition, they are omitted, and
  the signature is identical to that of an ordinary function (`-> Int`).
- **Uniformity**: parameters and return-value parameters are the same
  concept—`parameter name: predicate call(argument)`—and differ only in whether the value is
  supplied by the caller or by `return`.

### 3. Path-Condition Propagation: Compile-Time Verification of Runtime Values

When a compile-time predicate is used in a binding position, its arguments are explicitly supplied
by the programmer. When a runtime value enters a refinement-type parameter, the producer collects
path conditions and produces a candidate certificate, which `Kernel::check` verifies under the
current `LogicSignature`—there is no need for the programmer to implicitly pass proof evidence;
explicit evidence is a first-class form when supplementing evidence (§4.3).

#### 3.1 Explicit Function Calls

When a compile-time predicate is used in a binding position, its arguments are explicitly supplied
by the programmer—it is simply a function call, with zero implicitness.

`Positive: (x: Int) -> Type = { x > 0 }` is a compile-time predicate constructor. When it appears in
a binding position (a parameter declaration, variable declaration, or return type), the programmer
explicitly supplies the name of an already-bound variable:

```yaoxiang
b: Positive(b)
// b is already declared as the current parameter, and Positive(b) is a function call
// After normalization: b: { b > 0 }
```

The compiler does not need to fill in arguments implicitly—`b: Positive(b)` is a function call just
like `f(5)`. `b` is bound as a parameter name, and its type annotation `Positive(b)` references `b`
itself. This is the standard dependent-type pattern, not an implicit expansion rule.

**Unification with RFC-010's `self`**: RFC-010 establishes that `self` is not a keyword, merely a
naming convention for parameters ("writing `p`, `this`, or `x` has exactly the same effect").
`b: Positive(b)` uses the same mechanism—a parameter name can be referenced in a type annotation.
`self` appears in the position `self: Point`, while `b` appears in the position `b: Positive(b)`;
both type annotations reference the parameter itself. The only difference is the complexity of the
type annotation; the mechanism is exactly the same—once a name is bound, a type may depend on that
name.

Return types use explicit function calls in the same way:

```yaoxiang
Sorted: (arr: Array(T)) -> Type = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }

sort: (arr: Array(T)) -> (result: Sorted(result)) = { ... }
//                        ^^^^^^^^^^^^^^^^^^^^^^^
//                        result is the return-value parameter, and Sorted(result) is a function call
//                        The compiler substitutes the return value for result at the return point and verifies Sorted(return value)
```

The same applies to local variable declarations:

```yaoxiang
let x: Positive(x) = 5
// x is bound to 5, Positive(5) → { 5 > 0 } → True → accepted

// let y: Positive(y) = 0
// y is bound to 0, Positive(0) → { 0 > 0 } → False → compile error
```

#### 3.2 Path-Condition Collection

When a runtime value appears in a conditional branch, the compiler automatically collects path
conditions to form the current scope's **assumption set**. These assumptions participate in
verification as background knowledge for compile-time Bool evaluation.

```yaoxiang
if y > 0 {
    // The compiler automatically obtains the assumption here: { y > 0 }
    let result = divide(x, y)
    // Verification condition: (y > 0) ⇒ (y > 0)
    // The proof pipeline determines that the implication holds → Proved
} else {
// The assumption in this branch is: { !(y > 0) }
// To call divide(x, y), the verification condition would be !(y > 0) ⇒ y > 0
    // The proof pipeline determines that it does not hold → Disproved
}
```

This is not a special pattern hard-coded into the compiler—it is the natural behavior of the
compile-time proof pipeline. Every type-check call site sends the following to the pipeline:

```
{背景假设} ⇒ {验证目标}
```

The proof pipeline determines entailment. Proved → accepted, Disproved → compile error +
counterexample, Unproven → compile error + unsolved proposition. The background assumptions come
from the path conditions at the current program point.

#### 3.3 Assumption Stack

While analyzing control flow, the compiler maintains an assumption set for each basic block:

- **if guard**: `if y > 0` → push `y > 0` in the true branch and `!(y > 0)` in the false branch (if
  an `else` is used)
- **match pattern**: `if let Some(v) = opt` → push `opt == Some(v)` within the branch
- **logical conjunction**: `if x > 0 and y < 10` → push `x > 0` and `y < 10` within the branch
- **function precondition**: when calling `divide(a, b)`, evidence that `b` satisfies `Positive`
  must come either from the current assumptions or from a refinement-type annotation on the argument
  itself (`b` already annotated as `Positive` carries `b > 0` in its type)
- **assignment**: when performing `let z = y`, existing refinement conditions on `y` are transferred
  to `z`

All assumptions are materialized as Proof variables in Γ during elaboration and passed to
`Kernel::check` along with the entry Γ. Only when the producer needs SMT does it translate the same
Γ into SMT-LIB background assertions. Certificates do not carry assumptions.

#### 3.4 Compile Error When No Static Evidence Exists

If the programmer directly writes:

```yaoxiang
divide_user_input: (x: Int, y: Int) -> Int = divide(x, y)
```

There is no `y > 0` assumption at the current program point, and the argument `y` itself has no
`Positive` type annotation. The verification condition is:

```
{} ⇒ { y > 0 }
```

The pipeline returns `Disproved` (not entailed) → compile error:

> Unable to prove that argument `b` satisfies `Positive` in the call to `divide`. `y` comes from a
> function input and has no proven bound. Consider guarding the call with an if branch:
> `if y > 0 { divide(x, y) }`.

YaoXiang requires static evidence whenever a runtime value enters a refinement-type parameter. This
is the core of the hard-safety philosophy: code for which `Kernel::check` cannot verify a
certificate under the current signature must not pass compilation.

**Obligation generation must be exhaustive.** In the example above, the verification condition
arises from the fact that an argument enters a refinement-typed parameter, regardless of the
syntactic position of the call: `return divide(x, y)`, `divide(x, y) + 1`, or a `divide(x, y)`
nested in a condition or another call's argument generates the same obligation. When an obligation
has multiple free variables consisting of runtime values, has more than one free variable, or has a
shape outside the verification-condition generator's supported scope, the result is `Unproven`—a
compile error with the unsolved proposition (§12.3). The verification-condition generator has no
escape hatch of the form "do not check this obligation for now": unsupported shapes must produce an
error and must not be skipped.

#### 3.5 Relationship to the Unified Pipeline

Path-condition propagation is not an additional mechanism. It is a direct extension of the
compile-time proof pipeline to control-flow analysis:

| Stage                             | Responsibility                                                                                                                                       |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Path-condition collection         | During control-flow analysis, the compiler annotates each basic block with an assumption set                                                         |
| Verification-condition generation | When encountering a type constraint that must be verified, merge path conditions + argument type information                                         |
| Proof-pipeline decision           | The certificate producer produces a candidate proof/certificate → `Kernel::check(Γ, proof, proposition, signature)` → three-valued result            |
| Result                            | `Proved` → accepted; `Disproved` → compile error + counterexample; `Unproven` → compile error + unsolved proposition + evidence-supplementation hint |

There are no new components and no special rules. Path conditions are the local assumption set `Γ`
of a `LogicSignature`; they share the same pipeline and budget system as type equalities and borrow
constraints.

### 4. Proof Kernel: `Kernel::check`

All compile-time checks share the same pipeline and the same **proof kernel**. The kernel's sole
decision entry point is:

```text
Kernel::check(
    Γ           : Context,
    proof       : ProofTerm | Certificate,
    proposition : Proposition,
    signature   : LogicSignature,
) -> CheckVerdict<Checked>
```

`check` is a **pure function**: given the same Γ, proof, proposition, and signature, it always
returns the same result; it does not read solver state, the clock, or file paths. It does exactly
one thing—replay the derivation steps of `proof` according to the `rules` of `signature`, checking
the rule instance, premises, Γ-membership, and substitutions of each step for legality, and then
verifying that the final conclusion is exactly `proposition`. The kernel does not search, guess, or
complete proofs; a proof with a missing step, an incorrect rule, or a mismatched conclusion must not
produce `Proved`.

- **Γ is the real type context**: variable bindings + Proof type assumptions. Path conditions are
  materialized as Proof variables in Γ during elaboration; assumptions originate only here.
- **A proof has two forms**: internal proofs use core proof terms (011c); a `Certificate` encodes
  steps from external lemmas or axiom libraries. Both forms use the same entry point and the same
  kernel; there is no second checker.
- **A `Certificate` does not carry a `context` field**: certificates do not provide assumptions; an
  `Assumption` refers only to variables in Γ.
- **The signature provides rules and libraries**: sorts/rules/axioms/libraries/hash all reside in
  `signature`; `check` recognizes only the rules and axioms registered in the signature.

This is the same picture as RFC-039's **unified term world**: type positions and value positions
share the same compile-time terms; propositions, `ProofTerm` / `Certificate`, and sorts/rules/axioms
in the signature are all terms in this single world, with no second proof language. Equality (§12.1)
is pure decision, `q=0` erasure reads are handled according to 011c §5.6 (`n: N` pins remain, while
ordinary-binding call-site evidence obligations retire), and Σ witnesses (§13) are construction-site
obligations—all three converge on the same `check` rather than opening separate trust channels.

The three values of `CheckVerdict<Checked>` are consistent with §4.1: `Proved(checked)` carries a
kernel-verified proof/certificate, `Disproved(model)` carries a kernel-confirmed counterexample, and
`Unproven` carries the unsolved proposition and reason. Only `Proved(checked)` allows an obligation
to pass; `checked` is the proof/certificate that can be cached and reused incrementally at compile
time.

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

`check` returns three outcomes—an inevitable consequence of the halting problem and a natural
partition of proof theory:

```text
CheckVerdict<C> = Proved(checked: C) | Disproved(model: Model) | Unproven(reason, subject)
```

- **`Proved(checked)`** → halts; the proof has been verified step by step under `signature`, and the
  conclusion equals `proposition`. The obligation passes; `checked` is the proof/certificate that
  can be cached at compile time (§13).
- **`Disproved(model)`** → halts; a counterexample `model` exists. Compile error + counterexample +
  source location.
- **`Unproven(reason, subject)`** → within the current signature, evidence set, and resource limits,
  the producer did not provide a verifiable proof/certificate. Compile error + unsolved
  proposition + reason + **evidence-supplementation hint** (the diagnostic shape in §12.3).

**Public result and implementation result**: the public type is `CheckVerdict<Checked>`, where
`Checked` is a kernel-verified `ProofTerm` or `Certificate`; the implementation-side
`ProofResult = Result<C, ProofFailure>` is a payload adaptation of the same result. `ProofFailure`
uniformly carries the failure side (Disproved, Unproven, etc.), so the diagnostic layer recognizes
only one failure algebra.

**Unproven ≠ False.** The kernel saying "this cannot be computed" is not equivalent to the
proposition being false—it means only that there is no certificate under the current `signature` and
current evidence set that passes checking. This is honesty, not a defect.

**The logic signature `LogicSignature`** determines "what counts as a valid derivation step." It is
replaceable data:

```text
LogicSignature {
    sorts        : Map<SortName, SortDecl>          // 项与命题的类别
    rules        : Map<RuleId, InferenceRule>       // 内核可重放的推导规则
    axioms       : Map<AxiomId, Proposition>        // 本签名接受的公理
    libraries    : [LibraryRef]                     // 全部 axiom/proof 库，见下
    hash         : ContentHash                     // 覆盖 sorts/rules/axioms + libraries 全部条目
}
LibraryRef {
    kind         : LibraryKind                     // Axiom | Proof
    id           : LibraryId                       // 库内条目 id 的命名空间
    manifest     : Manifest                        // 条目 id + 命题/规则形态 + 来源
    hash         : ContentHash                     // 对 manifest 规范字节的内容哈希
}
SortDecl {
    space        : SpaceExpr                       // space 模板，见下
    arity        : [SortName]                      // 该 sort 构造子接受的实参 sort
}
SortSpace = Data | Proof | TypeLevel
SpaceExpr =
    Const(SortSpace)
  | Join(SpaceExpr, SpaceExpr)
  | Param(Index)
```

Each `SortDecl` in `sorts` carries a `space` template, which is the **sole criterion for whether an
application of a type family is a proposition, data, or a type-level term**. `space = Proof` means
that the inhabitants of that sort are proof terms (results of propositions/refinement types/proof
families), `Data` means that inhabitants are runtime data (`Int`, `Array`, `Vec`, ordinary records),
and `TypeLevel` means compile-time type-level terms that are erased at runtime. `Pos` (refinement
predicates such as `{ v > 0 }`), `Assert`, `Terminates`, and `proof/type family` functions returning
`space=Proof` types have `space=Proof`; data type families such as
`Array: (T: Type, N: Int) -> Type` have `space=Data`. The space of a record/Π is computed by `Join`
over the field/return types, and the space of a type-family application is obtained by instantiating
the template; `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and `Data`
joined with any template yields `Data`. `space` is registered as a template by the library
manifest/predicate declaration, not guessed from field names, argument shapes, or syntax that "looks
like a predicate"; the evidence classification in §14.1 reads only this field. `And(P,Q)` takes
Proof when P/Q are Proof, and `ExistsI` and `Acc` are handled according to the singleton-elimination
criterion in 011c §5.7; if `space` cannot be resolved, then elaboration reports an error, and the
kernel accepts only the resolved three-valued value.

`libraries` is a **list**: a signature may adopt multiple axiom libraries and multiple proof
libraries simultaneously (for example, the built-in `linarith` axiom library + the user's `zfc-core`
axiom library + the `std-proofs` proof library + a project-private proof library). Every library
carries `kind`, `id`, `manifest`, and `hash`; each entry in `axioms` belongs by `LibraryId` to a
`kind=Axiom` library, while proof-library entries belong by `LibraryId` to a `kind=Proof` library.
`signature.hash` covers `sorts/rules/axioms` **and all entries in `libraries` (not just one)**;
adding or removing any library or changing one byte of any manifest changes the signature,
invalidating cache keys, certificates, and incremental reuse. Proof-term mode and `Certificate` mode
share the same signature-hash domain; changing the signature invalidates the caches and certificates
of both modes.

- `sorts`, `rules`, and `axioms` are the signature proper; every entry in `axioms` must belong to a
  `manifest` entry of some `kind=Axiom` library in `libraries`, and a certificate that references an
  axiom not registered by any library is rejected by `check`.
- Every `LibraryRef` in `libraries` has its own manifest and content hash: the manifest lists entry
  IDs, proposition/rule shapes, and sources, while `hash` is computed over the manifest's canonical
  bytes; `kind` distinguishes axiom libraries from proof libraries. The signature `hash` covers
  `sorts/rules/axioms` and **all** `LibraryRef` objects in `libraries` (not two separate values).
- Built-in libraries (`Int` linear arithmetic, `Array` length, `Assert` bridging, etc.) are also
  ordinary `LibraryRef`s in `libraries`; they merely ship with the compiler. They are listed
  alongside user and project libraries and are **not hard-coded trust roots in the kernel**. Trust
  derives from "this signature and its `libraries` list were adopted by the current compilation,"
  not from the name of a library or solver.

Signatures are replaceable, and replacement is data replacement rather than kernel replacement:

| Signature                                    | sorts / rules                                                          | Typical use                                              |
| -------------------------------------------- | ---------------------------------------------------------------------- | -------------------------------------------------------- |
| Classical arithmetic fragment                | Linear-arithmetic sorts + no quantifier rules                          | `x > 0`, `0 <= idx < arr.len`                            |
| Classical first order (with excluded middle) | Classical sequent rules + excluded-middle axiom                        | Classical implication, proof by contradiction            |
| Constructive                                 | Constructive rules, no excluded middle, no double-negation elimination | Extracting witnesses and avoiding nonconstructive proofs |
| ZFC fragment                                 | Set-theory sorts + registered choice/extensionality axioms             | Propositions requiring set-theoretic vocabulary          |

`Proved` is always **relative to a signature**: the same proposition may be `Proved` under a
classical signature and `Unproven` under a constructive signature. A certificate carries
`signature_hash`; `check` first verifies that the hash matches and then replays the proof; a hash
mismatch directly yields `Unproven`, without attempting "roughly compatible" reuse.

**Cross-signature use must be explicit.** Let `A`/`B` be two signatures, `P` a proposition in `A`,
and `certA` a verified certificate under `A`. To use the conclusion under `B`, there are exactly
three legal paths, each of which must leave an inspectable trace:

1. **Translation term**: provide `translate: A.Proposition → B.Proposition` and a certificate
   verifying it under `B`; obtain `Q = translate(P)`, then prove `Q` under `B`.
2. **Bridging axiom**: register an explicit bridging axiom in a `kind=Axiom` library under
   `B.libraries` (for example, "the corresponding rule of `A` has an interpretation on the
   corresponding sort of `B`"); the certificate references `(LibraryId, AxiomId)`, and `B.hash`
   changes with that registration.
3. **Reproofing**: construct a new certificate for `P` directly under `B`.

Implicit transfer of the form "`Proved` under `A` ⇒ `Proved` under `B`" is never permitted, nor is
reusing `certA` with a different signature hash. Σ cross-module exports (§13) and the cross-module
form of `q` erasure reads follow the same three paths.

The hard budget limit is the engineering solution to the halting problem (values in §8.4). There is
no knob—providing one would amount to asking the user "do you think your program will halt?", which
neither the user nor the compiler knows. Exhausting the budget is classified as
`Unproven(reason=BudgetExceeded)`, not `Disproved`.

#### 4.2 `ProofTerm` / `Certificate`: Signature-Relative Proof Terms

A **certificate** encodes proof steps from external lemmas/axiom libraries and has meaning only
relative to a `LogicSignature`. Internal proofs directly use core proof terms (011c); both forms
enter the same kernel:

```text
Certificate {
    signature_hash : ContentHash            // 必须等于 signature.hash
    proposition    : Proposition           // 结论，统一项世界里的项
    steps          : [ProofStep]           // 按 signature.rules 的推导序列
    evidence_refs  : [EvidenceRef]         // 显式证据的引用
}
ProofStep {
    rule       : RuleId                   // 必须命中 signature.rules
    premises   : [StepId | AxiomId | GammaVar | EvidenceId]
    conclusion : Proposition
    subst      : Substitution            // 项替换，统一项世界的项
}
EvidenceRef = ExplicitProof(ProofTerm)     // 证明函数 / 用户写的显式证据；AstNodeId 只用于诊断
            | LibraryAxiom(LibraryId, AxiomId)
            | LibraryProof(LibraryId, ProofId)
            | ProducerHint(bytes)          // SMT/tactics/proof search 的提示，不直接信任
```

For each `ProofStep`, `check` performs four mechanical checks: ① `rule` exists in `signature.rules`;
② `premises` refer to earlier steps, registered axioms, Γ variables, or explicit evidence, and each
is resolvable; a `GammaVar` must match an entry in Γ, and certificates do not provide assumptions; ③
after applying `subst` to the rule pattern, it is identical to `conclusion` (equality is decided
purely according to §12.1); ④ the `conclusion` of the last step is identical to the conclusion of
`proof`. If any check fails, the result is `Unproven`, with the failing step identified; a
producer's `unsat` does not bypass these four checks.

A `ProducerHint` is only a hint: a producer may attach it to a candidate certificate (for example,
an SMT-LIB script, model, or tactic trace), but the kernel neither executes it nor treats it as a
rule; the hint only serves to explain "how to complete the candidate into inspectable `steps`". If
completion fails, the result remains `Unproven`.

#### 4.3 After Unproven: Supply Explicit Evidence (Proof Functions Are First-Class)

When the kernel returns `Unproven`, the diagnostic must suggest **supplying evidence** and
distinguish "cannot compute" from "does not hold" (see the diagnostic shape in §12.3). Legal forms
of evidence are treated as "first-class"—they are proof terms in the unified term world:

- **Proof function**: a YaoXiang function whose return type equals the proposition to be proved.
  Elaboration converts it into a core proof term; `EvidenceRef::ExplicitProof(ProofTerm)` carries
  that term, and `AstNodeId` is used only for diagnostics. The kernel verifies it by the same
  mechanism used to verify `add(a, b): Int`. During migration, Bool execution forms are permitted,
  but the signature must register trust assumptions and a migration list; new code must return a
  proof term for the proposition.
- **axiom library entry**: an axiom registered in the signature, `EvidenceRef::LibraryAxiom`.
- **proof library entry**: a named proof (reusable, unit-testable, and carrying a manifest hash),
  `EvidenceRef::LibraryProof`.
- **Existing kernel certificate**: a certificate already `Proved(checked)` under the same
  `signature_hash`, reused directly or as a premise.
- **Change signature / add axiom / write translation term**: follow the three cross-signature paths
  in §4.1, explicitly register the result, and run `check` again.

```text
命题    = 类型（统一项世界里的 Proposition）
证明    = 程序（该类型的一个值，即 core proof term / Certificate 的 steps）
验证    = Kernel::check(Γ, proof, proposition, signature)
信任    = 该签名被本次编译采用 + 证明逐步可重放；不来自求解器
```

If a candidate certificate produced by SMT/tactics/proof search cannot be completed into `steps`,
fall back to `Unproven`—the programmer supplies explicit evidence or asks the producer to try
another search path. No AI is needed, no export to Coq is needed, and no new concept is needed.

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
evidence (a first-class proof term) → the kernel verifies it under the signature.** The whole
process is a smooth gradient—the producer handles easy certificates and leaves the difficult
reasoning to the programmer.

#### 4.4 Layered Dependencies Within the Pipeline

The producers above share the same `Kernel::check` interface, but there is an orchestration order.
Type equality is a prerequisite for all subsequent analysis; ownership/token checks depend on type
information; refinement-predicate verification depends on the results of the preceding two layers.
The compiler orchestrates the layers in order, and expressions that fail at a lower layer do not
proceed to higher layers, avoiding wasted search budget on programs with type errors. **The
conclusion of every layer must still be verified by `check`; layer ordering merely determines which
candidate certificate is requested from the producer first.**

```
编排顺序（同一内核，分层调度）
├── 第 0 层：类型等式（T1 == T2）
│   └── 内核直判规则（defeq）→ 产出候选证书 → check
├── 第 1 层：所有权/令牌冲突
│   └── 流敏感活性事实 → 产出候选证书 → check
└── 第 2 层：精化谓词/霍尔蕴含
    └── producer（Γ 证据 / proof library / SMT 搜索）→ 候选证书 → check
```

Every layer still returns `Proved/Disproved/Unproven`, sharing the same interface, the same
`signature`, and the same budget system.

### 5. Unification of the Three Layers of Functions

| Layer                  | Execution time | Input      | Output | Example                                        |
| ---------------------- | -------------- | ---------- | ------ | ---------------------------------------------- |
| Value-level function   | Runtime        | Value      | Value  | `add: (a: Int, b: Int) -> Int = a + b`         |
| Type constructor       | Compile time   | Type/value | Type   | `List: (T: Type) -> Type = { data: Array(T) }` |
| Compile-time predicate | Compile time   | Value      | Type   | `Positive: (x: Int) -> Type = { x > 0 }`       |

All use the same `name: type = value` syntax. Compile-time predicates and type constructors follow
the same compile-time proof pipeline—`{}` is the proof space.

### 6. Loops: Floyd-Hoare Verification-Condition Generation

Loops do not need separate `: Invariant(...)` or `: decreases(...)` annotations. Compile-time
predicate type annotations on variables define Floyd-Hoare-style assertions—the compiler generates
verification conditions from the type annotations, and the proof pipeline decides them.

The core mechanism: a loop invariant `Inv` is the conjunction of refinement constraints at the loop
head that are **affected by the loop body**. Let the set of variables assigned in the loop body be
`W`: `Inv` includes the refinement constraints of every variable that remains in scope at the loop
head and either belongs to `W` or has free variables that intersect `W`; constraints on other
variables are unaffected by the loop and remain usable as usual. The compiler generates one
verification condition for every exit from the loop body:

| Exit                                                         | Verification condition                              | Meaning                                                       |
| ------------------------------------------------------------ | --------------------------------------------------- | ------------------------------------------------------------- |
| Back edge (normal end of body, `continue`)                   | `Inv ∧ cond ⇒ wp(path reaching the back edge, Inv)` | Inductive step: the invariant holds again after one iteration |
| `break` (refined variables remain observable after the loop) | `Inv ∧ cond ⇒ wp(path reaching break, Inv)`         | The invariant holds when exiting early                        |

`wp(s, Q)` is the weakest precondition of statement `s`. The assumption set after normal loop
termination is `Inv ∧ ¬cond`; `return` exits the function, and the return-site obligation is decided
using the local assumption set at the `return` program point.

**`Inv` is not an assumption inside the loop body.** Between two assignments, the invariant may
temporarily fail—this is a prerequisite for verifying multi-variable invariants: after `s += arr[i]`
and before `i += 1`, `s == sum(arr[0..i])` does not hold for the old `i`. The assumption set at each
program point inside the loop body contains only path conditions established in the current
iteration, assignment facts, and constraints unaffected by the loop; obligations for call arguments,
return values, and similar constructs inside the loop are decided using this local assumption set.

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation references i; during initialization i=0, verification: 0 == sum(arr[0..0]) → True
    mut i: UpTo(arr.len) = 0     # Verification: 0 <= 0 <= arr.len → True
    while i < arr.len {
        # The loop body assigns s and i, so Inv = { s == sum(arr[0..i]), 0 <= i <= arr.len }.
        # Back-edge verification condition (one condition for the entire body):
        #   Inv ∧ i < arr.len ⇒ s + arr[i] == sum(arr[0..i+1]) ∧ 0 <= i + 1 <= arr.len
        #   s + arr[i] == sum(arr[0..i]) + arr[i] == sum(arr[0..i+1])   follows from Inv
        #   0 <= i + 1 <= arr.len                                        follows from Inv and i < arr.len
        # Compiler + SMT: linear arithmetic, milliseconds → Proved
        s += arr[i]
        i += 1
    }
    return s  # At this point s: SumUpTo(arr, arr.len), that is, s == sum(arr[0..arr.len])
}
```

A loop invariant is a type annotation on a variable—the programmer writes the type, and the compiler
checks the inductive step. The compiler does not need to "discover" the invariant or "perform
induction automatically"; it generates one verification condition for each exit, then hands it to
the proof pipeline.

**The invariant must be verified over the entire loop body.** Verifying assignments one by one does
not work for multi-variable invariants: it would classify the correct multi-variable update above as
a violation—after `s += arr[i]`, `s == sum(arr[0..i])` should not hold for the old `i`. To accept
correct multi-variable updates, the body must not be reverified assignment by assignment; however,
if it is not reverified, some other criterion must determine whether the invariant is truly
preserved. Otherwise, the following loop body that breaks the invariant would also pass:

```yaoxiang
Inv: (i: Int, s: Int) -> Type = { s == i }

f: (n: Int) -> Int = {
    mut i: Int = 0
    mut s: Inv(i, s) = 0
    while i < n {
        s = s + 5   # Here s ≠ i
        i = i + 1   # At the back edge, s = i + 5 ≠ i
    }
    return s       # The type claims s == i, but in reality s == 5 * n
}
```

The back-edge verification condition `Inv ∧ i < n ⇒ s + 5 == i + 1` does not hold under `s == i`, so
compilation fails with a counterexample. Whole-loop verification does not mean "anything goes in the
loop body" either: if the `sum` loop body above is changed to advance `i` first and then add
`arr[i]` to `s`, the back-edge verification condition becomes `s + arr[i+1] == sum(arr[0..i+2])`,
which likewise cannot be derived from `Inv`.

**Comprehensive example: `max`.** The postcondition in §2 requires evidence at `return`, and that
evidence comes from invariant annotations on the loop variables:

```yaoxiang
NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }
IsMaxUpTo: (T: Ord, arr: Array(T), n: Int, result: T) -> Type = {
    forall j in 0..n: result >= arr[j]
}
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = { IsMaxUpTo(T, arr, arr.len, result) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
    mut i: UpTo(arr.len) = 1
    mut candidate: IsMaxUpTo(T, arr, i, candidate) = arr[0]   # Initially i = 1: candidate >= arr[0] → True
    while i < arr.len {
        if arr[i] > candidate { candidate = arr[i] }
        i += 1
    }
    return candidate   # Inv ∧ i >= arr.len ⇒ IsMax(T, arr, candidate)
}
```

The back-edge verification condition is computed separately for each of the two paths. On the path
where `candidate = arr[i]` is executed, the new `candidate` is greater than the old value, is not
less than any element of `arr[0..i]`, and is not less than `arr[i]`; on the path where it is not
executed, the branch condition gives `arr[i] <= candidate`. On both paths, `0 <= i + 1 <= arr.len`
follows from `Inv` and `i < arr.len`.

#### 6.1 Dependency Tracking: Dependent Types on Mutable Variables

The mechanism above presupposes that the compiler knows that the type annotation on `s`,
`SumUpTo(arr, i)`, references `i`—when `i` changes, the type constraint on `s` changes as well. This
requires the compiler to maintain a **type-dependency graph between variables**.

**Data structure**:

```
TypeDepGraph: Map<VarName, Set<VarName>>
# The key is the depended-on variable, and the value is the set of variables whose type annotations reference it
# Example: { i: {s}, j: {s, t}, ... }
```

**Construction**: when the type checker processes `mut v: Pred(... x ...) = init`, it resolves
free-variable references in the arguments of `Pred(...)`. If the arguments reference a mutable
variable `x` in the current scope, the dependency graph records `x → v`. **`v` itself also counts**:
when the free variables of a constraint include `v` (for example, `b: Positive(b)`), record a
self-loop `v → v`. When a refined variable is assigned, the newly assigned value must satisfy its
own type constraint again—after `mut b: Positive(b) = 1`, writing `b = v` (where `v` is a function
parameter) produces the verification condition `Positive(v)`. Because the current program point has
no evidence for it, compilation fails according to §3.4.

**Trigger**: when a depended-on variable `x` is assigned, the compiler:

1. Finds every variable in the dependency graph that depends on `x` (including `x` itself when there
   is a self-loop)
2. Outside a loop: immediately generates a verification condition for each `v`: "the current value
   of `v` satisfies the updated type `Pred(... x_new ...)`", and sends it to the proof pipeline; any
   result other than `Proved` is a compile error (§3.4)
3. Inside a loop: does not reverify assignments individually; the exit verification conditions
   described at the beginning of this section provide uniform coverage. Here, the dependency graph
   only answers the question "does this loop need to generate an invariant verification
   condition?"—if a variable assigned in the loop body appears among the free variables of a
   refinement constraint (including the constraint's owning variable), a verification condition is
   generated

**Combined dependencies**: a variable may depend on multiple variables. A type annotation
`{ v: Int; v == x + y }` depends on both `x` and `y`—a change to either triggers re-verification.

**Relationship to the proof pipeline**: dependency tracking is the trigger for VC generation, not an
independent verification mechanism. It answers "when must a VC be generated?", whereas the proof
pipeline answers "does the VC hold?". Assignment order in a loop body is decided by the exit
verification conditions (see the two counterexamples at the beginning of this section), not by
individual re-verification.

### 7. Termination Checking and Layered Static Verification

**Layers are enabled on demand (`--verify=l0|l1|l2`)**:

| Level          | Name                               | Coverage                                                                                                                                                                                                                                                                                                            | Z3 overhead |
| -------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| `L0`           | Fast checking                      | Ordinary type and ownership-structure checking; skips refinement-predicate proofs, termination proofs, and SMT cutting of ownership back edges                                                                                                                                                                      | Zero Z3     |
| `L1` (default) | Lazy refinement + explicit measure | Invokes Z3 only when a module contains refinement constraints, an explicit `Terminates(m)`, or a cross-loop borrow guard requiring precise decision (`smt_cut`); ordinary straight-line code and regular loops require no Z3; an unannotated `while` loop with refined variables does not implicitly report `E4021` | On demand   |
| `L2`           | Strict verification mode           | On top of `L1`, enables fully automatic termination proofs for `while` loops whose measure variables have refinement annotations (strategies 1–4; supports loop-invariant pure read-only length calls such as `list.len(nums)` / `nums.len()`); an unprovable loop reports `E4021`                                  | On demand   |

Two consequences follow:

- **Loops**: a bare `while` does not enter termination checking; the default `L1` level checks only
  loops with an explicit `Terminates(m)`; at `L2`, `while` loops whose measure variables have
  refinement annotations (such as `i: UpTo(n)`) enter automatic termination proving.
- **Recursion**: functions with an explicit `Terminates(m)` annotation are checked at both `L1` and
  `L2` to ensure that the measure strictly decreases and is well-founded at every recursive call
  site (violations report `E4022`).

The `L2` automatic termination prover first explores measures automatically and accepts a loop when
it can prove one. If exploration fails and no measure was supplied explicitly, compilation fails.
Automatic exploration runs only at `L2`: `L1` verifies only explicit `Terminates(m)`, and `L0` skips
termination proofs. There is no **annotation-syntax** escape hatch—the measure and termination
proposition are written in type position, with no new `decreases`-style syntax. See §6.9 for the
measure and explicit fallback forms.

#### 6.1 Design Principles

The compiler automatically extracts the information needed for termination proofs from two places:

1. **Variable type annotations**: bounds in refinement types (for example, `UpTo(n)` supplies the
   upper bound `n` and lower bound `0`)
2. **Loop-body operations**: the operations applied to variables on each iteration

The compiler tries four measure-synthesis strategies in priority order and stops as soon as one
succeeds. The four strategies form a **restricted template sequence for measure exploration**. Their
input consists of refinement constraints (all of strategies 1–4 start from "a variable with a
bounded type"), not "code evaluated at compile time"; they are the automatic and manual faces of the
same explicit measure described in §6.9.

**The four strategies only propose candidate measures; there is only one set of acceptance
obligations.** Regardless of which strategy produced the candidate, what must be proved is always
the same thing: when the loop condition holds, the measure is nonnegative, and on **every path
through the loop body that reaches the back edge**, the measure strictly decreases (paths are
enumerated over branches in the body, and each path's guards supply its branch conditions). When an
assignment occurs inside a conditional branch, only paths that pass through that branch obtain a
decrease from that assignment; paths that do not pass through it must satisfy the same measure by
other grounds, and no path may be omitted. Therefore, in strategies 3 and 4, "decreases every time"
means that it decreases on every path, not merely that the assignment appears somewhere in the loop
body:

```yaoxiang
while i > 0 {
    if c { i = i - 1 }   # On the path where c is false, i is unchanged: no measure based only on i decreases
}
```

The example has no provable measure (the loop does not terminate when `c` is always false), so both
automatic exploration and an explicit measure can only end in "termination cannot be proved."

> **Measure exploration is exploration, not inference.** Exploration enumerates only templates
> (linear rank, violation count, bounded patterns, multiplicative scaling) and does not guarantee
> that a solution exists—general measure inference is generally undecidable (it reduces to the
> halting problem). Cases outside the templates must therefore be handled by having the programmer
> explicitly provide a measure (§6.9); otherwise, compilation fails.

#### 6.2 Strategy 1: Automatic Synthesis of a Linear Rank Function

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
bounded type annotation. This includes `i += const`, `i -= const`, and interval-contraction patterns
such as binary search:

```yaoxiang
# Binary search: low = mid + 1 or high = mid
# The measure high - low strictly decreases on both paths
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

> ⚠️ **Current status: experimental strategy; whether to include it will be decided during Phase 3
> implementation according to practical feasibility.** This strategy works for adjacent-swap
> operations (bubble sort, insertion sort) but cannot automatically prove non-adjacent operations
> (quicksort partition, heap-sort sift-down). See the table below for coverage boundaries. If Phase
> 3 validation shows that it is infeasible, the strategy will be removed or deferred to future work.

The core insight: **user-written specifications are material for compiler reasoning.** The compiler
does not need to hard-code "what sorting means"—it reads the definition of `Sorted` and
automatically extracts a measure from it.

```
输入：
  目标类型：Sorted(arr) = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }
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

| Algorithm      | Operation pattern | Can Strategy 2 prove it? | Reason                                                 |
| -------------- | ----------------- | :----------------------: | ------------------------------------------------------ |
| Bubble sort    | Adjacent swap     |            ✅            | violation_count strictly decreases with each swap      |
| Insertion sort | Adjacent move     |            ✅            | Each shift eliminates one violating pair               |
| Selection sort | Non-adjacent swap |            ❌            | A single swap may increase violation_count             |
| Quicksort      | partition         |            ❌            | Non-adjacent swaps do not guarantee monotonic decrease |
| Heap sort      | sift-down         |            ❌            | Tree operations make violation_count non-monotonic     |

**Complementary strategies**: for quicksort, the contraction of the `low < high` interval can be
covered by strategy 1 (linear rank function)—the outer partition recursion halves the interval each
time. Strategies 1 and 2 are complementary and together cover the termination of most practical
algorithms. However, generalizing strategy 2 (non-adjacent operations, tree operations) remains an
open problem.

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

#### 6.4 Strategy 3: Bounded Increasing/Decreasing Patterns

For `v += const` (a positive constant), when the variable has an upper-bound type annotation, the
measure `upper_bound - v` decreases by `const` each time, with lower bound 0. This is a degenerate
case of strategy 1, which the compiler handles first as a fast path.

Precondition: the assignment executes on every path through the loop body that reaches the back edge
(see the acceptance obligations in "6.1 Design Principles"). An `v += const` inside a conditional
branch is not covered by this strategy.

#### 6.5 Strategy 4: Multiplicative Scaling Measure Templates

For `v *= const` (where `const > 1`), when the variable has lower- and upper-bound type annotations,
the compiler uses the built-in logarithmic measure template `ceil(log_const(upper/v))`, which
decreases by 1 with each multiplication by `const`.

This likewise requires the multiplication to execute on every path through the loop body that
reaches the back edge.

```yaoxiang
mut i: Positive(i) = 1
while i < n {
    # The compiler automatically derives the measure ceil(log₂(n/i)), decreasing by 1 with each multiplication by 2
    i *= 2
}
```

#### 6.6 Separation of Termination and Correctness

Termination proving and correctness proving are independent:

- **Termination**: the four strategies above automatically prove that the loop exits after finitely
  many steps; if exploration fails, the programmer supplies a measure in type position (§6.9)
- **Correctness**: whether the loop body makes progress toward the target type is checked by the
  compile-time proof pipeline through verification conditions

If both pass, compilation succeeds. If termination is proved but correctness fails, there is a
compile error + counterexample. If correctness is proved but termination cannot be proved,
compilation fails and identifies the variable or operation that could not be analyzed. If both fail,
compilation reports both failure reasons separately.

#### 6.7 Termination Checking of Recursive Functions

For recursive functions with refined signatures, the compiler checks that the arguments decrease at
every recursive call site:

```yaoxiang
gcd: (a: NonNegative(a), b: NonNegative(b)) -> Int = {
    if b == 0 { return a }
    return gcd(b, a % b)  // The compiler explores: the well-founded-order measure of (b, a % b) decreases → termination
}
```

Argument decrease is the strongest automatic path (structural recursion). If exploration fails, the
programmer explicitly supplies a measure in type position (§6.9).

#### 6.8 Hard Boundary

For `i = f(i)`, where `f` is not invertible, does not close the domain, and preserves no
monotonicity—automatic termination proving is mathematically impossible. Compilation fails:

> This loop cannot be proved to terminate automatically. The loop variable depends on the
> unanalyzable function `f`. Use an iteration pattern that the compiler can analyze, or bind a name
> to the loop and provide a measure in type position (§6.9).

Static proof failure is an expected capability boundary. Code that cannot be proved statically safe
must not pass compilation. Even when an explicit measure is provided, a certificate verified by
`Kernel::check` must be supplied for each of decrease and well-foundedness—an incorrect measure is
rejected with a counterexample. A person can fail to prove a property, but cannot prove it
incorrectly.

#### 6.9 Explicit Measure: `Terminates`

When automatic exploration cannot find a measure, the programmer writes the measure in **type
position**—using the same mechanism as `Positive(b)` and `IsMax(T, arr, result)` (a predicate
application), with no new syntax:

```yaoxiang
// Measure: an ordinary function that is unit-testable, reusable, and absent from runtime
gcd_measure: (a: Int, b: Int) -> Int = { b }

// The termination component grows on the function's own type position
gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}

// Loop: the binding name is the anchor, and the measure obtains values from names in scope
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
tail expression, and the binding name `acc` provides the anchor. The loop can therefore be referred
to, eliminating the "anonymous construction cannot be referred to" corner case.

> **The body tail must provide a value**: the loop's value = the value of the loop-body block
> (§2.9), and the block's value = the tail expression. If the body tail is an assignment statement
> (such as `{ i = i + 1 }`), the block's value is `Void`, and `return acc` returns `Void` from
> `-> Int`, so the types do not agree. This example therefore explicitly writes `i` as the body
> tail. This does not change the measure's semantics—the measure `n - i` is a **state expression**,
> independent of the loop's value type.

**`Terminates` is a built-in predicate**, at the same level as `Int` and `Never`. It is the only
predicate **for which the compiler writes the function body**—its assertion ("the measure strictly
decreases at every recursive call site/loop back edge") is embedded in the computational structure.
Because user-written predicates cannot refer to a function body or loop body, it cannot be expressed
using the predicate-definition syntax in the "Syntax" section. The built-in surface is thus limited
to this one name.

**Arity**. `Terminates(FnType, m)` and `Terminates(m)` are two arities of the same predicate, not
two different constructs:

| Form                    | Anchor                         | Use                                                           |
| ----------------------- | ------------------------------ | ------------------------------------------------------------- |
| `Terminates(m)`         | Name of the containing binding | Self-recursive functions and loops—the default form           |
| `Terminates(FnType, m)` | Explicit function type         | Cases such as mutual recursion where the anchor is not unique |

In essence, they are the same: a termination obligation always applies to "the computation annotated
in the type position where the refinement resides."

**A measure does not constrain the return type.** A measure may be an expression of any type (it
need not be a natural number); "strict decrease" is then determined by the well-founded order
available for that type. Whether the measure is well-founded (for example, whether an `Int` return
satisfies `>= 0`) is an **independent obligation**, just like the decrease obligation, and is
likewise handled by having the producer produce a candidate certificate and submit it to
`Kernel::check` for verification. **Both obligations must be `Proved`**: if either is disproved,
compilation fails with a counterexample; if either cannot be proved, compilation fails and the
diagnostic includes a direction for checking it (whether the lower bound of the measure holds,
whether recursive arguments really move in that direction). If only a measure is written but its
well-foundedness cannot be proved, "termination" is merely an unproved assertion and must be
reported as `Unproven` under §12.2; it must not be silently accepted. On platforms where the solver
is unavailable, an undecided obligation is likewise treated as unprovable.

**Relationship to automatic exploration**: an explicit measure is the producer's input after
exploration fails; it does not open a separate pipeline. Once the measure is supplied, the producer
still produces candidate certificates and submits them to the same `Kernel::check` to verify
decrease and well-foundedness; if either fails, compilation fails with a counterexample.

See
[RFC-027a: Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md)
for obligation generation, the decision pipeline, diagnostic directions, and measures for mutual
recursion (SCC).

### 8. Certificate Producers: SMT / Tactics / Proof Search Are All Untrusted

SMT solvers, tactic scripts, and proof-search processes all play the same role in this design:
**certificate producers**. They are untrusted: the compiler does not treat their return values as
proofs, but only as hints for "finding a candidate certificate." The only trusted component is
`Kernel::check(Γ, proof, proposition, signature)` (§4).

#### 8.1 Trust Model

- **The kernel is the verifier**: `check` replays the steps of `proof` according to
  `signature.rules` (§4.2) and verifies that every `GammaVar` matches an entry in the input Γ. It
  does not invoke a solver, parse `unsat`, or read producer logs.
- **The producer is the searcher**: given Γ, `proposition`, and `signature`, the producer makes a
  best effort to provide a core proof term or `Certificate`. Whatever it returns or claims does not
  constitute `Proved`.
- **Forbidding `Unsat ⇒ Proved`**: `unsat` says at most that "no countermodel was found under the
  producer's own translation and theory." It is not a proof and does not guarantee that the `proof`
  steps exist. Mapping `unsat` directly to `Proved` outsources the trust root to the solver and
  directly conflicts with the pure-function kernel in §4. **This RFC explicitly forbids that
  mapping.**
- **`sat` is not sufficient for `Disproved` either**: `sat + model` is only a candidate
  counterexample supplied by the producer; it must become a disproof certificate that
  `Kernel::check` can decide (replayed under the signature's disproof rules, or computed by a
  kernel-direct rule showing that "the two sides differ after normalization"; see §12.1) before
  producing `Disproved(model)`; an unconfirmed model returns `Unproven`. Translation distortion (for
  example, the fidelity issue for integer literals in issue #561) can cause `sat` to carry a false
  model, and trusting it blindly would falsely reject valid programs.
- **`unknown` / timeout / budget exhaustion ⇒ `Unproven`**: the diagnostic carries the unsolved
  proposition, reason, and evidence-supplementation hint (§12.3), and must not be downgraded to an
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

Producers may run in parallel, may be cached, and may switch backends; none of these freedoms
changes the requirement to "submit a replayable certificate." SMT-LIB 2.6 remains the translation
target (an ISO standard supported natively by Z3, CVC5, MathSAT, and Yices); Z3 is the default
backend, CVC5 is the alternative, and the choice is made at compile time—**SMT-LIB is an input
format for producers, not a trust boundary**. There is no "generic solver abstraction layer" and no
"generic producer abstraction layer": the producer's output contract is "submit a core proof term or
`Certificate`."

#### 8.3 From `unsat` to a Valid Certificate: Translation-Rule Registration

For `unsat` to become useful, the producer's theory must first be folded into rules registered by
`signature`. For example, the linear-arithmetic fragment registers a set of `linarith` rules
(including their applicable sorts and premise shapes) in the `manifest` of a `kind=Axiom` library in
`libraries`; the SMT-LIB `unsat` result is expanded by a **proof-producing adapter** into a sequence
of `ProofStep`s for those rules and then submitted to `check`. The adapter is itself an untrusted
producer: its steps are still replayed one by one. The proof format (Alethe or a proprietary step
format) is left to the implementation round; the kernel recognizes only rules registered in the
signature.

This requirement turns "trusting Z3's `unsat`" into "trusting that the `linarith` rules are
registered in the signature and that the certificate can be checked step by step." Translation bugs
are no longer left to the hope that "some other test will expose them"—if they produce a certificate
with missing steps or incorrect rules, `check` immediately returns `Unproven`. An `unsat` result for
an unregistered theory must never enter the `Proved` path.

**Translation fidelity is a prerequisite obligation of the producer.** The SMT-LIB encoding of every
operator must have the same semantics as the language's evaluation semantics for all inputs. Rule
registration and certificate replay guarantee only that "the rules are used correctly"; they cannot
guarantee that "the proposition was translated correctly." For example, consider the predicate
`{ a >= a / 2 }`, whose path condition is `-1 <= a <= 0`. In the language, `-1 / 2 = 0`, so
`-1 >= 0` is false; in SMT-LIB, integer `div` is Euclidean division, so `-1 div 2 = -1` and
`-1 >= -1` is true—the "true" result obtained under the SMT encoding is false under the language's
semantics. Therefore, each operator's encoding is pinned by dual testing: the same set of values
must produce identical results under compile-time evaluation and SMT evaluation. An operator whose
semantics differ from SMT-LIB must either be explicitly rewritten into a fragment covered by
registered rules or be marked as not translated—obligations containing that operator return
`Unproven` and must not be approximated with a "similar SMT-LIB operator." The semantics of integer
`/` and `%` for negative operands are specified by SPEC; until SPEC defines them, they are operators
that are not translated.

Before the proof-producing adapter is implemented, a **conservative degradation** is permitted:
arithmetic fragments use kernel-direct rules (structural equivalence, constant folding,
βδι-reduction) and registered proof-library entries; a producer's `unsat` is attached only as a
`ProducerHint` to the candidate proof and does not independently trigger `Proved`. Every missing
certificate yields `Unproven`; the degradation scope, duration, and user-visible diagnostics must be
documented, and D-class behavior changes require adjudication.

#### 8.4 Budget (The Producer's, Not the Kernel's)

Budgets constrain the producer's search; they do not constrain the correctness of `check`—`check` is
deterministic replay, and its step count is determined by the certificate's length.

| Budget dimension               | Default    | Description                                                                    |
| ------------------------------ | ---------- | ------------------------------------------------------------------------------ |
| Search steps                   | 10,000     | Maximum number of producer solve/search steps; exceeding it returns `Unproven` |
| Time                           | 100ms      | Maximum search time per obligation                                             |
| Quantifier instantiation depth | 3          | Depth of nested quantifiers in the producer's translation                      |
| Certificate replay steps       | Hard limit | Maximum `steps.len()` for `check`; exceeding it ⇒ `Unproven`                   |

Exceeding the budget returns `Unproven`, resulting in a compile error + predicate location + a
one-line budget summary (§12.3). There is no degradation, no runtime check, and no silent pass.
Dependent-type pre-reduction (`factorial(5) → 120`, `append([1,2],[3]) → [1,2,3]`) uses
kernel-direct rules and consumes no producer budget.

The producer search budget and the kernel replay-step limit are independent: the kernel
deterministically replays according to certificate length and does not scale with the producer
budget; exceeding the replay-step limit likewise returns `Unproven`.

#### 8.5 Relationship to the Three-Valued Result, Γ, and q Erasure Reads

Constant-equality facts in `Γ` (§12) are Γ facts available to the producer; q is an
erasure/ownership read (011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings
retires, while the `n: N` pin remains; `q=0` evidence is no longer an independent `EvidenceRef`
source. "Path conditions are background knowledge" in §3.5 is refined here to "path conditions are
the signature's local Γ context, passed to `check` together with the input Γ"; certificates do not
carry a `context` field.

#### 8.6 wasm and Backend Differences

Under wasm, where Z3 is unavailable (SMT code is excluded by `cfg(not(target_arch = "wasm32"))`),
the producer has one fewer search path and degrades to `Unproven` (conservative and less
permissive). This is unrelated to "whether the signatures agree": under the same `signature`, native
has one more producer candidate and wasm has one fewer, while `Kernel::check` behaves identically.
The existing native/wasm difference table (§Open Questions) is now interpreted in terms of "producer
availability" rather than "decision precision."

Programmers do not need to know that SMT exists. The mental model is: **if the compiler can verify a
proof under the current signature, it accepts the code; otherwise, it reports Unproven and suggests
supplying evidence—if the automatic producer cannot find one, write a proof function (a first-class
form of explicit evidence) and let the kernel inspect it.**

#### 8.7 Acceptance Tests

R-22 has four groups of acceptance tests:

- **Adversarial tests**: forged Γ assumptions, forged `GammaVar`, forged `unsat`, false models,
  unregistered axioms, cross-signature reuse, unknown `space`, and incorrectly typed proof
  functions;
- **Mutation testing**: deleting any check (Γ membership, signature hash, final conclusion, or
  counterexample confirmation) must make the corresponding test fail;
- **Regression**: old accepted programs + corpus differencing; D-class changes regenerate the
  baseline in the same commit;
- **Scope/diagnostics**: the three elements of `Unproven` (proposition/reason/location), verifiable
  `Disproved` counterexamples, and a one-line budget summary.

Acceptance goal: zero false acceptances; permanent red-state cases cover all the above entry points;
native and wasm produce the same conclusion under the same signature.

### 9. Composition of Compile-Time Predicates

Compile-time predicates are functions that return a Type, and composition is implemented naturally
through function composition:

```yaoxiang
SortedNonEmpty: (T: Ord, arr: Array(T)) -> Type = {
    Sorted(T, arr) and NonEmpty(arr)
}
```

### 10. Code Examples

The `forall … in …` quantifier body and `{ s: Int; … }` bound-variable body in this section are the
target forms; the current parser does not accept them. For the current status, see "Detailed Design
→ Syntax."

#### 9.1 Division Safety

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b

result = divide(10, 2)   # ✅ The compiler verifies Positive(2) = { 2 > 0 } → True
# result = divide(10, 0)  # ❌ The compiler verifies Positive(0) = { 0 > 0 } → False
```

#### 9.2 Array-Access Safety

```yaoxiang
InBounds: (idx: Int, arr: Array(T)) -> Type = { 0 <= idx and idx < arr.len }

get: (arr: Array(T), idx: InBounds(idx, arr)) -> T = arr.data[idx]

arr = Array(Int)(1, 2, 3)
x = get(arr, 1)   # ✅ The compiler verifies InBounds(1, arr) = { 0 <= 1 and 1 < 3 } → True
# y = get(arr, 5)  # ❌ The compiler verifies InBounds(5, arr) = { 0 <= 5 and 5 < 3 } → False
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

#### 9.4 Loops: Compiler-Generated VCs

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

### 11. dispatch Dispatch Pipeline: Unified Dispatch Between Compile Time and Runtime

**Implementation status**: automatic dispatch (`dispatch`) is not implemented, and the current
compiler has no Runtime mode. All runtime free variables are currently treated in CompileTime
mode—if they cannot be proved, compilation fails (§3.4), and no runtime check is inserted. Runtime
mode in this section and in "Runtime Representation" and "Backward Compatibility" is a design goal,
not current behavior.

`assert` and `Assert` are two sides of the same refinement-type primitive. The dispatch pipeline
`dispatch` automatically chooses between compile-time proving and a runtime check according to
**whether the predicate's free variables are accessible at compile time**:

| Criterion                                                                                  | Mode            | Behavior                                                                                                                                                                    |
| ------------------------------------------------------------------------------------------ | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| All free variables are known at compile time (generic parameters, compile-time constants)  | **CompileTime** | Enter the proof pipeline: producer submits a candidate proof term/certificate → `Kernel::check` → Proved erases / Disproved is a compile error / Unproven requests evidence |
| Some free variables come from runtime (function parameters, external input, mut variables) | **Runtime**     | Insert a runtime check and inject refinement facts into the flow-sensitive assumption set Γ; runtime Bool checks do not enter certificates                                  |

**Key point**: "cannot decide" and "disproved" are two different outcomes. In CompileTime mode,
Unknown requires proof (with no silent degradation); in Runtime mode, the proposition has no truth
value at compile time—no prover, however strong, can produce an always-true proof for "the user
might enter a negative number," so a runtime check is the only sound choice. Runtime checks are
value-level behavior, do not enter certificates, and do not replace kernel proofs.

### 12. Flow-Sensitive Assumption Set Γ: Strongest-Postcondition Propagation

The compiler maintains a flow-sensitive assumption set Γ that tracks the propositions known to hold
at every control-flow point.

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

**Branch merging**: when IF/ELSE or match branches are merged, Γ is the intersection of the
branches' assumptions. Only propositions that hold on every path are carried out of the branch.

**Equality bridge (Γ equality facts)**: constant-equality facts in Γ are background knowledge for
elaboration and type equality. Within the guard branch of `if y == 42 { f(y)(y) }`, Γ records
`y == 42`, and the call is checked using the existing path for `f(42)`; the verification condition
`{y == 42} ⇒ {y ≡ 42}` uses the existing entailment decision. q is an erasure/ownership read (011c
§5.6): the call-side `q=0` evidence obligation for ordinary bindings retires, while the `n: N` pin
remains; Γ facts are passed to the kernel with the input Γ, and certificates do not carry `context`.

#### 12.1 Definition of Equality (defeq)

This section was added by RFC-039: the equality bridge above provides Γ equality facts; q is handled
according to 011c §5.6. This section completes the definition of equality itself, the role of
Unproven in type equality, and the diagnostic shape.

Equality is the sole equivalence relation on types. It is defined by exactly one rule: after each
side is normalized, the two sides are **identical**.

- **Normalization** consists of three kinds of reduction: δ unfolds type aliases and definitions; β
  reduces type families and dependent-type applications; ι normalizes literal types—the identity of
  a literal type is determined only by its value, and source spelling is irrelevant (`03` and `3`
  are the same type).
- **Identity** is fully structural: type constructors have the same names, and arguments are
  identical one by one. Equality does not read cache keys or rendered text, and does not perform any
  reasoning about refinement predicates.
- **Subtyping is an independent relation**: `A <: B` is decided by the subtyping rules; `A <: B` and
  `B <: A` both holding does not define equality. Bidirectional subtyping would mix covariance and
  interface duck-typing rules into equivalence, polluting the distinction between "assignable" and
  "equivalent."
- **Different predicates on `Refined` ⇒ Unproven**: when the base types are the same but the
  predicates differ, the compiler returns Unproven, not Disproved. Predicate equivalence belongs to
  the assumption-set Γ layer (the equality bridge above and the subsequent Γ equality rules); before
  that layer is implemented, the compiler can only say "cannot decide."

The failure modes of equality are consistent with the three-valued algebra in §4.1: both sides
normalize successfully and are identical ⇒ `Proved`; both sides normalize successfully but differ ⇒
`Disproved`; either side fails to normalize ⇒ `Unproven` (budget exhaustion or capability boundary).
**Reduction failure does not produce `Disproved`**—being unable to compute does not mean inequality.

Equality is a pure decision: it does **not** bind type variables, and a successful decision is
accepted without leaving an instantiation. Decision points (assignment, arguments, return positions)
use unification first; after unification fails, equality may be used, but the partial bindings
produced by the unification attempt must first be rolled back. Without rollback, an attempt judged
non-equivalent leaves bindings behind and contaminates subsequent inference.

#### 12.2 Unproven ≠ False: Placement in Type Equality

The three-valued algebra in §4.1 applies to every obligation point, and type equality is one of
them. This section applies "Unproven ≠ False" to that layer.

- When an obligation point returns `Unproven`, the compiler **must** report a compile error and must
  not accept the code. The diagnostic must suggest supplying evidence: in the refinement domain,
  write a proof function or reference a proof library entry (§4.3); in the equality domain, provide
  a normalizable form; changing the signature or adding a bridging axiom follows the three
  cross-signature paths in §4.1.
- `Unproven` and `Disproved` must be distinguishable: `Disproved` carries a counterexample (a
  concrete assignment or two non-equivalent sides), while `Unproven` carries the unsolved
  proposition and its reason. Rendering `Unproven` as "does not hold" is an incorrect report.
- `Unproven` **must not** be downgraded to an internal compiler error (E8001). E8001 denotes only an
  internal consistency failure of the compiler; budget exhaustion and capability boundaries are
  boundaries of the compiler's reasoning ability and belong to user-facing diagnostics (RFC-013,
  "Message Quality Specification," section 5).
- `Unproven` **must not** pass silently. When a decision point ends in failure, the user's
  diagnostic must come only from an existing failure path; no second diagnostic path is added, and
  code is not accepted merely because it could not be decided.

#### 12.3 Diagnostic Shape

An `Unproven` diagnostic must carry three elements; without all three, it is incomplete:

- **Unsolved proposition**: renderable proposition text (a refinement constraint, the two sides of
  an equality, or a termination measure);
- **Reason**: a capability boundary (beyond the kernel's inference rules), budget exhaustion, or an
  unbound symbol name—one of these;
- **Location**: source location. A decision point with genuinely no location uses the default
  location, and the reason is documented in an implementation comment.

Budget details are presented as a **one-line summary** (for example, "budget 10000 steps, 10000
steps used"). The complete step count, solver-internal trace, and failure shape go to the verbose
channel or logs, not to default output.

This section formally relaxes "Unproven → compile error + unsolved proposition + budget-consumption
report" in §4.1: the substance is unchanged—the user must still distinguish "cannot compute" from
"does not hold"; only the granularity of the budget-consumption report is relaxed. The rationale is
that a complete step count has no actionable value for the user (who cannot modify the program based
on it) and drifts with implementation details. Restricting it to a one-line summary improves
diagnostic stability and readability, while distinguishability is guaranteed by the "reason" field.

The "evidence-supplementation hint" for `Unproven` belongs in the diagnostic's **reason** field: a
capability boundary explains that it exceeds the current `signature.rules`, budget exhaustion
includes the one-line summary, and an unbound symbol name identifies the name for which evidence is
needed. See RFC-013's draft code table (E4023 / E2031) for the division of responsibility between
general `Unproven` and refinement-specific codes.

### 13. Erasure Model: Proofs/Certificates Are Retained at Compile Time and Erased at Runtime

Four kinds of "erasure" must be distinguished, because they apply to different objects:

| Object                                                                  | Compile time                                                                                                           | Runtime                                                                                          | Basis                 |
| ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | --------------------- |
| `ProofTerm` / `Certificate` (proofs verified by `Kernel::check`)        | Retained: `Proved(checked)` enters the compile-time cache for incremental reuse and Σ construction-obligation checking | Completely erased: no runtime code is generated and no data slot is occupied                     | §4.1, §4.2            |
| `q=0` compile-time value parameters / `n: N` pins / Σ witness fields    | Compile-time values/erasure reads exist; Σ witnesses exist as evidence obligations (§14)                               | Occupy no slots; `CreateStruct` contains only data fields; value-level `b.w` is rejected (E1114) | 011c §5.6, I4/I6, §14 |
| `TypeLevel` type-level terms / indices                                  | Exist as type/index information                                                                                        | Completely erased; absent from the runtime layout                                                | 011c §5.7             |
| Runtime-mode dispatch-inserted Bool checks (design goal, unimplemented) | Value-level checks, not witnesses/certificates                                                                         | Retained: executed at the value level                                                            | §11                   |

**Proofs/certificates are compile-time objects.** Once `check` succeeds, `Proved(checked)` lives
only at compile time: it pins the fact that "this obligation has been verified under
`signature.hash`," and its cache key contains `signature_hash + proposition + proof`, so changing
the signature invalidates it (§4.1). Proofs are neither needed nor permitted at runtime—type-level
proofs have been erased, and `q=0` slots, `n: N` pins, TypeLevel terms, and Σ witnesses likewise
occupy no runtime layout (quantifier reading I4, "complete erasure"; I6, "witness erasure ≠ runtime
check").

**Runtime checks are unrelated to proofs.** When §11 dispatches to Runtime mode, it inserts a
value-level Bool check that checks runtime values; the check is value-level behavior and does not
enter certificates. Retaining it does not violate "proofs are erased at runtime"; the two act on
different objects and do not replace one another: witness erasure, proof erasure, and check
retention.

**Consistent with the unified term world**: propositions, proofs/certificates, `q=0` terms,
TypeLevel terms, and Σ witnesses are all terms in the same compile-time world; erasure follows the
single rule that "compile-time terms do not enter the runtime layout," with no separate rule. See
§14 for how Σ record fields become evidence obligations, how constructors produce proofs, and how
`b.w` is used at the type level. `Proved(checked)` is cached by
`signature_hash + proposition + proof`, and a signature change invalidates it.

### 14. Dependent Record Σ: Evidence Fields, Construction, and Type-Level Use

A Σ dependent record is a **record type** in the unified term world: later fields may refer to the
names of earlier fields. The records in this section are one source of obligations for the §4 proof
kernel—the constructor must provide a proof/certificate verified by
`Kernel::check(Γ, proof, proposition, signature)` for every evidence field; proofs are retained at
compile time and erased at runtime under §13.

This section defines the complete semantics: position rules (§14.1), construction and layout
(§14.2), generics (§14.3), cross-module exports (§14.4), type-level use (§14.5), and immutability
and diagnostics (§14.6). Generics, cross-module use, and type-level use are all defined here rather
than deferred.

#### 14.1 Field Position Rules: The `space` Template Criterion

Suppose the fields of a record declaration `R`, in source order, are `f₀, f₁, …, fₙ₋₁`, and field
`fᵢ` has type `Tᵢ`. The decision has three steps: **first determine `space` (Data / Proof /
TypeLevel), then determine argument position (preceding / self / forward), and finally determine the
field category**. There is no cross-field inference, and categories are not guessed from field
names:

**First step (the `space` template criterion, the sole criterion).** Normalize `Tᵢ`, then take the
instantiated value of the `SortDecl.space` template (§4.1):

- `space = Proof` (`Tᵢ` reduces to a proposition/refinement type/`Assert`/`Terminates`/proof family
  result) ⇒ enter evidence classification;
- `space = Data` (`Tᵢ` is `Int`, `Array`, `Vec`, an ordinary record, or a **data type family
  application**) ⇒ a **data field**, regardless of how many preceding fields it references;
- `space = TypeLevel` (a type-level record/term or index) ⇒ a **compile-time field**, used at the
  type level and erased at runtime; it does not enter the evidence position rules;
- if `space` cannot be resolved ⇒ report an error at declaration time; the kernel and field
  classification read only the resolved three-valued value.

When `Array(Int, n)`'s `n` references a preceding data field, it changes the "length of the data
slot" and does not generate a proof. Classifying it as a witness would erase the buffer from the
runtime layout—the misclassification this section is intended to eliminate. `space` is computed from
templates in `signature.sorts`/library manifests, and `Kernel::check` and field classification read
the same registration; `And(P,Q)`, `ExistsI`, and `Acc` are handled according to the
singleton-elimination criterion in 011c §5.7.

**Second step (position criterion).** This applies only to `Tᵢ = P(a₀,…,aₖ)` with `space = Proof`,
and divides the cases according to where the arguments point:

- If all arguments are **strictly preceding data fields** `fₕ (h < i)`, **compile-time constants**,
  **compile-time value parameters** (q=0 parameters such as the `Rows` and `Cols` of the `Matrix` in
  RFC-011 §4.1 / SPEC §4.3), or **type parameters**, ⇒ the third step classifies it as evidence. A
  compile-time value parameter obtains a concrete constant after instantiation and is counted as a
  compile-time constant (exactly as specified by SPEC §8.3.1); an uninstantiated open term is left
  to be judged `Unproven` at the construction site (§14.3);
- If an argument **is `fᵢ` itself** (a self-referential refinement such as `v: Pos(v)`) ⇒ the third
  step classifies it as a **data field (admission)**: the field is the variable carrying the value,
  and the `Refined` constraint checks only its own value rather than proving facts elsewhere;
- **Forward references** to later fields `fₕ (h > i)`, **references to another evidence field**, or
  **using `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed:
  `P(fᵢ, fₕ)`; pure self-reference `P(fᵢ)` is the admission case in the preceding row, and the two
  are not conflated) ⇒ rejected at declaration time. A `P` whose kind is a data family belongs to
  another category, judged at declaration/instantiation under §14.3.

**Third step (category criterion).** `space=Data` ⇒ data field; `space=Proof` + preceding arguments
(including compile-time value parameters/constants/type parameters) ⇒ evidence; `space=Proof` +
self-reference ⇒ data field (admission); `space=TypeLevel` ⇒ compile-time field (type-level,
erased).

| #   | Form                                                                                                                                                                                                                                             | Classification                                                        | Quantity               | Runtime layout                                                                                                                |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` and all arguments are strictly preceding data fields / compile-time constants / compile-time value parameters / type parameters (positive example `w: Pos(v)`)                                                                     | **evidence / witness field**                                          | `Some(Quantity::Zero)` | Occupies no slot, is absent from `CreateStruct`, and `base` is absent from the runtime layout                                 |
| 2   | `space=Data`: ordinary value types (`n: Int`), data type family applications (positive example `data: Array(Int, n)`), and ordinary records                                                                                                      | **data field**                                                        | `None`                 | Occupies a data slot and appears in `CreateStruct`                                                                            |
| 3   | `space=Proof` but the argument is `fᵢ` itself (self-referential refinement `v: Pos(v)`)                                                                                                                                                          | **data field (admission)**                                            | `None`                 | Occupies a data slot; the `Refined` constraint is checked at the construction site under the existing §3.1 / §3.3 obligations |
| 4   | `space=Proof` but there is a **forward reference** to a later field `fₕ (h > i)`, a **reference to another evidence field**, or **use of `fᵢ` itself as an evidence argument mixed with other fields** (SelfMixed; pure self-reference is row 3) | **Illegal**: rejected at declaration time, with no silent degradation | —                      | Produces no field                                                                                                             |
| 5   | `space=TypeLevel` (type-level records/terms, indices)                                                                                                                                                                                            | **compile-time field (type-level)**                                   | `Some(Quantity::Zero)` | Occupies no slot, is absent from `CreateStruct`, and does not enter the evidence position rules                               |

The five rows are mutually exclusive: row 2 covers all ordinary value types/data families; row 3
covers a proposition family with **pure** self-reference as an admission data field; row 4 covers
proposition families with illegal positions and rejects them at declaration time; row 5 covers
type-level/index compile-time fields. **SelfMixed falls under row 4**: pure `P(fᵢ)` self-reference
is an admission data field under row 3, while `P(fᵢ, fₕ)` mixes self-reference with another field as
an evidence argument and is rejected at declaration time. The two are distinguished by whether the
free-name set is exactly `{fᵢ}`. **There is no path in which "forward references also count as data
fields"**—a forward reference occupies no data slot and does not enter `runtime_field_index`.

**A witness may depend only on strictly preceding data fields.** The arguments of an evidence field
`fᵢ: P(fₕ,…)` must not reference another evidence field, a later field, or `fᵢ` itself as an
evidence argument (pure self-reference is the admission data field in row 3 of the table, while
mixed self-reference is the SelfMixed declaration-time rejection in row 4); the kind criterion for
`P` is given in §14.3. This "space template + strict precedence + data fields only" rule guarantees
that, when the construction site reaches `fᵢ` in declaration order, all arguments already have
compile-time values and the proposition is a closed term that can be submitted to `check`.

**Positive example (evidence) and counterexample (data family):**

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }        // space=Proof

Box: Type = {                            // Positive example: w is evidence
    v: Int,          // f0 data field
    w: Pos(v),       // f1 evidence: P=Pos is Proof, and argument v is a strictly preceding data field => q=0
    z: Int,          // f2 data field; runtime index = 1 (skipping w)
}

Buf: Type = {                            // Counterexample: data is still a data field
    n: Int,                 // f0 data field
    data: Array(Int, n),    // f1 data field: Array is a Data family, n only determines the length, and no proof is generated
                            // Runtime index = 1, occupies a slot, and appears in CreateStruct
}

Admission: Type = {                      // Self-referential refinement: data field, not evidence
    v: Pos(v),              // Proof family, but the argument is itself => admission (row 3 of the table)
}

// Compile-time value parameter used as an evidence argument (RFC-011 §4.1 / SPEC §4.3, §8.3.1)
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    _assert_rows: Assert(Rows > 0),   // Rows is a compile-time value parameter (q=0) => evidence
    data: Array(Array(T, Cols), Rows), // Array is a Data family => data field
}
```

`Matrix`'s `Rows` and `Cols` are compile-time value parameters (which obtain concrete constants
after instantiation). `Assert(Rows > 0)` has `space=Proof` and its argument is a compile-time value
parameter, so `_assert_rows` is an evidence field; `data` references the same compile-time value
parameters, but `Array` is `space=Data` and therefore remains a data field. The criterion in B.2 for
"compile-time value parameters" is consequently explicit: whether it is referenced in type position
(the strength declaration in RFC-011 §4.1), rather than guessing from the field name.

**`base` does not enter the runtime layout**: the `w` in `w: Pos(v)` is the proof of `Pos(v)` and
does not carry an Int value. Its `Refined.base` (`Int`) is merely type information for kernel
equality/normalization and must never cause a runtime slot to be allocated for `w`.
`StructType.fields` uses the separate representation
`Vec<StructFieldInfo>{ name, ty, quantity, is_mut, has_default }`:
`quantity == Some(Quantity::Zero)` denotes a witness and `None` denotes a data field; `None` here
means "data field," not "unresolved."

**Evidence fields must not have default values (source-level rule).** An evidence field has no
runtime value to supply, and the construction view in §14.2 has no argument position for it, so the
form `field: Type = expression` must not appear on an evidence field; `StructFieldInfo.has_default`
is always `false` for a witness. Supplying a default value for an evidence field
(`w: Pos(v) = expr`) is rejected at declaration time (DefaultOnEvidence); it is not silently treated
as a data field with a default and does not enter the constructor's default-value filling.
Data-field default rules (optional at construction / required when no default is provided) apply
only to data fields; the corresponding clauses in SPEC §3.1.1 and §8.3.1 are based on this rule.

Representation-layer interfaces: `ast::StructField.quantity`, `mono::StructFieldInfo.quantity`, and
`ir::TypeDeclField.quantity` are the three corresponding locations; `mono::quantity_is_witness` /
`StructFieldInfo::is_witness` / `is_witness_bearing` are the sole decision functions, and
`mono::runtime_field_index` is the **sole mapping point** from declaration order to runtime data
order (it returns `None` for a witness). Before classification, the `space` lookup reads
`signature.sorts` / `LibraryRef.manifest`, not a second classification table.

#### 14.2 Constructors: Data-Only at the Source Level, Evidence Automatically Synthesized at Compile Time

**The source-level constructor has exactly one form: `Box(v, z)` (data arguments, in declaration
order).** An evidence field **occupies no constructor argument position**—there is neither a form
that passes a witness as a value nor an "evidence argument position"; `Box`'s arity counts only the
data fields `v` / `z`, not `w`. **Evidence does not come from constructor arguments; it comes from a
proof obligation automatically generated at the construction site.** This distinguishes three views:

| View                                                                              | Form        | arity                                                                         | Who produces the evidence                                                                                                                                                  |
| --------------------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source-level / compile-time construction view                                     | `Box(3, 5)` | **compile-time arity = runtime arity = number of data fields (2 here: v, z)** | The construction site automatically generates a `FieldObligation`; the producer submits a candidate `Certificate` → `Kernel::check`                                        |
| Runtime construction view (`translator::synthesize_constructor` / `CreateStruct`) | `Box(3, 5)` | runtime arity = 2                                                             | None: `CreateStruct.operands` contains only data-field local slots `v=3, z=5` (`z` has runtime index = 1, skipping `w`), and `local_count` counts data fields, with no `w` |

The automatic-synthesis path substitutes the compile-time values of strictly preceding data fields
into `P` to obtain a closed proposition. A producer (§8: kernel-direct rules / `Γ` evidence / proof
library / SMT search) submits a candidate proof/certificate, and
`Kernel::check(Γ, proof, proposition, signature)` verifies it; `Proved(checked)` is retained at
compile time and erased at runtime under §13.

**Default values serve data fields only.** Under the source-level rule in §14.1, evidence fields
must not have default values: `bind_args_to_params`'s `optional` list is generated solely from the
`has_default` flags of **data fields**; witness fields appear in neither `param_names` nor
`optional`. `translator::synthesize_constructor`'s default-value filling and `ir_gen`'s
default-field slicing both follow the non-witness field order and never generate a default
expression or zero register for an evidence field. When `Box(3, 5)` omits a data field, the data
field's default/zero value is filled in; omitting an evidence field is not meaningful, because it
has no argument position that could be omitted.

**Explicit evidence is not a constructor argument; it is an independent declaration.** When the
automatic producer cannot submit a verifiable certificate (`Unproven`), the programmer supplies
explicit evidence under §4.3 by writing an **independent proof function** (whose return type equals
the proposition to be proved) or registering a named proof in a `proof library`; these are
referenced by `FieldObligation` as `EvidenceRef::ExplicitProof` / `LibraryProof`; the construction
expression is not rewritten, no `Box(..., proof)` form is added, and no default value is written for
an evidence field (§14.1's DefaultOnEvidence is rejected at declaration time). **Passing one
additional evidence argument at the source-level construction site** (`Box(3, 5, evidence)`) **is
not allowed**: under the six binding rules for argument binding, the extra argument fits no
data-parameter slot and produces an E1010 / E1014-family argument error; it is not silently
swallowed.

A `FieldObligation` must represent both "certificate not yet produced" and "certificate already
verified," so the original `evidence: EvidenceRef` (which could refer only to explicit evidence and
could not hold a producer-synthesized `Certificate`) is split into two slots:

```text
FieldObligation {
    record         : TypeId,
    field          : FieldId,
    proposition    : Proposition,
    evidence_ref   : Option<EvidenceRef>,   // 程序员补的显式证据；自动合成时为 None
    certificate_ref: Option<CertificateRef>,// producer 合成并经 check 的证书；未验证时为 None
    signature_hash : ContentHash,
}
CertificateRef { id: CertId, signature_hash: ContentHash }  // 指向 §13 编译期缓存里的 Proved(checked)
```

The legal combinations are: `(Some(ev), None)` = explicit evidence awaiting replay;
`(None, Some(cr))` = automatically synthesized and verified; `(None, None)` = awaiting producer
search; `(Some, Some)` is illegal (one obligation must not consume two proofs). After `check`
succeeds, `certificate_ref` is written and `evidence_ref` is retained as provenance.

A `FieldObligation` is generated in the refined walk in `checker/refinement.rs`; field binding
reuses `bind_args_to_params` (the six rules for argument binding), and the decision reuses the sole
unit `judge_refined_obligation`. **No value is supplied when proof fails**: under §4.3, explicit
evidence is added or `Unproven` is returned (E2031 /general E4023); there is no such thing as an
incorrectly written witness value.

A self-referential refinement field (`v: Pos(v)`) is a data field: its `Refined` constraint is
decided at the construction site under the existing call-site obligations (§3.1 / §3.3). It does not
produce a `FieldObligation` and does not change `runtime_field_index`.

#### 14.3 Generic Records: Proof-Family Parameter `P` (Kind `T -> Proposition`)

A type is a "parameterized record + **proof-family parameter**." The kind of `P` has the same source
as the `space` template criterion in §14.1: **the result sort must have `space=Proof`**, meaning
that `P` is a proof/type family (a family of propositions); the kind of a data family (a data type
family) does not satisfy this criterion. `T -> Proposition` is kind notation (`Proposition` is an
alias for the `SortSpace::Proof` sort in §4.1), and **it does not appear in source-level type-name
positions**: the `yaoxiang` block below uses the currently parseable form `P: (T: Type) -> Type`,
and the kind constraint is decided at declaration and instantiation rather than being written into
parseable code.

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

// Source-level form: P is a type-level function parameter; the kind constraint (result space=Proof) is explained in the prose
Cell: (T: Type, P: (T: Type) -> Type) -> Type = {
    v: T,            // Data field
    w: P(v),         // Evidence: P is a Proof family, and argument v is a strictly preceding data field
}
```

- **Kind criterion** (prose notation, not source-level syntax): in `P: T -> Proposition`,
  `Proposition` is an alias for the `SortSpace::Proof` sort (§4.1); equivalently, the application's
  result has `space=Proof`. `Array: (T: Type, N: Int) -> Type` has `space=Data`, so passing it to
  `Cell` is a **kind mismatch and is rejected at declaration time** (the parameter declaration's
  kind is `T -> Proposition`; binding a data family is a type error, not a case in which "`w`
  degrades into a data field"; row 2 of §14.1 applies only when a data type family is written
  directly as a field). The multi-argument form `(T, U) -> Proposition` works similarly, with all
  arguments falling on strictly preceding data fields in declaration order.
- `P` and `T: Type` both occupy compile-time parameter positions (q=0, RFC-011 §4.1). When
  instantiating `Cell(Int, Pos)`, `P` is bound to the concrete predicate `Pos` (`space=Proof`), and
  the proposition for `w` becomes `Pos(v)`; the position rules are exactly the same as in §14.1.
  `Cell(Int, Array)` is rejected at declaration/instantiation because of the kind mismatch.
- `P` is not a value parameter and occupies no runtime slot. When `P` is unbound (the generic is
  uninstantiated), the result sort of `w` is still `Proof` (its kind has been declared), but the
  proposition is an open term, so the **construction site returns `Unproven`** (not a
  declaration-time rejection); it is neither silently accepted nor degraded into a data field. After
  instantiation, the decision is rerun under §14.1.
- The evidence decision for a generic record is rerun under §14.1 **after instantiation**:
  `StructType`'s `quantity`, after `substitute` substitutes `P`, remains `Some(Zero)`;
  `mono::substitute` and the Struct arm of `types::solver` propagate the field's `quantity` rather
  than creating a second decision.
- The export of the generic `Cell` carries the kind of `P` (`T -> Proposition` notation) and the
  field-obligation template through `TypeDefPayload` (§14.4); the correspondence between
  source-level `(T) -> Type` and kind notation is given by the decision at
  declaration/instantiation.

#### 14.4 Cross-Module Export: `TypeDefPayload` Carries Proposition/Evidence Slots

When a record containing evidence fields is used across modules, its propositions and evidence slots
must be exported with the type definition, so that the importer does not "re-guess them by field
name." The carrier is `frontend::module::TypeDefPayload`:

```text
TypeDefPayload {
    // …existing fields…
    type_params      : [TypeParam { name, kind }]        // Includes P: T -> Proposition (§14.3)
    field_obligations: [FieldObligation]                 // See §14.2; [] for records without witnesses
    evidence_slots   : [EvidenceSlot {
        field          : FieldId,
        quantity       : Quantity,                       // Always Zero
        proposition    : Proposition,                    // May contain preceding FieldPath references
        evidence_ref   : Option<EvidenceRef>,            // Explicit evidence source; None during automatic synthesis
        certificate_ref: Option<CertificateRef>,         // Reference to a verified certificate; None before verification
        signature_hash : ContentHash,                    // Invalidated according to the signature in §4.1
    }]
    libraries        : [LibraryRef]                      // Libraries referenced by propositions/evidence; carried across module boundaries
}
```

- Export surface: when `checker.rs` constructs `TypeDefPayload`, it fills one `EvidenceSlot` for
  every field whose `quantity == Some(Zero)`; `field_obligations` and `evidence_slots` have the same
  source and are not written separately.
- Import surface: after receiving an `EvidenceSlot`, the importer verifies it using **its own
  current `LogicSignature`**—if the `signature_hash` differs, it follows the three cross-signature
  paths in §4.1 (translation term / bridging axiom / reproofing) and must not directly reuse the
  exporter's `Proved`; any library referenced in `libraries` must appear in the importer's
  `libraries` list, or the result is `Unproven` with a prompt to register the library or write a
  bridge.
- Construction sites in multiple files/modules reuse the same `judge_refined_obligation`;
  cross-module use does not introduce a second decision entry point (RFC-039's prohibition on silent
  channels).

#### 14.5 Type-Level `b.w`: `ConstExpr::FieldPath` + Evidence Term

A witness field may **only be used at the type level** (`b.w` is user-writable type-level syntax, as
discussed at the end of this section); value-level reads are always rejected:

- **Term representation**: `ConstExpr::FieldPath { base: Box<ConstExpr>, field: FieldId }` is a
  field-path term in the unified term world. `b.w` in a type position resolves to
  `FieldPath(NamedVar("b"), "w")`; it denotes the **evidence term** (proof term) corresponding to
  `EvidenceSlot.evidence_ref`.
- **Evidence term**: `EvidenceTerm(FieldPath, EvidenceRef, signature_hash)` is one `EvidenceRef`
  source for a `Certificate` (§4.2), corresponding to the explicit evidence or verified certificate
  in the two slots `FieldObligation.evidence_ref` / `certificate_ref` (§14.2). When `b.w` is used in
  another proposition (such as `Q(b.w)`), the producer uses the `EvidenceTerm` as a
  candidate-certificate premise, and `Kernel::check` replays it under the signature; it is not
  reused if the `signature_hash` differs.
- **Type-level uses**: `FieldPath` may appear in predicate arguments, type-constructor argument
  positions, evidence-term premises for another proposition, and
  `TypeDefPayload.evidence_slots[i].proposition` (indexed by slot). Note: when a `FieldPath` points
  to a witness, it is a **proof-term premise**, outside the data-field arguments—the §14.1 rule that
  "evidence-field arguments consume only strictly preceding data fields" constrains the data
  arguments of `P`; it does not prohibit using the proof term of an earlier evidence field as a
  premise for a new proposition (the latter is replayed through `EvidenceTerm` by `check`). `b.w`
  does not produce a runtime value and occupies no data slot.
- **Value-level rejection**: when `b.w` appears in a value expression (the `Struct` arm of
  `FieldAccess` and the `TypeRef→Struct` arm), report **E1114** (`witness_field_not_readable`).
  `FieldPath` is not a value term, and neither `Evaluator` nor IR generation produces a value for
  it.
- The exhaustive `match` over `ConstExpr` at extension points (`const_eval::substitute`,
  `free_names`, `Display`, the `translate:` family, `proof_execution`, `fold_proof_call_arg`, etc.)
  must handle `FieldPath`; when an evaluator for an unsupported term language encounters
  `FieldPath`, it returns `Unproven` and must not silently treat it as `NamedVar`.

```text
// Design sketch: b.w in a type position resolves to FieldPath + evidence term
// Type-level use: use b.w as an evidence premise
useWitness: (b: Box) -> Type = { Proved(b.w) }   // b.w resolves to FieldPath + evidence term
// Value-level b.w => E1114
```

#### 14.6 Immutability, Erasure, and Diagnostic Codes

- **5A overall immutability**: a record containing any evidence field is wholly immutable—data
  fields must not declare `mut`, must not be assigned, must not be borrowed through `&mut`, and must
  not be the receiver of a write method (including automatic `WriteBorrow`). Otherwise, a witness
  proposition might become invalid because a field was modified, and there is currently no runtime
  check or revalidation; violations report **E1115** (`witness_record_immutable`). Finer-grained
  linearity/uniqueness design is deferred.
- **Erasure**: an evidence field's `quantity=Zero` ⇒ it occupies no runtime slot; `CreateStruct` /
  `GetField` / `SetField` / `resolve_field_index` recognize only the data order in
  `runtime_field_index`; a `Proved(checked)` certificate is retained at compile time and erased at
  runtime under §13; Runtime-mode Bool checks are unrelated to witnesses.
- **Diagnostic-code responsibilities** (each code handles one aspect, with no borrowing of codes and
  no silence):

| Code      | Trigger                                                                                                                         | Meaning                                                                         |
| --------- | ------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **E4018** | An evidence proposition at a construction site is disproved (a counterexample confirmed by `check` / kernel-direct decision)    | Refinement-predicate violation, with counterexample                             |
| **E2031** | An evidence proposition at a construction site is `Unproven` (refinement channel, with the `assigned`/`var`/`constraint` slots) | The refinement constraint cannot be proved; prompt for explicit evidence (§4.3) |
| **E1114** | Value-level read of witness field `b.w`                                                                                         | Witness fields cannot be read at the value level                                |
| **E1115** | `mut` / field assignment / `&mut` / write receiver on a witness-bearing record                                                  | The record is wholly immutable                                                  |
| **E4023** | General `Unproven` outside the refinement channel (for example, unsupported `FieldPath` evaluation)                             | General proof failure, with proposition/reason/location (§12.3)                 |

`ProofFunctionRequired` still uses E4020; the division of responsibility between general `Unproven`
and E2031 is unchanged (§12.3, RFC-013). The **declaration-time rejection list** (aligned item by
item with row 4 of §14.1 and the kind criterion in §14.3) has four categories:

| #   | Rejected form                                                                                   | Description                                                                                                     |
| --- | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` but a **forward reference** to a later field `fₕ (h > i)`                         | Illegal position                                                                                                |
| 2   | **Reference to another evidence field** as an argument                                          | Illegal position                                                                                                |
| 3   | **Use of `fᵢ` itself as an evidence argument mixed with other fields** (SelfMixed: `P(fᵢ, fₕ)`) | Illegal position; pure self-reference `P(fᵢ)` is the admission data field in row 3 of §14.1 and is not rejected |
| 4   | `P`'s **kind is a data family** (§14.3)                                                         | Kind mismatch; type error at declaration/instantiation                                                          |

**In addition, supplying a default value for an evidence field** (`w: Pos(v) = expr`,
DefaultOnEvidence, §14.1 source-level rule / §14.2 construction rule) is also rejected at
declaration time—it has no runtime value to supply and is not silently treated as a data field. Rows
(1)–(3) above are the illegal-position forms in row 4 of §14.1 (item 3 is SelfMixed), and item (4)
is the kind mismatch in §14.3; together, these form the four declaration-time rejection categories.
Default values are an independent field-declaration check and are not counted with the four
categories.

All of these are rejected directly at declaration and do not proceed to construction sites or
silently degrade into data fields. A data type family application with `space=Data` (including
`Array(Int, n)`) and a pure self-referential refinement with `space=Proof` (`v: Pos(v)`, admission)
are both legal data fields. **An uninstantiated generic is not a declaration-time rejection**: under
§14.3, when `P` is unbound, the result sort of `w` is still `Proof` and the proposition is an open
term, so the **construction site** returns `Unproven` (E2031 / E4023); it is neither silently
accepted nor degraded into a data field. The assignment of declaration-time diagnostic codes (a new
declaration-time code or reuse of E1001/E1114/E1092) is left to implementation round D2; this
section defines only the rejection list and semantics and does not reserve code numbers.

## Detailed Design

### Syntax Changes

| Before (RFC-022)                                    | After (this RFC)                                                                                                                                                     |
| --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `//! requires: NonEmpty(n) = n > 0`                 | Compile-time predicate as a parameter type `(b: Positive(b))`                                                                                                        |
| `//! ensures: ExistsMax(result, arr)`               | Return type uses a return-value parameter `-> (result: IsMax(T, arr, result))`                                                                                       |
| `/*! invariant: ... !*/`                            | Compile-time predicate type annotations on variables—Floyd-Hoare invariants                                                                                          |
| `//! decreases: n`                                  | Measure written in the refinement-type position (`Terminates`); the compiler explores automatically first and requires an explicit measure only if exploration fails |
| Specifications are comments                         | Specifications are part of the type system                                                                                                                           |
| No record evidence outside `/*! invariant: ... !*/` | Dependent records Σ: evidence fields (quantity Zero / q=0) are distinguished from data-family fields by the space template; see §14                                  |

### Syntax

**Compile-time predicates have no new keywords.** `{}` is the proof space and is exactly consistent
with the existing type-definition syntax. A compile-time predicate is simply a function that returns
Type—`name: (params) -> Type = { assertions }`. Using it is simply a function call—`Positive(b)`,
`IsMax(T, arr, result)`.

```bnf
# 编译期谓词 = 返回 Type 的函数，{} 内为编译器验证的断言
# 使用现有函数/类型语法，无需新增 BNF 规则
predicate ::= identifier ':' params '->' 'Type' '=' '{' assertions '}'
```

**Implementation status: parseable forms of predicate bodies.** The parser currently accepts
predicate bodies of the form `{ name comparison expression }`, as well as conjunctions of the same
kind connected by `and`; when the comparison's left-hand side is an arithmetic expression, it
reports E0010. The quantified bodies in this document (`forall j in …: …`, as in `IsMax` and
`Sorted`) and predicate bodies with bound variables (`{ s: Int; … }`, as in `SumUpTo` and `UpTo`)
are target forms and currently also report E0010. Both forms are registered in the WBS in the
verification-core design outline (`docs/src/dev/design/verification.md` §10.0).

**Predicate-application arguments must have compile-time constant forms**—literals, variables (bound
by name), type applications (extracted recursively), or **compile-time referable function
references** (function names). An argument shape that cannot be converted to a constant expression
reports **E1092**, and a mismatch between the number of arguments and the predicate declaration's
parameter count reports **E1093**. Arguments are bound positionally to the parameter list, and the
predicate's arity is determined by its declaration—`Positive(x)` has one argument,
`IsMax(T, arr, result)` has three, and `Terminates(m)` and `Terminates(FnType, m)` have one and two
arguments, respectively. Refinement constraints are **never silently discarded** (previously, an
unconvertible argument could cause the constraint to disappear silently, allowing a binding that
violates the constraint to pass silently).

**New syntactic concept: return-value parameter**—the `name` in `-> (name: Type)` is a return-value
parameter.

A return-value parameter is one of the syntactic concepts YaoXiang introduces on top of its existing
function syntax (record evidence fields reuse the existing field syntax; see §14). Its semantics
are:

- The value of `name` is supplied by a `return` statement
- `name` exists only in the type signature and is referenced by postcondition predicates (such as
  `-> (result: IsMax(T, arr, result))`)
- `name` does not enter the function body's scope and does not appear at the call site
- A return-value parameter is **optional**—when there is no postcondition, the signature is exactly
  the same as an ordinary function's (`-> Int`), with no additional burden

The reason for introducing it is that postconditions need to refer to "the value the function is
about to return." Without return-value parameters, the compiler could only let a predicate refer to
the return value through a special rule (such as an implicit variable `$result` or `__retval__`). A
return-value parameter makes this reference explicit—it is simply a parameter whose value is
supplied by `return` rather than by the caller.

**Proof functions** are not a new concept—they are simply YaoXiang functions whose return type is
the proposition being asserted. When the compiler returns Unproven, the programmer supplies a proof
function, and the type checker verifies it in exactly the same way that it verifies any function's
return type. No new syntax, keywords, or rules are needed.

> **The boundary between the two.** In the correctness domain (an unproved predicate), evidence is
> supplied in the **body**: write a function whose return type is the proposition to be proved. In
> the termination domain (§6.9), the measure is supplied in **type position**: write
> `Terminates(measure)` as the type of a binding or function signature. The former means "write a
> proof for a proposition that cannot be proved," while the latter means "explicitly declare a
> measure that exploration cannot find"—the mechanism is the same in both cases (a refinement-type
> application), but the placement differs. The termination domain does **not** require a `_proof`
> function.

### Type-System Impact

- **Type universe**: compile-time predicates reside at the Type₂ layer—functions that accept values
  and return Type, at the same level as type constructors
- **Generics interaction**: compile-time predicates may carry generic parameters, such as
  `NonEmpty: (T: Type) -> (arr: Array(T)) -> Type`
- **Ownership interaction**: expressions in compile-time predicates obey ownership rules and may
  only be read, not written
- **Type inference**: parameters of compile-time predicates participate in HM type inference
- **Dependent records Σ**: record fields are divided into data fields and evidence fields
  (`Quantity::Zero`) under §14's space template + position rules; the proof family parameter
  `P: T -> Proposition` and `TypeDefPayload.evidence_slots` provide complete semantics for generics
  and cross-module use

### Runtime Representation

Compile-time predicates are handled at runtime **according to the dispatch result**. Automatic
dispatch is not implemented: all runtime free variables are currently treated in CompileTime mode,
and an unprovable proposition causes compilation to fail (§11's implementation status):

- **CompileTime mode** (all free variables known at compile time): after
  `Kernel::check(Γ, proof, proposition, signature)` verifies the proof, `Proved(checked)` is
  retained at compile time and completely erased at runtime. In
  `Positive: (x: Int) -> Type = { x > 0 }`, the runtime representation of the parameter
  `b: Positive(5)` is simply `Int`; the refinement condition `{ 5 > 0 }` has passed, and the
  proof/certificate does not enter the runtime layout. Σ evidence fields behave the same way under
  §14: `base` is absent from the layout, `CreateStruct` is data-only, and a value-level `b.w`
  reports E1114.
- **Runtime mode** (some runtime free variables exist): retain a runtime check—execute a Bool check
  at the value level and inject facts into the flow-sensitive assumption set Γ. See §11's dispatch
  pipeline and §13's erasure model.

Placing a compile-time predicate in a type position (such as `f(x: Positive(x))`) does not create a
wrapper type or allocate additional memory. However, when `x` comes from runtime input, a runtime
Bool check **is** inserted.

**Interaction constraints with borrows and shared-library values**: compile-time predicates may
refer only to immutable borrows or values whose ownership has already been transferred. The compiler
cannot guarantee at compile time that the verification result will still hold at runtime for a
predicate that refers to a mutable borrow—this use is rejected with a compile error.

### Compiler Changes

1. **Parser**: compile-time predicates and proof functions use standard function syntax and require
   no additional parsing rules
2. **Proof kernel**: `Kernel::check(Γ, proof, proposition, signature)` and `CheckVerdict`; replay
   the steps of a proof (core proof term or `Certificate`) according to `signature.rules`, verify
   that `GammaVar` matches an entry in the input Γ, and provide the sole path to `Proved`
3. **Logic signature and libraries**: `LogicSignature` (sorts / rules / axioms /
   `libraries: [LibraryRef]` / hash), where every `LibraryRef` carries `kind/id/manifest/hash`; the
   signature hash covers all libraries; signatures are replaceable, and cross-signature use requires
   explicit translation or a bridging axiom
4. **Certificate producer** (untrusted): kernel-direct rules, Γ equality facts, q erasure reads,
   proof functions, SMT-LIB 2.6 translation (Z3 by default, CVC5 as an alternative), tactics, and
   proof search; all submit only candidate proof terms / `Certificate`s, and `unsat` never reaches
   `Proved` directly (§8)
5. **Verification-condition generation**: WP/SP calculi, loop invariants, and §14
   record-construction `FieldObligation`s (field position rules / `bind_args_to_params` /
   `judge_refined_obligation`), producing propositions and candidate proofs/certificates without
   deciding them directly
6. **Error reporting**: counterexamples (confirmed by `check`) + unsolved proposition + reason +
   evidence-supplementation hint + associated source location (§12.3)

### Backward Compatibility

- ✅ Code that does not use compile-time predicates is completely unchanged
- ✅ Compile-time predicates have zero runtime overhead in CompileTime mode; Runtime mode (retaining
  only the necessary Bool checks) is a design goal and is not implemented (§11)
- ⚠️ RFC-022's `//!` syntax is no longer supported—but 022 was never implemented, so there is no
  migration burden
- ⚠️ Record types gain §14's evidence-field position rules: programs in which "a field name happens
  to be a predicate application and is silently treated as a data field" now undergo compile-time
  witness classification (value-level read E1114; witness-bearing records are immutable E1115). This
  is an externally visible behavior change and is registered as a D/E-class semantic correction
- ⚠️ The kernel entry point changes to `Kernel::check(Γ, proof, proposition, signature)`: old
  three-argument call sites use a temporary compatibility layer; `Certificate.context` is retired,
  and assumptions come only from Γ
- ⚠️ `space` expands to `Data/Proof/TypeLevel` plus templates: programs that classify by family
  using the binary `SortSpace` must be reclassified; unknown space is an error
- ⚠️ The call-side evidence obligation for `q=0` retires, while the `n: N` pin remains; the q view
  is migrated according to 011c §5.6
- ✅ Behavior of previously accepted programs is preserved; D-class changes are registered
  individually, and baselines are regenerated and manually reviewed in the same commit

## Trade-offs

### Advantages

- **Complete realization of the Curry-Howard correspondence**: types are propositions, programs are
  proofs, `name: Proposition = Proof`; propositions and certificates inhabit the unified term world
- **Uniformity**: compile-time predicates and ordinary functions use exactly the same syntax, with
  no conceptual split
- **Producer transparency**: programmers do not need to know that SMT exists; the mental model is
  "supply explicit evidence → the kernel verifies it under the signature"; the backend is
  replaceable
- **Incremental adoption**: start with one compile-time predicate and gradually expand coverage
- **Minimal runtime overhead**: proofs/certificates and `q=0`/`n:N`/TypeLevel terms are retained at
  compile time and erased at runtime; Runtime mode retains only the necessary Bool checks

### Disadvantages

- **Compile time**: certificate producer searches and kernel replay both increase compile time, but
  producer budgets (§8.4) and certificate-step limits keep it under control
- **Limits of automatic proving**: when a producer cannot submit a verifiable certificate, the
  kernel returns `Unproven` and prompts for evidence. This is an inevitable consequence of the
  halting problem. The kernel honestly distinguishes "cannot compute" from "does not hold"
- **Learning curve**: writing effective compile-time predicates and proof functions and choosing a
  logic signature require understanding the Curry-Howard correspondence and the basic intuition of
  "signature relativity"
- **Implementation complexity**: unifying the compile-time proof pipeline requires careful design

### Risk Mitigation

- Hard producer budget limits (10,000 search steps / 100ms / instantiation depth 3) and a
  certificate replay-step limit; budget exhaustion returns `Unproven` (§8.4)
- Dependent-type pre-reduction: deterministic value computation is handled first by kernel-direct
  rules, leaving only nondeterministic work to the producer
- `Unproven` is not a dead end: supply explicit evidence (proof function, proof library entry,
  changed signature / bridging axiom, §4.3); in the termination domain, provide a measure in type
  position (§6.9)—all are verified through `Kernel::check`
- Incremental verification: `Proved(checked)` is cached by
  `signature_hash + proposition + certificate`, and only modules whose signatures or certificates
  change are recomputed
- Clear error messages + counterexamples confirmed by `check` + unsolved proposition + reason +
  evidence-supplementation hint + a one-line budget summary (§12.3)

## Alternatives

| Alternative                                                        | Why it was not selected                                                                                                                                                                                                                                            |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| RFC-022: `//!` comment-based specifications                        | Separates specifications from types and violates the Curry-Howard correspondence                                                                                                                                                                                   |
| Separate specification files (such as CVL)                         | Separates specifications from code and increases maintenance cost                                                                                                                                                                                                  |
| Runtime assertions only                                            | Cannot provide static correctness guarantees                                                                                                                                                                                                                       |
| External proof assistants (such as Coq)                            | Disconnects the proof from the compiler and requires a separate proof language and trust boundary. YaoXiang's choice is that proof is YaoXiang code, and certificates are verified by `Kernel::check` under a replaceable signature, with no hard-coded trust root |
| **This proposal: compile-time predicates as first-class citizens** | ✅                                                                                                                                                                                                                                                                 |

## Implementation Strategy

### Phase Division

| Phase       | Content                                                                                                                                                                                                                                                                                                        |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Phase 1** | `Kernel::check(Γ, proof, proposition, signature)` + `LogicSignature` + `ProofTerm`/`Certificate` + `CheckVerdict`; three-valued space and templates; kernel-direct rules (structural equivalence, βδι-reduction, defeq)                                                                                        |
| **Phase 2** | axiom library / proof library manifests and hashes; conversion of proof functions into core proof terms; proof-producing adapters that expand `unsat` into registered-rule `ProofStep`s; per-operator fidelity dual tests for SMT translation (§8.3); SMT in Phase 1 conservatively degrades to `ProducerHint` |
| **Phase 3** | Exhaustive obligation generation (§3.4); loop exit verification conditions + termination checking (§6, §6.9) + dependent record Σ field position rules, construction obligations, and type-level `FieldPath` use (§14) all use the same `check`                                                                |
| **Phase 4** | Certificate caching by `signature_hash` + incremental verification + cross-module evidence slots in `TypeDefPayload` + cross-signature translation/bridging axioms + IDE support (§14.4)                                                                                                                       |

### Dependencies

- RFC-010: Unified Type Syntax — compile-time predicates are based on `name: type = value`
- RFC-011: Generic Type System — compile-time predicates may carry generic parameters
- RFC-009: Ownership Model — expressions in compile-time predicates obey ownership rules
- RFC-011c: Complete Π/Σ Core — proof terms, three-valued space, erasure, and kernel (draft)
- RFC-027a: Termination Measure — `Terminates` and explicit measures (draft/accepted)
- RFC-027c: L2 Relational Specification — State/Hoare/relational verification (draft)

## Open Questions

- [x] **Z3 availability for the wasm32 target**: Z3 is unavailable under wasm (all SMT code is
      excluded by `cfg(not(target_arch = "wasm32"))` ). Scope and degradation direction: -
      `ownership.rs`'s `smt_cut` always returns `false` → back-edge traversal → **conservative
      rejection** (the sound direction, merely less precise) - Termination-check strategy 1 and
      predicate levels 2b/3 are skipped entirely

  Differences between wasm and native:

  | Path                                           | native   | wasm       | Degradation direction                                  |
  | ---------------------------------------------- | -------- | ---------- | ------------------------------------------------------ |
  | Explicit termination-measure decision          | Decided  | `Unjudged` | Report as unprovable (§6.9), without a counterexample  |
  | Well-foundedness decision                      | Decided  | `Unjudged` | Report as unprovable (§6.9), with a checking direction |
  | SMT entailment level for refinement predicates | Executed | Skipped    | Falls back to `Unproven`                               |

  wasm merely lacks producer search paths: anything that cannot be decided falls back to `Unproven`
  with a compile error (§12.2), while `Kernel::check` itself is unchanged. Under the terminology of
  §8.6, the difference is expressed in terms of "producer availability": native and wasm differ only
  in "whether a proof can be found automatically," not in "whether unprovable code is accepted." If
  identical precision is desired on both platforms, the options and costs are described in issue
  #376 (the conclusion is to prioritize a JS-side Z3 instance rather than linking Z3 into the main
  wasm binary—the latter would require changing the emcc build system and increasing the artifact
  from 3 MB to ~20 MB).

- [x] **SMT solver selection**: Z3 by default (MIT license and the broadest verification adoption).
      CVC5 is an SMT-LIB-compatible alternative, selected by a compiler flag. SMT-LIB 2.6 is the
      producer's translation target—it serves only as the input format for candidate certificates,
      with the trust boundary at the signature and kernel; `Proved` still has exactly one exit path,
      `Kernel::check` (§8). There is no custom generic solver interface, and `unsat` is not treated
      as a decision result.
- [x] **Specific solver-budget values**: producer search steps 10,000 / time 100ms / quantifier
      instantiation depth 3, plus a certificate replay-step limit (§8.4). These are fixed inside the
      compiler, with no knob. They are adjusted only if actual use cases demonstrate that they are
      insufficient (and not merely because "the user wrote it incorrectly").
- [x] **Scope of quantifier support**: the language does not restrict quantifier order. Compile-time
      predicates accept Type parameters—and Type includes function types—so higher-order
      quantification is a natural consequence of the type system and requires no special syntax. The
      producer can handle first-order quantifiers (forall/exists, including interleaved nesting,
      limited by budget depth 3) and submit candidate certificates; when it cannot produce a
      verifiable certificate for a higher-order quantifier, the kernel returns `Unproven` and
      prompts for explicit evidence—write a YaoXiang proof function whose return type equals the
      proposition (§4.3), verified by `Kernel::check` under the current signature. No external
      export, no AI, and no interactive proof mode are needed. Everything is YaoXiang code, and
      everything is verified by the proof kernel.
- [x] **Counterexample formatting**: source variable names are used directly as SMT variable names
      (with a module prefix to avoid collisions). The `sat + model` returned by a producer is a
      candidate counterexample and must be confirmed by `Kernel::check` as disproving the
      proposition before it is rendered. Output format: variable name = concrete value + source
      location + predicate-definition location. No complex mapping layer is provided.
- [x] **Interaction between compile-time predicates and borrows/shared-library values?** → Decision
      made: compile-time predicates may refer only to immutable borrows or values whose ownership
      has already been transferred. Values under mutable borrows cannot appear in compile-time
      predicates.
- [x] **Extending the forall-predicate violation-count measure to non-adjacent operations?** → The
      template sequence is not extended. Non-structural recursion (gcd-like non-direct decrease,
      mutual recursion, merge partitioning) requires an explicit measure in type position (§6.9);
      the hard-safety philosophy is unchanged (an incorrect measure is still rejected by a
      counterexample confirmed by `check`; a person can fail to prove a property but cannot prove it
      incorrectly).
- [x] **Combinatorial explosion in linear-rank enumeration**: the candidate-enumeration limit is
      three bounded variables. At ≤3, all linear combinations are enumerated and candidate
      certificates are submitted to `Kernel::check`. At >3, only single-variable measures are
      attempted (`v_i`, `u_i - v_i`), and failure directly reports a compile error—prompting the
      programmer with "the loop has >3 bounded variables, so the automatic producer cannot
      synthesize a multivariable measure; please supply explicit evidence." This is intended to
      force programmers to write simpler loops.

## References

- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011: Generic Type System Design](011-generic-type-system.md)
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
│ accepted/   │    │  rejected/  │
│ (正式设计)  │    │ (保留原位)  │
└─────────────┘    └─────────────┘
```
