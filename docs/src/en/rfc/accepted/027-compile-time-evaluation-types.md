---
title: 'RFC-027: Compile-Time Predicates and Unified Static Verification'
status: 'accepted'
author: 'Chenxu'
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
> - [RFC-010: Unified Type Syntax — name: type = value Model](010-unified-type-syntax.md)
> - [RFC-011: Generic Type System Design](011-generic-type-system.md)
> - [RFC-024: Concurrency Model Based on spawn Blocks](024-concurrency-model.md)
>
> **Supersedes**:
> [RFC-022: Hoare Logic Static Verification Support (Specification Comments and Specification Types)](../deprecated/022-hoare-logic-static-verification.md)
> — Deprecated

## Abstract

This RFC proposes introducing **compile-time predicates** into YaoXiang as first-class citizens and
unifying all compile-time static verification into a single **proof pipeline**. A compile-time
predicate is not an add-on specification comment—it is a function. A function that returns a Type
can be used in type position; the compiler invokes it at compile time and checks its return value.
Types are propositions, and compile-time evaluation is proof.

**Core argument**: The sole job of type checking at compile time is to construct and verify proof
terms. Type equalities, token conflicts, dependent type reduction, compile-time predicate
evaluation, and Hoare-logic entailment are all different type checks within the same compile-time
proof pipeline. They share one pipeline and one proof kernel, `Kernel::check`. Proof terms and
propositions inhabit the same **unified term world** (RFC-039); propositions are given meaning by a
**logic signature**, `LogicSignature`; proof terms are represented as core proof terms; and external
lemma and axiom libraries are encoded as **certificates**, `Certificate`. Relative to the signature,
both forms are verified only by the kernel according to the signature's rules. SMT solvers, tactics,
and proof search are all **untrusted certificate producers**: they merely search for certificates,
and `unsat` is not `Proved`. When the kernel returns Unproven, the programmer writes a YaoXiang
proof function as explicit evidence—it is a proof term, verified by the kernel in exactly the same
way as any function's return type. Everything is YaoXiang code, and everything is verified by the
proof kernel.

## Motivation

### Why Deprecate RFC-022?

RFC-022 designed specifications in the form of `//!` comments:

```yaoxiang
max: (T: Ord) -> ((arr: Array(T, n)) -> T) = {
    //! requires: NonEmpty(n) = n > 0          ← This is a comment independent of the type
    //! ensures: ExistsMax(result, arr[0..n])   ← This is a comment independent of the type
}
```

This makes a fundamental error in the Curry-Howard correspondence: **it splits specifications and
types into two layers**. Comments are not types. Comments do not participate in type checking.
Comments reflect the mental model of an "external tool."

The whitepaper states this clearly:

> "There are no `//!` comments. There is no separate specification language. Everything is within
> the type system."

### Current Problems

- RFC-022's `//!` comments are an auxiliary syntax independent of the type system.
- Specification types and ordinary types form two separate systems, causing conceptual redundancy.
- The split between verification in Debug builds and its omission in Release builds undermines
  uniformity.
- SMT solvers are traditionally understood as external tools or as "trusting Z3's unsat." YaoXiang
  instead treats them as untrusted certificate producers: they produce candidate certificates, which
  the proof kernel verifies.
- Type checking, borrow checking, compile-time predicate checking, and macro expansion all follow
  separate paths.

### The Correct Mental Model

Type checking can be abstracted as a function:

```
Kernel::check(Γ, proof, proposition, signature) → Proved | Disproved(Model) | Unproven
```

All compile-time checks—simple type matching, borrow-conflict detection, and compile-time predicate
verification—are subtasks of this function. They share one proof pipeline and differ only in the
complexity of the proof term and the strategy used to construct it.

Every obligation carries the currently effective `LogicSignature`. When the kernel returns Unproven,
the programmer supplies explicit evidence: a proof function whose return type equals the proposition
to be proved acts as a certificate. The kernel verifies it with the same signature—and this is the
same operation as ordinary type checking. Signatures are replaceable: changing the signature changes
the inference rules, but neither the kernel nor the three-valued result changes (§4.1).

## Proposal

### 1. `{}` Is the Proof Space: Types Are Assertions, Verification Is Type Checking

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
#          Parameters are bound in the signature; only assertions exist inside {}
#          The compiler verifies x > 0 when invoking it at compile time

List: (T: Type) -> Type = { data: Array(T) }
#      ^^^^^^^^              ^^^^^^^^^^^^^^^
#      Parameters are bound in the signature; the compiler verifies type_of(T) == Type and type_of(data) == Array(T)
```

The same pattern applies: `name: (params) -> Type = { assertions }`. The compiler does not
distinguish between "type assertions" and "value assertions"—both are evaluation targets in the
proof pipeline.

**Loop invariants do not need to be written separately. Type annotations on variables are
Floyd-Hoare invariants.**

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation refers to i—it tells the compiler that s's type depends on i
    mut i: UpTo(arr.len) = 0     # At initialization i=0; verification: 0 <= 0 <= arr.len → True
    while i < arr.len {
        s += arr[i]  # The invariant temporarily does not hold here: s == sum(arr[0..i+1])
        i += 1       # It is restored at the back edge: s == sum(arr[0..i]) holds again for the new i
    }
    return s  # s: SumUpTo(arr, arr.len) = sum(arr[0..arr.len])
}
```

The compiler generates one verification condition for each exit from the loop body: at the loop
head, the invariant and loop condition imply that after executing the body to that exit, the
invariant holds again. A producer produces a candidate certificate for this inductive step; once
`Kernel::check` verifies it, all iterations are covered automatically. There is no need for
`: decreases`, `: Invariant`, or a handwritten inductive proof—the inductive step is covered by this
single verification condition for the entire iteration, rather than being apportioned among
individual assignments inside the loop (§6).

### 2. Preconditions/Postconditions: Compile-Time Predicates on Parameter and Return Types

Abandon RFC-022's `//! requires` and `//! ensures`. Compile-time predicates become type annotations
on parameters or return types.

**On the parameter side, this is a function call.** A compile-time predicate is a function that
returns a Type, and using it on the parameter side is a call to that function—just like
`factorial(5)`. The return-value side introduces a new concept: the return-value formal parameter.

```yaoxiang
# Precondition: explicitly invoke a compile-time predicate in the parameter type
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b
#                       ^^^^^^^^^^  b is the current formal parameter name and is passed to Positive
#                       The compiler extracts the actual argument value at the call site, substitutes it for b, and verifies Positive(actual argument)
#                       Example: divide(10, 2) → verifies Positive(2) = { 2 > 0 } → True
#                       Example: divide(10, 0) → verifies Positive(0) = { 0 > 0 } → False → compilation error

# Postcondition: return-value formal parameter + compile-time predicate
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = {
    forall j in 0..arr.len: result >= arr[j]
}

NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
#                                            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
#                                            result is the return-value formal parameter; its value is provided by return
#                                            The compiler substitutes the returned value at the return point and verifies the postcondition
    ...
}
```

The postcondition at `return` requires evidence: candidate values maintained in a loop must carry
invariant annotations so that the compiler has a usable inductive hypothesis. See the complete `max`
loop with invariants in §6.

**Key rules**:

- **Parameter side**: `b: Positive(b)`—`b` is the current formal parameter name and is passed to
  `Positive`. This is ordinary function-call syntax, with nothing implicit.
- **Return side**: `-> (result: IsMax(T, arr, result))`—`result` is the return-value formal
  parameter, and its value is supplied by the `return` statement. `result` exists only in the type
  signature and is only referenced by the predicate; it does not enter the function body's scope and
  does not appear at call sites.
- **Return-value formal parameters are optional**: when there is no postcondition, omit them, and
  the signature is identical to that of an ordinary function (`-> Int`).
- **Uniformity**: parameters and return-value formal parameters are the same
  concept—`formal parameter name: predicate call(actual argument)`—and differ only in whether the
  value is supplied by the caller or by `return`.

### 3. Path-Condition Propagation: Compile-Time Verification of Runtime Values

When a compile-time predicate is used in a binding position, its arguments are explicitly supplied
by the programmer. When a runtime value enters a refinement-type parameter, the producer collects
path conditions and produces a candidate certificate, which `Kernel::check` verifies under the
current `LogicSignature`—there is no need for the programmer to implicitly pass proof. Explicit
evidence is a first-class form used when filling gaps (§4.3).

#### 3.1 Explicit Function Calls

When a compile-time predicate is used in a binding position, its arguments are explicitly supplied
by the programmer—this is a function call, with nothing implicit.

`Positive: (x: Int) -> Type = { x > 0 }` is a compile-time predicate constructor. When it appears in
a binding position (a parameter declaration, variable declaration, or return type), the programmer
explicitly supplies the name of an already-bound variable:

```yaoxiang
b: Positive(b)
// b has already been declared as the current formal parameter; Positive(b) is a function call
// After normalization: b: { b > 0 }
```

The compiler does not need to fill in arguments implicitly—`b: Positive(b)` is a function call just
like `f(5)`. `b` is bound as a parameter name, and its type annotation `Positive(b)` refers to `b`
itself. This is the standard dependent-type pattern, not an implicit expansion rule.

**Unified with RFC-010's `self`**: RFC-010 establishes that `self` is not a keyword but merely a
naming convention for parameters ("writing `p`, `this`, or `x` has exactly the same effect").
`b: Positive(b)` uses the same mechanism—the parameter name may be referenced in a type annotation.
`self` appears in the position `self: Point`, while `b` appears in `b: Positive(b)`; both type
annotations refer to the parameter itself. The only difference is the complexity of the type
annotation; the mechanism is exactly the same—once a name is bound, the type may depend on that
name.

Return types use explicit function calls as well:

```yaoxiang
Sorted: (arr: Array(T)) -> Type = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }

sort: (arr: Array(T)) -> (result: Sorted(result)) = { ... }
//                        ^^^^^^^^^^^^^^^^^^^^^^^
//                        result is the return-value formal parameter; Sorted(result) is a function call
//                        The compiler substitutes the returned value for result at the return point and verifies Sorted(returned value)
```

The same applies to local variable declarations:

```yaoxiang
let x: Positive(x) = 5
// x is bound to 5; Positive(5) → { 5 > 0 } → True → passes

// let y: Positive(y) = 0
// y is bound to 0; Positive(0) → { 0 > 0 } → False → compilation error
```

#### 3.2 Path-Condition Collection

When a runtime value appears in a conditional branch, the compiler automatically collects path
conditions to form an **assumption set** for the current scope. These assumptions participate in
verification as background knowledge for compile-time Bool evaluation.

```yaoxiang
if y > 0 {
    // The compiler automatically obtains the assumption in this branch: { y > 0 }
    let result = divide(x, y)
    // Verification condition: (y > 0) ⇒ (y > 0)
    // The proof pipeline determines that entailment holds → Proved
} else {
// This branch assumes: { !(y > 0) }
// If divide(x, y) is called here, the verification condition is !(y > 0) ⇒ y > 0
    // The proof pipeline determines that entailment does not hold → Disproved
}
```

This is not a hard-coded special case in the compiler—it is the natural behavior of the compile-time
proof pipeline. At each type-checking call site, the pipeline receives:

```
{background assumptions} ⇒ {verification target}
```

The proof pipeline determines entailment. Proved → pass; Disproved → compilation error and
counterexample; Unproven → compilation error and unresolved proposition. Background assumptions come
from the path conditions at the current program point.

#### 3.3 Assumption Stack

While analyzing control flow, the compiler maintains an assumption set for each basic block:

- **if-guard**: `if y > 0` → push `y > 0` for the true branch and `!(y > 0)` for the false branch
  (if `else` is used)
- **match pattern**: `if let Some(v) = opt` → push `opt == Some(v)` inside the branch
- **Logical conjunction**: `if x > 0 and y < 10` → push `x > 0` and `y < 10` inside the branch
- **Function precondition**: when calling `divide(a, b)`, evidence that `b` satisfies `Positive`
  must come either from the current assumptions or from the actual argument's own refinement-type
  annotation (if `b` is already annotated as `Positive`, its type carries `b > 0`)
- **Assignment**: when writing `let z = y`, the refinement conditions already attached to `y`
  transfer to `z`

All assumptions are materialized as Proof variables in Γ during elaboration and passed to
`Kernel::check` with the entry Γ; only when the producer needs SMT does it translate the same Γ into
SMT-LIB background assertions. Certificates do not carry assumptions.

#### 3.4 Compilation Error When No Static Evidence Exists

Suppose the programmer directly writes:

```yaoxiang
divide_user_input: (x: Int, y: Int) -> Int = divide(x, y)
```

There is no `y > 0` assumption at the current program point, and the actual argument `y` has no
`Positive` type annotation of its own. The verification condition is:

```
{} ⇒ { y > 0 }
```

The pipeline returns `Disproved` (no entailment) → compilation error:

> Unable to prove that argument `b` satisfies `Positive` in the call to `divide`. `y` comes from a
> function input and has no proven bound. Consider guarding the call with an if branch:
> `if y > 0 { divide(x, y) }`.

YaoXiang requires static evidence whenever a runtime value enters a refinement-type parameter. This
is the core of the hard-safety philosophy: code for which `Kernel::check` cannot verify a
certificate under the current signature must not compile.

**Obligation generation must be exhaustive.** The verification condition in the preceding example
arises from the fact that an actual argument enters a refined formal parameter, regardless of the
syntactic position of the call: `return divide(x, y)`, `divide(x, y) + 1`, or a `divide(x, y)`
nested in a condition or another call's actual arguments all generate the same obligation. When the
obligation's free variables contain runtime values, contain more than one free variable, or have a
shape outside the verification-condition generator's supported scope, the conclusion is `Unproven`—a
compilation error with an unresolved proposition (§12.3). The verification-condition generator has
no "leave this obligation unchecked for now" exit: shapes it cannot handle must produce an error and
must not be skipped.

#### 3.5 Relationship to the Unified Pipeline

Path-condition propagation is not an additional mechanism. It is the direct extension of the
compile-time proof pipeline to control-flow analysis:

| Stage                             | Responsibility                                                                                                                                              |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Path-condition collection         | During compiler control-flow analysis, annotate each basic block with its assumption set                                                                    |
| Verification-condition generation | When encountering a type constraint that requires verification, merge path conditions with actual-argument type information                                 |
| Proof-pipeline verdict            | A certificate producer produces a candidate proof/certificate → `Kernel::check(Γ, proof, proposition, signature)` → three-valued verdict                    |
| Result                            | `Proved` → pass; `Disproved` → compilation error and counterexample; `Unproven` → compilation error, unresolved proposition, and evidence-supplement prompt |

There are no new components and no special rules. Path conditions are the local assumption set Γ of
a `LogicSignature`; they share the same pipeline and the same budget system as type equalities and
borrow constraints.

### 4. Proof Kernel: `Kernel::check`

All compile-time checks share one pipeline and one **proof kernel**. The kernel's sole verdict entry
point is:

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
each step's rule instance, premises, Γ membership, and substitutions for validity, and verifying
that the final conclusion is exactly `proposition`. The kernel does not search, guess, or complete
proofs; a missing step, an incorrect rule, or a mismatched conclusion must not yield `Proved`.

- **Γ is the real type context**: variable bindings plus Proof type assumptions. Path conditions are
  materialized as Proof variables in Γ during elaboration; assumptions come only from here.
- **proof has two forms**: internal proofs use core proof terms (011c); `Certificate` encodes the
  steps of external lemma and axiom libraries. Both forms enter the same kernel and are not given a
  second checker.
- **`Certificate` does not carry a `context` field**: certificates do not provide assumptions;
  `Assumption` references only variables in Γ.
- **The signature provides rules and libraries**: sorts/rules/axioms/libraries/hash all reside in
  `signature`; `check` recognizes only rules and axioms registered in the signature.

This is the same picture as RFC-039's **unified term world**: type positions and value positions
share the same compile-time terms. The proposition `Proposition`, proof terms `ProofTerm` /
`Certificate`, and the sorts/rules/axioms in the signature are all terms in this one world; there is
no second proof language. Definitional equality (§12.1) is a pure decision procedure, the erasure
reading of `q=0` is handled as specified in 011c §5.6 (the pin `n: N` is retained, while the
call-side evidence obligation for ordinary bindings retires), and Σ witnesses (§13) are
construction-point obligations—all three feed into the same `check` and do not open separate trust
channels.

The three values of `CheckVerdict<Checked>` are consistent with §4.1: `Proved(checked)` carries a
proof/certificate verified by the kernel, `Disproved(model)` carries a counterexample confirmed by
the kernel, and `Unproven` carries the unresolved proposition and reason. Only `Proved(checked)`
allows an obligation to pass; `checked` is the proof/certificate that may be cached at compile time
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

`check` returns three possible results—an inevitable consequence of the halting problem and a
natural partition of proof theory:

```text
CheckVerdict<C> = Proved(checked: C) | Disproved(model: Model) | Unproven(reason, subject)
```

- **`Proved(checked)`** → halt; the proof has been verified step by step under `signature`, and the
  conclusion equals `proposition`. The obligation passes; `checked` is the proof/certificate that
  may be cached at compile time (§13).
- **`Disproved(model)`** → halt; a counterexample `model` exists. Compilation error +
  counterexample + source location.
- **`Unproven(reason, subject)`** → within the current signature, evidence, and resource limits, the
  producer did not provide a verifiable proof/certificate. Compilation error + unresolved
  proposition + reason + **evidence-supplement prompt** (the diagnostic shape in §12.3).

**Public result and implementation result**: the public type is `CheckVerdict<Checked>`, where
`Checked` is a kernel-verified `ProofTerm` or `Certificate`; the implementation-side
`ProofResult = Result<C, ProofFailure>` is a payload adapter for the same result. `ProofFailure`
uniformly carries the failure side (Disproved / Unproven, etc.), and the diagnostic layer recognizes
only one failure algebra.

**Unproven ≠ False.** The kernel saying "cannot compute this" is not equivalent to the proposition
being false—it means only that no certificate that passes checking exists under the current
`signature` and current evidence set. This is honesty, not a defect.

**The logic signature `LogicSignature`** determines "what counts as a valid derivation step." It is
replaceable data:

```text
LogicSignature {
    sorts        : Map<SortName, SortDecl>          // Categories of terms and propositions
    rules        : Map<RuleId, InferenceRule>       // Derivation rules that the kernel may replay
    axioms       : Map<AxiomId, Proposition>        // Axioms accepted by this signature
    libraries    : [LibraryRef]                     // All axiom/proof libraries; see below
    hash         : ContentHash                     // Covers all entries in sorts/rules/axioms + libraries
}
LibraryRef {
    kind         : LibraryKind                     // Axiom | Proof
    id           : LibraryId                       // Namespace for entry IDs within the library
    manifest     : Manifest                        // Entry IDs + proposition/rule shapes + provenance
    hash         : ContentHash                     // Content hash over the canonical bytes of the manifest
}
SortDecl {
    space        : SpaceExpr                       // Space template; see below
    arity        : [SortName]                      // Argument sorts accepted by this sort constructor
}
SortSpace = Data | Proof | TypeLevel
SpaceExpr =
    Const(SortSpace)
  | Join(SpaceExpr, SpaceExpr)
  | Param(Index)
```

Every `SortDecl` in `sorts` has a `space` template, which is the **sole criterion for whether an
application of a type family is a proposition, data, or a type-level term**. `space = Proof` means
that inhabitants of the sort are proof terms (the results of propositions, refinement types, or
proof families), `Data` means that inhabitants are runtime data (`Int`, `Array`, `Vec`, ordinary
records), and `TypeLevel` means compile-time type-level terms that are erased at runtime. `Pos`
(refinement predicates such as `{ v > 0 }`), `Assert`, and `Terminates`, as well as
`proof/type family` functions whose return `space=Proof`, have `space=Proof`; data type families
such as `Array: (T: Type, N: Int) -> Type` have `space=Data`. The space of a record/Π is computed by
joining the spaces of its fields/return type, and the space of a type-family application is computed
by instantiating its template. `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`,
and joining `Data` with any template yields `Data`. The `space` is registered by a library manifest
or predicate declaration; it is not guessed from field names, argument shapes, or syntax that "looks
like a predicate." The evidence classification in §14.1 reads only this field. `And(P,Q)` has space
Proof when P/Q are Proof, and `ExistsI` and `Acc` follow the singleton-elimination criterion in 011c
§5.7; if `space` cannot be resolved ⇒ elaboration reports an error, and the kernel accepts only the
resolved three-valued result.

`libraries` is a **list**: a signature may use multiple axiom libraries and multiple proof libraries
simultaneously (for example: the built-in `linarith` axiom library + a user's `zfc-core` axiom
library + the `std-proofs` proof library + a project-private proof library). Each library carries
`kind`, `id`, `manifest`, and `hash`; every entry in `axioms` belongs to a `kind=Axiom` library by
`LibraryId`, and proof-library entries belong to a `kind=Proof` library by `LibraryId`.
`signature.hash` covers `sorts/rules/axioms` **and all entries in `libraries` (not just one)**;
adding or removing any library, or changing any byte of any manifest, changes the signature,
invalidating cache keys, certificates, and incremental reuse under that `hash`. Proof-term and
`Certificate` modes share the same signature-hash domain; changing the signature invalidates caching
and certificates in both modes.

- `sorts`, `rules`, and `axioms` are the signature proper; every entry in `axioms` must belong to a
  `kind=Axiom` library's `manifest` entry in `libraries`, and a certificate that references an axiom
  not registered by any library ⇒ `check` rejects it.
- Every `LibraryRef` in `libraries` has its own manifest and content hash: the manifest lists entry
  IDs, proposition/rule shapes, and provenance, and `hash` is computed over the manifest's canonical
  bytes; `kind` distinguishes axiom libraries from proof libraries. The signature `hash` covers all
  `LibraryRef`s in `sorts/rules/axioms` and `libraries` (not just two).
- Built-in libraries (`Int` linear arithmetic, `Array` lengths, `Assert` bridging, etc.) are also
  ordinary `LibraryRef`s in `libraries`; they are merely distributed with the compiler. They stand
  alongside user and project libraries and are **not hard-coded trust roots in the kernel**. Trust
  comes from the fact that "this signature and its `libraries` list were adopted by this
  compilation," not from the name of a library or solver.

Signatures are replaceable, and replacement is data replacement rather than a change of kernel:

| Signature                                    | Values of sorts / rules                                                | Typical use                                           |
| -------------------------------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------- |
| Classical arithmetic fragment                | Linear-arithmetic sorts + no quantifier rules                          | `x > 0`, `0 <= idx < arr.len`                         |
| Classical first-order (with excluded middle) | Classical sequent rules + excluded-middle axiom                        | Classical entailment, proof by contradiction          |
| Constructive                                 | Constructive rules, no excluded middle, no double-negation elimination | Extracting witnesses, avoiding nonconstructive proofs |
| ZFC fragment                                 | Set-theory sorts + registered choice/extensionality axioms             | Propositions requiring set-theoretic vocabulary       |

`Proved` is always **relative to a signature**: the same proposition may be `Proved` under a
classical signature and `Unproven` under a constructive signature. Certificates carry
`signature_hash`; `check` first verifies that the hash matches, then replays the proof; a hash
mismatch immediately yields `Unproven`, with no attempt at "roughly compatible" matching.

**Cross-signature use must be explicit.** Let `A`/`B` be two signatures, `P` a proposition in `A`,
and `certA` a certificate verified under `A`. To use the conclusion in `B`, there are exactly three
legal paths, each of which must leave an inspectable trace:

1. **Translation term**: provide `translate: A.Proposition → B.Proposition` and a certificate
   verifying it under `B`; obtain `Q = translate(P)`, then prove `Q` under `B`.
2. **Bridging axiom**: register an explicit bridging axiom in a `kind=Axiom` library in
   `B.libraries` (for example, "the corresponding rule of `A` has an interpretation on the relevant
   sort of `B`"), and have the certificate reference `(LibraryId, AxiomId)`; `B.hash` changes with
   that registration.
3. **Reproofing**: construct a new certificate for `P` directly under `B`.

It is never permissible to transfer "`Proved` under `A` ⇒ `Proved` under `B`" implicitly, nor to
reuse `certA` under a different signature hash. Cross-module export for Σ (§13) and the cross-module
form of the `q` erasure reading follow these same three paths.

A hard budget limit is the engineering solution to the halting problem (figures in §8.4). There is
no knob—offering one amounts to asking the user, "Do you think your program will halt?" The user
does not know, and neither does the compiler. Exhausting the budget yields
`Unproven(reason=BudgetExceeded)`, not `Disproved`.

#### 4.2 `ProofTerm` / `Certificate`: Signatures and Proof Terms

A **certificate** encodes proof steps from external lemma and axiom libraries and has meaning only
relative to a `LogicSignature`. Internal proofs use core proof terms directly (011c); both forms
enter the same kernel:

```text
Certificate {
    signature_hash : ContentHash            // Must equal signature.hash
    proposition    : Proposition           // Conclusion, a term in the unified term world
    steps          : [ProofStep]           // Derivation sequence according to signature.rules
    evidence_refs  : [EvidenceRef]         // References to explicit evidence
}
ProofStep {
    rule       : RuleId                   // Must match signature.rules
    premises   : [StepId | AxiomId | GammaVar | EvidenceId]
    conclusion : Proposition
    subst      : Substitution            // Term substitution, a term in the unified term world
}
EvidenceRef = ExplicitProof(ProofTerm)     // Proof function / user-written explicit evidence; AstNodeId is only for diagnostics
            | LibraryAxiom(LibraryId, AxiomId)
            | LibraryProof(LibraryId, ProofId)
            | ProducerHint(bytes)          // Hint from SMT/tactics/proof search; not directly trusted
```

For every `ProofStep`, `check` performs four mechanical actions: ① verify that `rule` exists in
`signature.rules`; ② verify that `premises` point to earlier steps, registered axioms, Γ variables,
or explicit evidence, and that each is resolvable; a `GammaVar` must match the entry Γ, and
certificates do not provide assumptions; ③ apply `subst` to the rule pattern and verify that the
result is identical to `conclusion` (equality is decided purely as specified in §12.1); and ④ verify
that the final step's `conclusion` is identical to the conclusion of `proof`. If any of these does
not hold ⇒ `Unproven`, with the failing step identified; the producer's `unsat` does not bypass
these four checks.

`ProducerHint` is merely a hint: a producer may attach it to a candidate certificate (for example,
an SMT-LIB script, model, or tactic trace), but the kernel neither executes it nor treats it as a
rule; the hint only serves to show "how to complete the candidate into checkable `steps`". If
completion fails, the result remains `Unproven`.

#### 4.3 After Unproven: Supply Explicit Evidence (Proof Functions Are First-Class)

When the kernel returns `Unproven`, the diagnostic must prompt the user to **supply evidence** and
distinguish "cannot compute this" from "does not hold" (see the diagnostic shape in §12.3). Legal
forms of supplementary evidence are treated as **first-class**—they are proof terms in the unified
term world:

- **Proof function**: a YaoXiang function whose return type equals the proposition to be proved.
  Elaboration converts it into a core proof term; `EvidenceRef::ExplicitProof(ProofTerm)` carries
  that term, and `AstNodeId` is used only for diagnostics. The kernel verifies it by the same
  mechanism used to verify `add(a, b): Int`. During the migration period, a Bool execution form is
  permitted, but the signature must register the trust assumption and migration list; new code must
  return a proof term for the proposition.
- **axiom library entry**: an axiom registered in the signature, `EvidenceRef::LibraryAxiom`.
- **proof library entry**: a named proof (reusable, unit-testable, and carrying a manifest hash),
  `EvidenceRef::LibraryProof`.
- **Existing kernel certificate**: a certificate already `Proved(checked)` under the same
  `signature_hash`, reused directly or as a premise.
- **Change signature / add an axiom / write a translation term**: follow the three cross-signature
  paths in §4.1, register the result explicitly, and run `check` again.

```text
命题    = 类型（统一项世界里的 Proposition）
证明    = 程序（该类型的一个值，即 core proof term / Certificate 的 steps）
验证    = Kernel::check(Γ, proof, proposition, signature)
信任    = 该签名被本次编译采用 + 证明逐步可重放；不来自求解器
```

If a candidate certificate produced by SMT/tactics/proof search cannot be completed into `steps`,
the result falls back to `Unproven`—the programmer supplies explicit evidence, or asks the producer
to try another search path. No AI, no export to Coq, and no new concepts are required.

```yaoxiang
# Proposition: a refinement property the compiler cannot prove automatically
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
reasoning to you.

#### 4.4 Layered Dependencies Within the Pipeline

The producers above share the same `Kernel::check` interface, but they have an orchestration order.
Type equality is a prerequisite for every later analysis; ownership/token checking depends on type
information; and refinement-predicate verification depends on the results of the first two layers.
The compiler orchestrates the layers, and an expression that fails at a lower layer does not enter
an upper layer—this avoids wasting search budgets on programs with type errors; **the conclusion of
every layer must still be verified by `check`; the layer order only determines which candidate
certificate is requested first**.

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

### 5. Unification of Three Kinds of Function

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

The core mechanism: a loop invariant `Inv` is the conjunction of refined constraints at the loop
head that are **affected by the loop body**. Let the set of variables assigned in the loop body be
`W`: `Inv` includes the refinement constraints of every variable that is still in scope at the loop
head and whose own type constraints or free variables intersect `W`; constraints on other variables
are unaffected by the loop and remain available as usual. The compiler generates one verification
condition for each exit from the loop body:

| Exit                                                         | Verification condition                              | Meaning                                                       |
| ------------------------------------------------------------ | --------------------------------------------------- | ------------------------------------------------------------- |
| Back edge (normal completion of the body, `continue`)        | `Inv ∧ cond ⇒ wp(path reaching the back edge, Inv)` | Inductive step: the invariant holds again after one iteration |
| `break` (refined variables remain observable after the loop) | `Inv ∧ cond ⇒ wp(path reaching break, Inv)`         | The invariant holds when exiting early                        |

`wp(s, Q)` is the weakest precondition of statement `s`. The assumption set after normal loop
completion is `Inv ∧ ¬cond`; a `return` that exits the function has its return-site obligation
decided according to the local assumption set at the `return` program point.

**`Inv` is not an assumption inside the loop body.** An invariant may temporarily fail between two
assignments—this is the prerequisite for verifying a multi-variable invariant: after `s += arr[i]`
and before `i += 1`, `s == sum(arr[0..i])` does not hold for the old `i`. The assumption sets at
program points inside the loop contain only path conditions established within the current
iteration, assignment facts, and constraints unaffected by the loop; obligations for call arguments
and return values inside the loop are decided according to this local assumption set.

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation refers to i; at initialization i=0; verification: 0 == sum(arr[0..0]) → True
    mut i: UpTo(arr.len) = 0     # Verification: 0 <= 0 <= arr.len → True
    while i < arr.len {
        # The loop body assigns s and i; Inv = { s == sum(arr[0..i]), 0 <= i <= arr.len }.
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

A loop invariant is the type annotation on a variable—the programmer writes types, and the compiler
checks the inductive step. The compiler does not need to "discover" invariants or "perform induction
automatically"—it generates one verification condition for each exit and hands it to the proof
pipeline.

**An invariant must be verified over the entire loop body.** Verifying each assignment individually
is unsuitable for multi-variable invariants: it would judge this correct multi-variable update as a
violation—after `s += arr[i]`, `s == sum(arr[0..i])` should not hold for the old `i` anyway. To
accept correct multi-variable updates, the loop body must not be reverified assignment by
assignment; but if it is not reverified assignment by assignment, a separate criterion is needed to
determine whether the invariant is actually preserved. Otherwise, a loop body that breaks the
invariant would also pass:

```yaoxiang
Inv: (i: Int, s: Int) -> Type = { s == i }

f: (n: Int) -> Int = {
    mut i: Int = 0
    mut s: Inv(i, s) = 0
    while i < n {
        s = s + 5   # Here s ≠ i
        i = i + 1   # At the back edge, s = i + 5 ≠ i
    }
    return s       # The type claims s == i, but in fact s == 5 * n
}
```

The back-edge verification condition `Inv ∧ i < n ⇒ s + 5 == i + 1` does not hold under `s == i`, so
compilation fails and a counterexample is produced. Overall verification does not mean that
"anything goes in the loop body": if the `sum` loop body above is changed to advance `i` first and
then add `arr[i]` to `s`, the back-edge verification condition becomes
`s + arr[i+1] == sum(arr[0..i+2])`, which likewise cannot be derived from `Inv`.

**Comprehensive example: `max`.** The postcondition in §2 requires evidence at `return`, and that
evidence comes from invariant annotations on loop variables:

```yaoxiang
NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }
IsMaxUpTo: (T: Ord, arr: Array(T), n: Int, result: T) -> Type = {
    forall j in 0..n: result >= arr[j]
}
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = { IsMaxUpTo(T, arr, arr.len, result) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
    mut i: UpTo(arr.len) = 1
    mut candidate: IsMaxUpTo(T, arr, i, candidate) = arr[0]   # Initial i = 1: candidate >= arr[0] → True
    while i < arr.len {
        if arr[i] > candidate { candidate = arr[i] }
        i += 1
    }
    return candidate   # Inv ∧ i >= arr.len ⇒ IsMax(T, arr, candidate)
}
```

The back-edge verification condition is computed separately for each of the two paths. On the path
where `candidate = arr[i]` executes, the new `candidate` is greater than the old value, is not less
than any element of `arr[0..i]`, and is not less than `arr[i]`; on the path where it does not
execute, the branch condition gives `arr[i] <= candidate`. On both paths, `0 <= i + 1 <= arr.len`
follows from `Inv` and `i < arr.len`.

#### 6.1 Dependency Tracking: Dependent Types on Mutable Variables

The mechanism above presupposes that the compiler knows that the type annotation of `s`,
`SumUpTo(arr, i)`, refers to `i`—when `i` changes, the type constraint on `s` changes as well. This
requires the compiler to maintain a **type-dependency graph between variables**.

**Data structure**:

```
TypeDepGraph: Map<VarName, Set<VarName>>
# The key is the depended-on variable; the value is the set of variables whose type annotations reference it
# Example: { i: {s}, j: {s, t}, ... }
```

**Construction**: when the type checker processes `mut v: Pred(... x ...) = init`, it resolves
free-variable references in the arguments of `Pred(...)`. If an argument references a mutable
variable `x` in the current scope, the dependency graph records `x → v`. **`v` itself also counts**:
when the free variables of a constraint include `v` (for example, `b: Positive(b)`), record the
self-loop `v → v`. When a variable of a refinement type is assigned, its new value must again
satisfy its own type constraint—after `mut b: Positive(b) = 1`, writing `b = v` (where `v` is a
function parameter) generates the verification condition `Positive(v)`. Because the current program
point has no evidence for it, compilation fails as described in §3.4.

**Trigger**: when a depended-on variable `x` is assigned, the compiler:

1. Finds every variable in the dependency graph that depends on `x` (including `x` itself when there
   is a self-loop)
2. Outside a loop: immediately generates a verification condition for each `v` stating that "the
   current value of `v` satisfies the updated type `Pred(... x_new ...)`", and sends it to the proof
   pipeline; every result other than `Proved` is a compilation error (§3.4)
3. Inside a loop: does not reverify each assignment individually; the exit verification conditions
   introduced at the beginning of this section cover it uniformly. Here, the dependency graph only
   answers "does this loop need to generate invariant verification conditions?"—if a variable
   assigned in the loop body appears in the free variables of some refinement constraint (including
   the constraint's own variable), a verification condition must be generated

**Combined dependencies**: a variable may depend on multiple variables. A type annotation
`{ v: Int; v == x + y }` depends on both `x` and `y`—a change to either triggers reverification.

**Relationship to the proof pipeline**: dependency tracking is the trigger for VC generation, not an
independent verification mechanism. It answers "when must a VC be generated?"—the proof pipeline
answers "does the VC hold?". Assignment order inside a loop body is decided by the exit verification
conditions (see the two counterexamples at the beginning of this section), not by
assignment-by-assignment reverification.

### 7. Termination Checking and Layered Static Verification

**Layers are enabled on demand (`--verify=l0|l1|l2`)**:

| Tier           | Name                                 | Coverage                                                                                                                                                                                                                                                                                                                  | Z3 overhead |
| -------------- | ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| `L0`           | Fast checking                        | Ordinary type and ownership-structure checking; skips refinement-predicate proofs, termination proofs, and SMT cuts of ownership back edges                                                                                                                                                                               | Zero Z3     |
| `L1` (default) | Lazy refinements + explicit measures | Invokes Z3 on demand only when a module contains refinement constraints, an explicit `Terminates(m)`, or a cross-loop borrow guard requiring exact decision (`smt_cut`); ordinary straight-line code and regular loops use zero Z3; an unannotated `while` loop with refined variables does not implicitly report `E4021` | On demand   |
| `L2`           | Strict verification mode             | In addition to `L1`, enables fully automatic termination proofs for `while` loops whose measure variables have refinement annotations (strategies 1–4; supports pure read-only length calls invariant under loops such as `list.len(nums)` / `nums.len()`); reports `E4021` when proof fails                              | On demand   |

This yields two implications:

- **Loops**: a bare `while` does not enter termination checking; the default `L1` tier checks only
  loops with explicit `Terminates(m)`; under `L2`, `while` loops whose measure variables have
  refinement annotations (such as `i: UpTo(n)`) enter automatic termination proving.
- **Recursion**: functions with explicit `Terminates(m)` annotations are checked at every recursive
  call site under both `L1`/`L2` for strict decrease of the measure and well-foundedness (violations
  report `E4022`).

Under `L2`, automatic termination proving first explores for a measure automatically; loops that can
be proved pass. If exploration fails and no explicit measure is supplied, compilation fails.
Automatic exploration runs only under `L2`: `L1` verifies only explicit `Terminates(m)`, and `L0`
skips termination proofs. There is no **annotation-syntax** escape hatch—the measure and termination
proposition are written in type position, with no new syntax such as `decreases`. See §6.9 for the
measure and explicit fallback forms.

#### 6.1 Design Principles

The compiler automatically extracts the information required for termination proofs from two places:

1. **Variable type annotations**: bounds in refinement types (for example, `UpTo(n)` provides the
   upper bound `n` and lower bound `0`)
2. **Loop-body operations**: the operation applied to a variable on each iteration

The compiler tries four measure-synthesis strategies in priority order and stops when it finds one.
The four strategies are a **restricted template sequence for measure exploration**. Their input
consists of refinement constraints (strategies 1–4 all begin with "a variable of bounded type"), not
"code evaluated at compile time"; they are the automatic and manual sides of the same mechanism as
the explicit measure in §6.9.

**The four strategies only propose candidate measures; there is only one set of acceptance
obligations.** Regardless of the strategy that produced a candidate, the obligation is always the
same: when the loop condition holds, the measure is nonnegative, and on **every path through the
loop body that reaches the back edge**, the measure strictly decreases (paths are enumerated
according to branches within the body, and each path's guard supplies its branch condition). When an
assignment occurs inside a conditional branch, only paths that pass through that branch obtain the
decrease from that assignment; paths that bypass it must satisfy the requirement through another
basis for the same measure, and no path may be omitted. Therefore, in strategies 3 and 4, "decreases
every time" means that it decreases on every path, not merely that the assignment appears somewhere
in the loop body:

```yaoxiang
while i > 0 {
    if c { i = i - 1 }   # On the path where c is false, i does not change: no measure based only on i decreases
}
```

The example has no provable measure (if `c` is always false, the loop does not terminate), so both
automatic exploration and an explicit measure can only conclude that termination cannot be proved.

> **Measure exploration is exploration, not inference.** Exploration enumerates only templates
> (linear rank, violation count, bounded patterns, multiplicative scaling) and does not guarantee
> that a solution exists—general measure inference is generally undecidable (it reduces to the
> halting problem). Cases outside the templates must therefore be supplied explicitly by the
> programmer (§6.9), or compilation fails.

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
bounded-type annotation. This includes `i += const`, `i -= const`, and interval-contraction patterns
such as binary search:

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

> ⚠️ **Current status: experimental strategy; whether to include it will be decided during stage 3
> implementation based on practical feasibility.** This strategy is effective for adjacent swaps
> (bubble sort, insertion sort), but cannot automatically prove non-adjacent operations (quicksort
> partition, heapsort sift-down). The coverage boundaries are listed below. If stage-3 validation
> shows that it is infeasible, the strategy will be removed or deferred to future work.

The central insight: **the specifications written by the user are material for compiler reasoning.**
The compiler does not need a built-in definition of "what it means to be sorted"—it reads the
definition of `Sorted` and automatically extracts a measure from it.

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

| Algorithm      | Operation pattern | Can strategy 2 prove it? | Reason                                                      |
| -------------- | ----------------- | :----------------------: | ----------------------------------------------------------- |
| Bubble sort    | Adjacent swap     |            ✅            | violation_count decreases strictly on every swap            |
| Insertion sort | Adjacent movement |            ✅            | Every shift eliminates one violating pair                   |
| Selection sort | Non-adjacent swap |            ❌            | A single swap may increase violation_count                  |
| Quicksort      | partition         |            ❌            | Non-adjacent operations do not guarantee monotonic decrease |
| Heapsort       | sift-down         |            ❌            | Tree operations make violation_count non-monotonic          |

**Complementary strategies**: for quicksort, contraction of the `low < high` interval can be covered
by strategy 1 (a linear rank function)—the outer partition recursion halves the interval each time.
Strategies 1 and 2 provide complementary coverage, and most real algorithms can be proved
terminating by one or the other. However, generalizing strategy 2 (to non-adjacent operations and
tree operations) remains an open problem.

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
measure `upper_bound - v` decreases by `const` each time and has lower bound 0. This is a degenerate
case of strategy 1 that the compiler handles first for speed.

Applicability: the assignment must execute on every path through the loop body that reaches the back
edge (see the acceptance obligations in "6.1 Design Principles"). An assignment to `v += const`
inside a conditional branch does not qualify for this strategy.

#### 6.5 Strategy 4: Multiplicative Scaling Measure Template

For `v *= const` (where `const > 1`), when the variable has upper- and lower-bound type annotations,
the compiler has a built-in logarithmic measure template `ceil(log_const(upper/v))`; multiplying by
`const` decreases the measure by 1.

This likewise requires the multiplication to execute on every path through the loop body that
reaches the back edge.

```yaoxiang
mut i: Positive(i) = 1
while i < n {
    # 编译器自动推导：度量 ceil(log₂(n/i))，每次乘 2 度量减 1
    i *= 2
}
```

#### 6.6 Separation of Termination and Correctness

Termination proving and correctness proving are independent:

- **Termination**: the four strategies above automatically prove that the loop exits after finitely
  many steps; when exploration fails, the programmer supplies a measure in type position (§6.9)
- **Correctness**: whether the loop body advances toward the target type is checked by the
  compile-time proof pipeline through verification conditions

If both pass → compilation succeeds. If termination is proved but correctness fails → compilation
error and counterexample. If correctness is proved but termination cannot be proved → compilation
error identifying the variable or operation that could not be analyzed. If both fail → compilation
error reporting both failure reasons separately.

#### 6.7 Termination Checking for Recursive Functions

For recursive functions with refinement signatures, the compiler checks parameter decrease at every
recursive call site:

```yaoxiang
gcd: (a: NonNegative(a), b: NonNegative(b)) -> Int = {
    if b == 0 { return a }
    return gcd(b, a % b)  // The compiler explores: the well-founded-order measure of (b, a % b) decreases → termination
}
```

Parameter decrease is the strongest automatic path (structural recursion). When exploration fails,
the programmer explicitly supplies a measure in type position (§6.9).

#### 6.8 Hard Boundaries

For `i = f(i)`, where `f` is neither invertible nor closed nor preserves any monotonicity—automatic
termination proving is mathematically impossible. Compilation error:

> This loop cannot be automatically proved to terminate. The loop variable depends on the
> unanalyzable function `f`. Use an iteration pattern that the compiler can analyze, or give the
> loop a name and provide a measure in type position (§6.9).

Static proof failure is an expected capability boundary. Code that cannot be statically proved safe
must not compile. Even when an explicit measure is provided, one kernel-verified certificate must be
supplied for each of decrease and well-foundedness —an incorrect measure is rejected with a
counterexample; a human may fail to prove termination, but may not prove it incorrectly.

#### 6.9 Explicit Measures: `Terminates`

When automatic exploration cannot find a measure, the programmer writes the measure in **type
position**—using the same mechanism as `Positive(b)` and `IsMax(T, arr, result)` (the application of
a predicate), with no new syntax:

```yaoxiang
// 测度：普通函数，可单测、可复用、不参与运行时
gcd_measure: (a: Int, b: Int) -> Int = { b }

// 终止分量长在函数自己的类型位
gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}

// 循环：绑定名即锚点，测度按名字获得作用域内的量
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
to, eliminating the "an anonymous construction cannot be referred to" blind spot.

> **The body must end in a value**: the value of a loop is the value of its body block (§2.9), and
> the value of a block is its tail expression. If the tail is an assignment statement (such as
> `{ i = i + 1 }`), the block value is `Void`, and `return acc` would return `Void` from `-> Int`,
> so the types would not hold. This example therefore explicitly writes `i` as the tail expression.
> This does not change the measure's semantics—the measure `n - i` is a **state expression**,
> independent of the loop's value type.

**`Terminates` is a built-in predicate**, belonging to the same core primitives as `Int` and
`Never`. It is the only predicate whose body is **written by the compiler on the user's behalf**—its
assertion ("the measure decreases strictly at every recursive call site/loop back edge") is embedded
in the computation structure, so user-written predicates cannot refer to the function body or loop
body and cannot express it with the predicate-definition syntax described in the syntax section. The
built-in surface is therefore limited to this one name.

**Arity**. `Terminates(FnType, m)` and `Terminates(m)` are two arities of the same predicate, not
two separate constructs:

| Form                    | Anchor                        | Use                                                  |
| ----------------------- | ----------------------------- | ---------------------------------------------------- |
| `Terminates(m)`         | Name of the enclosing binding | Recursive functions and loops—the default form       |
| `Terminates(FnType, m)` | Explicit function type        | Cases such as mutual recursion with no unique anchor |

The two are essentially identical: a termination obligation always applies to "the computation
annotated at the type position where the refinement occurs."

**The measure does not constrain the return type.** A measure may be an expression of any type (it
is not required to be a natural number); strict decrease is determined by the well-founded order
available for that type. Whether the measure is well-founded (for example, whether it is `>= 0` when
it returns `Int`) is an **independent obligation**, just like the decrease obligation; the producer
produces a candidate certificate and `Kernel::check` verifies it. **Both obligations must be
`Proved`**: if either is disproved, compilation fails with a counterexample; if either cannot be
proved, compilation fails and the diagnostic provides a direction to investigate (whether the
measure's lower bound holds and whether recursive arguments truly move in that direction). If only a
measure is written and its well-foundedness cannot be proved, "termination" is merely an unproved
assertion and must be reported as `Unproven` under §12.2; it must not be silently accepted. On
platforms where the solver cannot determine the obligation, it is likewise treated as unproved.

**Relationship to automatic exploration**: an explicit measure is input to the producer after
exploration fails and does not open a separate pipeline. Once the measure is provided, the producer
still produces candidate certificates and hands them to the same `Kernel::check` to verify decrease
and well-foundedness; if they do not hold, compilation fails with a counterexample.

For obligation generation, the decision pipeline, diagnostic directions, and the sharing of measures
(SCC) in mutual recursion, see
[RFC-027a: Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md).

### 8. Certificate Producers: SMT / Tactics / Proof Search Are All Untrusted

In this design, SMT solvers, tactic scripts, and proof-search procedures all have the same role:
**certificate producers**. They are untrusted: the compiler does not treat their return values as
proofs, only as hints that a candidate certificate has been found. The only trusted component is
`Kernel::check(Γ, proof, proposition, signature)` (§4).

#### 8.1 Trust Model

- **The kernel is the verifier**: `check` replays the steps of `proof` according to
  `signature.rules` (§4.2) and verifies that every `GammaVar` matches the entry Γ. It does not
  invoke a solver, parse `unsat`, or read producer logs.
- **The producer is the searcher**: given Γ, `proposition`, and `signature`, the producer makes a
  best effort to provide a core proof term or `Certificate`. Whatever it returns or claims does not
  constitute `Proved`.
- **`Unsat ⇒ Proved` is forbidden**: `unsat` says at most that "the producer found no countermodel
  under its own translation and theory." It is not a proof and does not guarantee that the steps of
  `proof` exist. Mapping `unsat` directly to `Proved` is equivalent to outsourcing the trust root to
  the solver, directly contradicting the pure-function kernel in §4. **This RFC explicitly forbids
  that mapping.**
- **`sat` is not sufficient for `Disproved` either**: `sat + model` is only a candidate
  counterexample supplied by the producer; it must become a refutation certificate decidable by
  `Kernel::check` (replayed under the signature's refutation rules, or computed by a kernel-direct
  rule showing that "the two sides differ after normalization"; see §12.1) before it can yield
  `Disproved(model)`; an unconfirmed model returns `Unproven`. Translation distortion (for example,
  fidelity issues with integer literals, issue #561) can make `sat` carry a spurious model; trusting
  it blindly would falsely reject valid programs.
- **`unknown` / timeout / exhausted budget ⇒ `Unproven`**: the diagnostic includes the unresolved
  proposition, reason, and evidence-supplement prompt (§12.3), and must not be downgraded to an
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
changes the requirement that they "submit a replayable certificate." SMT-LIB 2.6 remains the
translation target (an ISO standard natively supported by Z3, CVC5, MathSAT, and Yices); the default
backend is Z3 and the alternative is CVC5, selectable at compile time—**SMT-LIB is an input format
for the producer, not a trust boundary**. There is no "generic solver abstraction layer" and no
"generic producer abstraction layer": the producer's output contract is "submit a core proof term or
`Certificate`."

#### 8.3 From `unsat` to a Valid Certificate: Registration of Translation Rules

For `unsat` to become useful, the producer's theory must first be folded into rules registered by
`signature`. For example, the linear-arithmetic fragment registers a set of `linarith` rules in the
`manifest` of a `kind=Axiom` library in `libraries` (including their applicable sorts and premise
shapes); the SMT-LIB `unsat` result is expanded by a **proof-producing adapter** into a sequence of
`ProofStep`s for those rules and then passed to `check`. The adapter is itself an untrusted
producer: its steps are still replayed individually. The proof format (Alethe or a proprietary step
format) is left to an implementation decision; the kernel recognizes only rules registered in the
signature.

This requirement changes "trusting Z3's unsat" into "trusting that the `linarith` rules are
registered in the signature and that the certificate is checkable step by step." Translation bugs no
longer rely on the hope that "some other test will expose them"—if the resulting certificate has
missing steps or uses the wrong rule, `check` immediately returns `Unproven`. An `unsat` result for
an unregistered theory must never enter the `Proved` path.

**Translation fidelity is a prerequisite obligation of the producer.** For every operator, the
SMT-LIB encoding must have the same semantics as the language's evaluation semantics for all inputs.
Rule registration and certificate replay only guarantee that "the rules are used correctly"; they
cannot guarantee that "the proposition was translated correctly." Counterexample: for the predicate
`{ a >= a / 2 }`, the path condition for `a` is `-1 <= a <= 0`. In the language, `-1 / 2 = 0` and
`-1 >= 0` is false; SMT-LIB's integer `div` is Euclidean division, so `-1 div 2 = -1` and `-1 >= -1`
is true—the "holds" result obtained from the SMT encoding is wrong under the language's semantics.
Therefore, the encoding of every operator is pinned by differential testing: the same batch of
values must produce identical results when evaluated by the compiler and by SMT. An operator whose
semantics differ from the SMT-LIB operator must either be explicitly rewritten within a fragment of
registered rules or be classified as not translatable—an obligation containing that operator returns
`Unproven` and must not be approximated with a "nearby SMT-LIB operator." The semantics of integer
`/` and `%` for negative operands are specified by the SPEC; until the SPEC defines them, they are
non-translatable operators.

Before the proof-producing adapter is implemented, a **conservative degradation** is permitted:
arithmetic fragments use kernel-direct rules (structural equivalence, constant folding,
βδι-reduction) and entries from registered proof libraries; the producer's `unsat` is attached only
as a `ProducerHint` to the candidate proof and does not independently trigger `Proved`. A missing
certificate always yields `Unproven`; the degradation scope, duration, and user-visible diagnostics
must be documented, and changes in behavior class D require a decision.

#### 8.4 Budgets (for Producers, Not the Kernel)

Budgets constrain producer search, not the correctness of `check`—`check` is deterministic replay,
and its number of steps is determined by the certificate length.

| Budget dimension               | Default    | Description                                                                   |
| ------------------------------ | ---------- | ----------------------------------------------------------------------------- |
| Search steps                   | 10,000     | Maximum solver/search steps for the producer; exceeding it returns `Unproven` |
| Time                           | 100ms      | Maximum search time per obligation                                            |
| Quantifier instantiation depth | 3          | Nested-quantifier depth translated by the producer                            |
| Certificate replay steps       | Hard limit | Maximum `steps.len()` for `check`; exceeding it ⇒ `Unproven`                  |

Exceeding the budget returns `Unproven`, a compilation error + predicate location + a one-line
budget summary (§12.3). There is no degradation, no runtime check, and no silent pass.
Dependent-type pre-reduction (`factorial(5) → 120`, `append([1,2],[3]) → [1,2,3]`) is performed by
kernel-direct rules and consumes no producer budget.

The producer search budget and the kernel replay-step limit are independent: the kernel
deterministically replays according to certificate length and does not scale with the producer
budget; exceeding the replay-step limit likewise returns `Unproven`.

#### 8.5 Relationship to Three-Valued Results, Γ, and q Erasure Readings

Constant-equality facts in `Γ` (§12) are Γ facts available to producers; q is an erasure/ownership
reading (011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings retires, while
the `n: N` pin is retained; `q=0` evidence is no longer an independent `EvidenceRef` source. §3.5's
"path conditions are background knowledge" is refined here to "path conditions are the signature's
local Γ context, passed to `check` with the entry Γ"; certificates do not carry a `context` field.

#### 8.6 wasm and Backend Differences

Under wasm, where Z3 is unavailable (the SMT code is excluded by
`cfg(not(target_arch = "wasm32"))`), the producer has one fewer search path and degrades to
`Unproven` (conservative, accepting less). This is unrelated to "whether signatures match": under
the same `signature`, native has one more producer candidate while wasm has one fewer, and the
behavior of `Kernel::check` is exactly the same. The existing native/wasm difference table (§Open
Questions) is interpreted in terms of "producer availability," not "decision precision."

Programmers do not need to know that SMT exists. The mental model is: **the compiler passes when it
can verify a proof under the current signature; otherwise it reports Unproven and prompts for
evidence—if the automatic producer cannot find one, write a proof function (a first-class form of
explicit evidence) and give it to the kernel.**

#### 8.7 Acceptance Tests

The four acceptance-test groups of R-22:

- **Adversarial testing**: forged Γ assumptions, forged `GammaVar`, forged `unsat`, spurious models,
  unregistered axioms, cross-signature reuse, unknown `space`, and proof functions with incorrect
  types;
- **Mutation testing**: deleting one check (Γ membership, signature hash, final conclusion, or
  counterexample confirmation) must turn the corresponding test red;
- **Regression**: old accepted programs + corpus differential testing; behavior-class D changes
  regenerate the baseline in the same commit;
- **Scope/diagnostics**: the three elements of `Unproven` (proposition/reason/location), verifiable
  `Disproved` counterexamples, and a one-line budget summary.

Acceptance goals: zero false acceptance; permanently failing tests covering all the above entry
points; identical conclusions on native and wasm under the same signature.

### 9. Composition of Compile-Time Predicates

Compile-time predicates are functions that return Type, and composition is implemented naturally
through function composition:

```yaoxiang
SortedNonEmpty: (T: Ord, arr: Array(T)) -> Type = {
    Sorted(T, arr) and NonEmpty(arr)
}
```

### 10. Code Examples

The `forall … in …` quantifier bodies and `{ s: Int; … }` binding-variable bodies in this section
are target forms that the current parser does not accept; see "Detailed Design → Syntax" for the
current implementation status.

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

### 11. dispatch Dispatch Pipeline: Unified Compile-Time and Runtime Dispatch

**Implementation status**: automatic dispatch (`dispatch`) is not implemented, and the current
compiler has no Runtime mode. All runtime free variables are currently handled in CompileTime
mode—if they cannot be proved, compilation fails (§3.4), and no runtime check is inserted. This
section, as well as Runtime mode in "Runtime Representation" and "Backward Compatibility," is a
design target rather than current behavior.

`assert` and `Assert` are two sides of the same refinement-type primitive. The dispatch pipeline
`dispatch` automatically chooses between compile-time proving and a runtime check according to
**whether the predicate's free variables are available at compile time**:

| Criterion                                                                                        | Mode            | Behavior                                                                                                                                                                               |
| ------------------------------------------------------------------------------------------------ | --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| All free variables are known at compile time (generic parameters, compile-time constants)        | **CompileTime** | Enter the proof pipeline: the producer submits a candidate proof term/certificate → `Kernel::check` → Proved erases / Disproved is a compilation error / Unproven prompts for evidence |
| Some free variables come from runtime state (function parameters, external input, mut variables) | **Runtime**     | Insert a runtime check and inject refinement facts into the flow-sensitive assumption set Γ; runtime Bool checks do not enter certificates                                             |

**Key point**: "cannot decide" and "disproved" are different outcomes. In CompileTime mode, Unknown
requires proof (there is no silent degradation); in Runtime mode, the proposition has no truth value
at compile time—no matter how strong the prover is, it cannot produce a universally true proof for
"the user might enter a negative number," so a runtime check is the only sound choice. Runtime
checks are value-level behavior, do not enter certificates, and do not replace kernel proofs.

### 12. Flow-Sensitive Assumption Set Γ: Strongest-Postcondition Propagation

The compiler maintains a flow-sensitive assumption set Γ that tracks the propositions known to hold
at each control-flow point.

**SP (strongest-postcondition) propagation**:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
y = x + 1           // Γ = {x > 0, y > 1}  ← SP propagation
```

**Kill set for mut variables**: after a `mut` variable is reassigned, all assumptions involving that
variable are removed from Γ:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
mut x = x - 5       // Γ = {}  ← x > 0 is killed
```

This is a hard soundness requirement—once a variable's value changes, old assumptions are invalid.

**Branch confluence**: when IF/ELSE or match branches are merged, Γ takes the intersection of the
branch assumptions. Only propositions that hold on every path are carried out of the branch.

**Equality bridge (Γ equality facts)**: constant-equality facts in Γ are background knowledge for
elaboration and type equality. Within the guard branch of `if y == 42 { f(y)(y) }`, Γ records
`y == 42`, and the call follows the existing path for `f(42)`; the verification condition
`{y == 42} ⇒ {y ≡ 42}` uses the existing entailment decision. q is an erasure/ownership reading
(011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings retires, while the `n: N`
pin is retained; Γ facts are passed to the kernel with the entry Γ, and certificates do not carry
`context`.

#### 12.1 Definition of Equality (defeq)

This section was added by RFC-039: the equality bridge above provides Γ equality facts, and q is
handled as specified in 011c §5.6. This section completes the definition of equality itself, the
place where Unproven lands for type equality, and the diagnostic shape.

Equality is the sole equivalence relation on types. It is given by exactly one rule: the two sides
are **identical** after each is normalized.

- **Normalization** consists of three kinds of reduction: δ unfolds type aliases and definitions; β
  reduces type families and dependent-type applications; and ι normalizes literal types—the identity
  of a literal type depends only on its value, not on its source spelling (`03` and `3` are the same
  type).
- **Identity** is fully structural: type constructors have the same name, and arguments are
  identical one by one. Equality does not read cache keys or rendered text, and does not perform any
  reasoning about refinement predicates.
- **Subtyping is an independent relation**: `A <: B` is decided by the subtyping rules; the fact
  that `A <: B` and `B <: A` both hold is not the definition of equality. Bidirectional subtyping
  would mix covariance and interface duck-typing rules into equivalence, contaminating the notions
  of "assignable" and "equivalent."
- **Different predicates for `Refined` ⇒ Unproven**: when the base types are the same but the
  predicates differ, the compiler returns Unproven rather than Disproved. Predicate equivalence
  belongs to the assumption-set Γ layer (the equality bridge above and the subsequent Γ equality
  rules); until that layer is implemented, the compiler can only say "cannot decide."

The failure surface of equality is consistent with the three-valued algebra in §4.1: both sides
normalize successfully and are identical ⇒ `Proved`; both sides normalize successfully but differ ⇒
`Disproved`; either side fails to normalize ⇒ `Unproven` (budget exhausted or capability boundary).
**A reduction failure does not produce `Disproved`**—being unable to compute does not mean being
unequal.

Equality is a pure decision procedure: it **does not bind** type variables, and success accepts the
types without leaving an instantiation. At decision points (assignment, actual argument, return
position), unification is attempted first; after unification fails, equality may be used, but any
partial bindings produced by the unification attempt must first be rolled back. Without rollback, an
attempt judged unequal leaves bindings behind and contaminates subsequent inference.

#### 12.2 Unproven ≠ False: Its Place in Type Equality

The three-valued algebra in §4.1 applies to every obligation point, and type equality is one of
them. This section grounds "Unproven ≠ False" at this layer.

- When an obligation point returns `Unproven`, the compiler **must** report a compilation error and
  must not allow the code through. The diagnostic must prompt for evidence: in the refinement
  domain, write a proof function or reference a proof library entry (§4.3); in the equality domain,
  provide a normalizable form; changing signatures or adding bridging axioms follows the three
  cross-signature paths in §4.1.
- `Unproven` and `Disproved` must be distinguishable: `Disproved` carries a counterexample (a
  concrete assignment or the two unequal sides), whereas `Unproven` carries the unresolved
  proposition and its reason. Rendering `Unproven` as "does not hold" is an incorrect report.
- `Unproven` **must not** be downgraded to an internal compiler error (E8001). E8001 denotes only an
  internal consistency failure of the compiler; exhausted budgets and capability boundaries are
  boundaries of compiler reasoning and belong in user-facing diagnostics (RFC-013 "Message Quality
  Specification" §5).
- `Unproven` **must not** be silently accepted. When a decision point ends in failure, the
  user-visible diagnostic must come only from the existing failure path; no second diagnostic path
  is added, and inability to decide does not cause acceptance.

#### 12.3 Diagnostic Shape

An `Unproven` diagnostic must contain all three of the following; missing any one makes it
incomplete:

- **Unresolved proposition**: renderable proposition text (a refinement constraint, the two sides of
  an equality, or a termination measure);
- **Reason**: a capability boundary (beyond the kernel's inference rules), budget exhaustion, or an
  unbound symbol name—one of these;
- **Location**: a source location. A decision point with genuinely no location uses a default
  location, and the implementation comment must state the reason.

Budget details are presented as a **one-line summary** (for example, "budget 10000 steps, 10000
steps used"). Full step counts, solver-internal traces, and failure shapes go to the verbose channel
or logs, not to default output.

This section formally relaxes §4.1's "Unproven → compilation error + unresolved proposition +
budget-consumption report": the substance remains unchanged—the user must still distinguish "cannot
compute this" from "does not hold"; only the granularity of the "budget-consumption report" is
relaxed. The reason is that full step counts provide no actionable value to the user (the user
cannot modify the program based on them) and drift with implementation details; after limiting this
to a one-line summary, diagnostic stability and readability improve, while distinguishability is
guaranteed by the "reason" field.

The "evidence-supplement prompt" for `Unproven` belongs in the diagnostic's **reason** field: a
capability boundary explains that the current `signature.rules` are insufficient, budget exhaustion
provides a one-line summary, and an unbound symbol name identifies the name for which evidence is
needed. See RFC-013's draft code table (E4023 / E2031) for the division of responsibility between
general `Unproven` and refinement-specific codes.

### 13. Erasure Model: Proofs/Certificates Are Retained at Compile Time and Erased at Runtime

Four kinds of "erasure" must be distinguished, because they act on different objects:

| Object                                                                            | Compile time                                                                                                            | Runtime                                                                                              | Basis                 |
| --------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | --------------------- |
| `ProofTerm` / `Certificate` (a proof verified by `Kernel::check`)                 | Retained: `Proved(checked)` enters the compile-time cache for incremental reuse and checking Σ construction obligations | Completely erased: no runtime code is generated and no data slot is occupied                         | §4.1, §4.2            |
| `q=0` compile-time value parameters / `n: N` pins / Σ witness fields              | Compile-time values/erasure readings exist; Σ witnesses exist as evidence obligations (§14)                             | No slot is occupied; `CreateStruct` contains only data fields; value-level `b.w` is rejected (E1114) | 011c §5.6, I4/I6, §14 |
| `TypeLevel` type-level terms / indices                                            | Exist as type/index information                                                                                         | Completely erased; not included in the runtime layout                                                | 011c §5.7             |
| Bool checks inserted by dispatch in Runtime mode (design target, not implemented) | Value-level checks, not witnesses/certificates                                                                          | Retained and executed at the value level                                                             | §11                   |

**Proofs/certificates are compile-time objects.** After `check` succeeds, `Proved(checked)` lives
only at compile time: it pins the fact that "this obligation has been verified under
`signature.hash`," and the cache key contains `signature_hash + proposition + proof`, so changing
the signature invalidates it (§4.1). Proofs are neither needed nor permitted at runtime—type-level
proofs have been erased, and `q=0` slots, `n: N` pins, TypeLevel terms, and Σ witnesses likewise do
not occupy the runtime layout (quantifier reading I4 "Erasure Completeness", I6 "witness erasure ≠
runtime check").

**Runtime checks are unrelated to proofs.** When §11 dispatches to Runtime mode, it inserts a
value-level Bool check that inspects runtime values; this check is value-level behavior and does not
enter certificates. Retaining it does not violate "proof erasure at runtime"; the two act on
different objects and do not replace one another: witness erasure, proof erasure, and check
retention.

**Consistent with the unified term world**: propositions, proofs/certificates, `q=0` terms,
TypeLevel terms, and Σ witnesses are all compile-time terms in the same system. Erasure is defined
uniformly by the single rule "compile-time terms do not enter the runtime layout"; no separate rule
is introduced. For how Σ record fields become evidence obligations, how constructors produce proofs,
and how `b.w` is used at type level, see §14. `Proved(checked)` is cached under
`signature_hash + proposition + proof`, and changing the signature invalidates it.

### 14. Dependent Record Σ: Evidence Fields, Construction, and Type-Level Use

A Σ dependent record is a **record type** in the unified term world: later fields may refer to the
names of earlier fields. The records in this section are a source of obligations for the proof
kernel in §4—the constructor must provide a proof/certificate verified by
`Kernel::check(Γ, proof, proposition, signature)` for every evidence field; proofs are retained at
compile time and erased at runtime as described in §13.

This section gives the complete semantics: location rules (§14.1), construction and layout (§14.2),
generics (§14.3), cross-module export (§14.4), type-level use (§14.5), and immutability and
diagnostics (§14.6). Generics, cross-module behavior, and type-level use are all defined here rather
than deferred.

#### 14.1 Field Location Rules: The `space` Template Criterion

Suppose the fields of a record declaration `R` are `f₀, f₁, …, fₙ₋₁` in source order, and the type
of field `fᵢ` is `Tᵢ`. Classification has three steps: **first determine `space` (Data / Proof /
TypeLevel), then determine argument locations (predecessor / self / forward), and finally determine
the field category**. There is no cross-field inference and no guessing from field names:

**First step (the `space` template criterion, the sole criterion).** Normalize `Tᵢ` and take the
value obtained by instantiating the `SortDecl.space` template (§4.1):

- `space = Proof` (after `Tᵢ` reduces, it is a proposition / refinement type / `Assert` /
  `Terminates` / the result of a proof family) ⇒ enter evidence classification;
- `space = Data` (`Tᵢ` is `Int`, `Array`, `Vec`, an ordinary record, or a **data type-family
  application**) ⇒ **data field**, regardless of how many predecessor fields it references;
- `space = TypeLevel` (a type-level record/term or index) ⇒ **compile-time field**, used at type
  level and erased at runtime; it does not enter the evidence location rules;
- If `space` cannot be resolved ⇒ report an error at declaration time; the kernel and field
  classification read only the resolved three-valued result.

When `Array(Int, n)` references the preceding data field `n`, it changes the "length of the data
slot" and does not generate a proof. Classifying it as a witness would erase the buffer from the
runtime layout—the misclassification this section is intended to eliminate. `space` is computed from
templates in `signature.sorts` / library manifests, and `Kernel::check` and field classification
read the same registration; `And(P,Q)`, `ExistsI`, and `Acc` follow the singleton-elimination
criterion in 011c §5.7.

**Second step (the location criterion).** This applies only to `space = Proof` and
`Tᵢ = P(a₀,…,aₖ)`, and is divided into three cases according to the locations referenced by the
arguments:

- If all arguments are **strict predecessor data fields** `fₕ (h < i)`, **compile-time constants**,
  **compile-time value parameters** (q=0 parameters such as `Rows` and `Cols` of `Matrix` in RFC-011
  §4.1 / SPEC §4.3), or **type parameters** ⇒ the third step classifies it as evidence. After
  instantiation, a compile-time value parameter receives a concrete constant and is counted as a
  compile-time constant (exactly as specified in SPEC §8.3.1); an uninstantiated open term remains
  an `Unproven` decision at the construction point (§14.3);
- If an argument **is `fᵢ` itself** (a self-referential refinement such as `v: Pos(v)`) ⇒ the third
  step classifies it as a **data field (admission)**: the field carries a value, and the `Refined`
  constraint checks only its own value rather than proving facts elsewhere;
- A **forward reference** to a later field `fₕ (h > i)`, a **reference to another evidence field**,
  or **using `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed:
  `P(fᵢ, fₕ)`; pure self-reference `P(fᵢ)` is the admission case in the preceding row) ⇒ reject at
  declaration time. A `P` whose kind is a data family is a separate category, determined in §14.3 at
  declaration/instantiation.

**Third step (the category criterion).** `space=Data` ⇒ data field; `space=Proof` + predecessor
arguments (including compile-time value parameters / compile-time constants / type parameters) ⇒
evidence; `space=Proof` + self-reference ⇒ data field (admission); `space=TypeLevel` ⇒ compile-time
field (type-level, erased).

| #   | Shape                                                                                                                                                                                                                                       | Classification                                                        | Quantity               | Runtime layout                                                                                                                     |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- | ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` and all arguments are strict predecessor data fields / compile-time constants / compile-time value parameters / type parameters (positive example `w: Pos(v)`)                                                                | **evidence / witness field**                                          | `Some(Quantity::Zero)` | Does not occupy a slot, does not enter `CreateStruct`, and `base` does not enter the runtime layout                                |
| 2   | `space=Data`: ordinary value types (`n: Int`), data type-family applications (positive example `data: Array(Int, n)`), ordinary records                                                                                                     | **data field**                                                        | `None`                 | Occupies a data slot and enters `CreateStruct`                                                                                     |
| 3   | `space=Proof`, but an argument is `fᵢ` itself (self-referential refinement `v: Pos(v)`)                                                                                                                                                     | **data field (admission)**                                            | `None`                 | Occupies a data slot; at the construction point, the `Refined` constraint is checked under the existing obligations in §3.1 / §3.3 |
| 4   | `space=Proof`, but there is a **forward reference** to a later field `fₕ (h > i)`, a **reference to another evidence field**, or **mixing `fᵢ` itself as an evidence argument with other fields** (SelfMixed; pure self-reference is row 3) | **Illegal**: rejected at declaration time, with no silent degradation | —                      | No field is produced                                                                                                               |
| 5   | `space=TypeLevel` (a type-level record/term or index)                                                                                                                                                                                       | **compile-time field (type-level)**                                   | `Some(Quantity::Zero)` | Does not occupy a slot, does not enter `CreateStruct`, and does not enter the evidence location rules                              |

The five rows are not conflated: row 2 says that all ordinary value types/data families are data
fields; row 3 says that a proposition family with **pure** self-reference is an admission data
field; row 4 says that a proposition family with an invalid location is always rejected at
declaration time; and row 5 covers compile-time fields for type-level terms/indices. **SelfMixed
belongs in row 4**: pure self-reference `P(fᵢ)` is an admission data field in row 3, whereas
`P(fᵢ, fₕ)` mixes the field itself with another field as evidence arguments and is rejected at
declaration time; the two are distinguished by whether the free-name set is exactly `{fᵢ}`. **There
is no "forward references also count as data fields" path**—a forward reference neither occupies a
data slot nor enters `runtime_field_index`.

**A witness may depend only on strict predecessor data fields.** The arguments of an evidence field
`fᵢ: P(fₕ,…)` must not reference another evidence field, must not forward-reference a later field,
and must not use `fᵢ` itself as an evidence argument (pure self-reference is the admission data
field in row 3 of §14.1, while mixing self-reference with other fields is the SelfMixed
declaration-time rejection in row 4); the kind criterion for `P` is given in §14.3. This "space
template + strict predecessor + data fields only" rule guarantees that, when the construction point
reaches `fᵢ` in declaration order, all arguments already have compile-time values, the proposition
is closed, and it can be passed to `check`.

**Positive example (evidence) and counterexample (data family):**

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }        // space=Proof

Box: Type = {                            // Positive example: w is evidence
    v: Int,          // f0 data field
    w: Pos(v),       // f1 evidence: P=Pos is Proof, and argument v is a strict predecessor data field => q=0
    z: Int,          // f2 data field; runtime index = 1 (skipping w)
}

Buf: Type = {                            // Counterexample: data is still a data field
    n: Int,                 // f0 data field
    data: Array(Int, n),    // f1 data field: Array is a Data family, n only determines the length and does not generate a proof
                            // Runtime index = 1, occupies a slot, and enters CreateStruct
}

Admission: Type = {                      // Self-referential refinement: data field, not evidence
    v: Pos(v),              // Proof family, but the argument is itself => admission (row 3 of the table)
}

// Compile-time value parameters as evidence arguments (RFC-011 §4.1 / SPEC §4.3, §8.3.1)
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    _assert_rows: Assert(Rows > 0),   // Rows is a compile-time value parameter (q=0) => evidence
    data: Array(Array(T, Cols), Rows), // Array is a Data family => data field
}
```

The `Rows` and `Cols` of `Matrix` are compile-time value parameters (which receive concrete
constants after instantiation), and `Assert(Rows > 0)` has `space=Proof` with an argument that is a
compile-time value parameter ⇒ `_assert_rows` is an evidence field; `data` references the same
compile-time value parameters, but `Array` has `space=Data` ⇒ it remains a data field. The criterion
in B.2 for "compile-time value parameters" is therefore clear: inspect whether it is referenced in
type position (the strength declaration in RFC-011 §4.1), and do not guess from the field name.

**`base` does not enter the runtime layout**: `w` in `w: Pos(v)` is a proof of `Pos(v)` and does not
carry an Int value. Its `Refined.base` (`Int`) is type information used only for kernel
equality/normalization and must never receive a runtime slot. `StructType.fields` uses
`Vec<StructFieldInfo>{ name, ty, quantity, is_mut, has_default }` to represent fields separately:
`quantity == Some(Quantity::Zero)` denotes a witness and `None` denotes a data field; here, `None`
means "data field," not "unresolved."

**Evidence fields must not have default values (source-level rule).** An evidence field has no
runtime value to supply, and the construction view in §14.2 has no argument position for it;
therefore, the form `field: Type = expression` must not appear on an evidence field;
`StructFieldInfo.has_default` is always `false` for witnesses. Giving an evidence field a default
value (`w: Pos(v) = expr`) is rejected at declaration time (DefaultOnEvidence), and is neither
silently handled as "a data field with a default value" nor included in the constructor's default
filling. Default-value rules for data fields (optional at construction / required without a default)
apply only to data fields; the corresponding clauses in SPEC §3.1.1 and §8.3.1 are based on this
rule.

Representation-layer interfaces: `ast::StructField.quantity`, `mono::StructFieldInfo.quantity`, and
`ir::TypeDeclField.quantity` have the same type; `mono::quantity_is_witness` /
`StructFieldInfo::is_witness` / `is_witness_bearing` are the sole decision functions; and
`mono::runtime_field_index` is the **sole mapping point** from declaration order to runtime data
order (a witness match returns `None`). The `space` query before classification reads
`signature.sorts` / `LibraryRef.manifest`, not a second classification table.

#### 14.2 Constructors: Data-Only at Source Level, Evidence Automatically Synthesized at Compile Time

**There is only one source-level construction form: `Box(v, z)` (data arguments, in declaration
order).** Evidence fields **do not occupy any constructor argument position**—there is neither a
form that passes a witness as a value nor an "evidence argument position"; the arity of `Box` counts
only the data fields `v` / `z`, not `w`. **Evidence does not come from constructor arguments; it
comes from proof obligations generated automatically at the construction point**. This distinguishes
three views:

| View                                                                              | Form        | Arity                                                                         | Who produces the evidence                                                                                                                                                         |
| --------------------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source-level / compile-time construction view                                     | `Box(3, 5)` | **compile-time arity = runtime arity = number of data fields (2 here: v, z)** | The construction point automatically generates a `FieldObligation`; the producer submits a candidate `Certificate` → `Kernel::check`                                              |
| Runtime construction view (`translator::synthesize_constructor` / `CreateStruct`) | `Box(3, 5)` | runtime arity = 2                                                             | None: `CreateStruct.operands` contains only the local slots for data fields `v=3, z=5` (`z` has runtime index 1, skipping `w`), and `local_count` counts data fields, with no `w` |

The automatic synthesis path substitutes the compile-time values of strict predecessor data fields
into `P` to obtain a closed proposition. The producer (§8: kernel-direct rules / `Γ` evidence /
proof library / SMT search) submits a candidate proof/certificate, and
`Kernel::check(Γ, proof, proposition, signature)` verifies it; `Proved(checked)` is retained at
compile time and erased at runtime as described in §13.

**Default values serve only data fields.** Under the source-level rule in §14.1, evidence fields
must not have default values: the `optional` part of `bind_args_to_params` is generated only from
the `has_default` values of **data fields**, and witness fields enter neither `param_names` nor
`optional`; default-value filling in `translator::synthesize_constructor` and default-field slicing
in `ir_gen` follow the non-witness field order, so no default expression or zero register is
generated for an evidence field. When `Box(3, 5)` omits a data field, the data field's default/zero
value is used; omitting an evidence field is not meaningful because it has no argument position to
omit.

**Explicit evidence is not a constructor argument; it is an independent declaration.** When the
automatic producer cannot provide a verifiable certificate (`Unproven`), the programmer supplies
explicit evidence under §4.3—writing an **independent proof function** (whose return type equals the
proposition to be proved) or registering a named proof in a `proof library`, referenced as
`EvidenceRef::ExplicitProof` / `LibraryProof` by the `FieldObligation`; the construction expression
is not rewritten, no `Box(..., proof)` form is added, and no default value is written for an
evidence field (DefaultOnEvidence in §14.1 is rejected at declaration time). **Passing one
additional evidence argument at source level** (`Box(3, 5, evidence)`) is **not allowed**: under the
six argument-binding rules at the single binding point, the additional argument cannot be assigned
to any data formal-parameter slot, producing an argument error in the E1010 / E1114 family rather
than being silently swallowed.

`FieldObligation` must represent both "no certificate has been produced yet" and "a verified
certificate exists", so the former `evidence: EvidenceRef` (which could only refer to explicit
evidence and could not hold a producer-synthesized `Certificate`) is split into two slots:

```text
FieldObligation {
    record         : TypeId,
    field          : FieldId,
    proposition    : Proposition,
    evidence_ref   : Option<EvidenceRef>,   // Explicit evidence supplied by the programmer; None during automatic synthesis
    certificate_ref: Option<CertificateRef>,// A certificate synthesized by the producer and verified by check; None before verification
    signature_hash : ContentHash,
}
CertificateRef { id: CertId, signature_hash: ContentHash }  // Points to Proved(checked) in the compile-time cache in §13
```

The two slots have two legal combinations: `(Some(ev), None)` = explicit evidence awaiting replay;
`(None, Some(cr))` = automatically synthesized and verified; `(None, None)` = awaiting producer
search; `(Some, Some)` is illegal (one obligation must not consume two proofs). After `check`
succeeds, `certificate_ref` is written, while `evidence_ref` is retained as provenance.

`FieldObligation` is generated during the refined walk in `checker/refinement.rs`; field binding
reuses `bind_args_to_params` (the six rules at the single argument-binding point), and decisions
reuse the sole unit `judge_refined_obligation`. **When nothing can be proved, no value is
supplied**: under §4.3, explicit evidence is added or `Unproven` is returned (E2031 / general
E4023); there is no such thing as supplying an incorrectly written "witness value."

A self-referential refinement field (`v: Pos(v)`) is a data field: its `Refined` constraint is
decided at the construction point under the existing call-site obligations (§3.1 / §3.3), it is not
an evidence field, it does not generate a `FieldObligation`, and it does not change
`runtime_field_index`.

#### 14.3 Generic Records: Proof-Family Parameter `P` (kind `T -> Proposition`)

A type is a "parameterized record + **proof-family parameter**." The kind of `P` and the `space`
template criterion in §14.1 have the same source: **the result sort must have `space=Proof`**,
meaning that `P` is a proof/type family (a family of propositions); a data family (data type family)
has a different kind. `T -> Proposition` is kind notation (`Proposition` is an alias for the sort
`SortSpace::Proof` in §4.1), and it **does not appear in source-level type-name position**: the
`yaoxiang` block below uses the current parser's accepted form `P: (T: Type) -> Type`, with the kind
constraint checked at declaration and instantiation rather than embedded in parseable code.

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

// Source-level form: P is a type-level function parameter; the kind constraint (result space=Proof) is explained in the prose
Cell: (T: Type, P: (T: Type) -> Type) -> Type = {
    v: T,            // Data field
    w: P(v),         // Evidence: P is a Proof family, and argument v is a strict predecessor data field
}
```

- **Kind criterion** (body notation, not source-level syntax): in `P: T -> Proposition`,
  `Proposition` is an alias for the `SortSpace::Proof` sort (§4.1), equivalent to the application
  result of `P` having `space=Proof`. `Array: (T: Type, N: Int) -> Type` has `space=Data`, so
  passing it to `Cell` is a **kind mismatch and is rejected at declaration time** (the parameter
  declaration's kind is `T -> Proposition`; binding a data family is a type error, not a reason for
  "`w` to degrade into a data field"; row 2 of §14.1 concerns only fields that **directly** name a
  data type family). The multi-argument form `(T, U) -> Proposition` is analogous, and all arguments
  must fall on strict predecessor data fields in declaration order.
- `P` and `T: Type` are both compile-time parameter positions (q=0, RFC-011 §4.1). When
  instantiating `Cell(Int, Pos)`, `P` is bound to the concrete predicate `Pos` (`space=Proof`), and
  the proposition for `w` becomes `Pos(v)`; the location rules are exactly the same as in §14.1.
  `Cell(Int, Array)` is rejected at declaration/instantiation because the kinds do not match.
- `P` is not a value parameter and occupies no runtime slot. When `P` is unbound (the generic type
  is uninstantiated), the result sort of `w` remains `Proof` (its kind has been declared), but the
  proposition is open, and the **construction point returns `Unproven`** (not a declaration-time
  rejection); it is neither silently accepted nor degraded into a data field. After instantiation,
  classification runs again under §14.1.
- Evidence classification for a generic record runs again under §14.1 **after instantiation**: the
  `quantity` of `StructType` remains `Some(Zero)` after `P` is substituted by `substitute`; the
  Struct arms of `mono::substitute` and `types::solver` propagate `quantity` for fields and do not
  introduce a second classification.
- Export of the generic `Cell` carries the kind of `P` (`T -> Proposition` notation) and the
  field-obligation template (§14.4) in `TypeDefPayload`; the correspondence between source-level
  `(T) -> Type` and kind notation is given by the criterion at declaration/instantiation.

#### 14.4 Cross-Module Export: `TypeDefPayload` Carries Proposition/Evidence Slots

When a record containing evidence fields is used across modules, its propositions and evidence slots
must be exported with the type definition, and importers must not "re-guess them by field name." The
carrier is `frontend::module::TypeDefPayload`:

```text
TypeDefPayload {
    // …existing fields…
    type_params      : [TypeParam { name, kind }]        // Includes P: T -> Proposition (§14.3)
    field_obligations: [FieldObligation]                 // See §14.2; records without witnesses use []
    evidence_slots   : [EvidenceSlot {
        field          : FieldId,
        quantity       : Quantity,                       // Always Zero
        proposition    : Proposition,                    // May contain FieldPath predecessor references
        evidence_ref   : Option<EvidenceRef],            // Explicit-evidence source; None during automatic synthesis
        certificate_ref: Option<CertificateRef>,         // Reference to a verified certificate; None before verification
        signature_hash : ContentHash,                    // Invalidated according to the signature in §4.1
    }]
    libraries        : [LibraryRef]                      // Libraries referenced by propositions/evidence, carried across modules
}
```

- Export side: when `checker.rs` constructs `TypeDefPayload`, it fills one `EvidenceSlot` for every
  field whose `quantity == Some(Zero)`; `field_obligations` and `evidence_slots` have the same
  source and are not written separately.
- Import side: the importer verifies an `EvidenceSlot` using **its own current
  `LogicSignature`**—when `signature_hash` does not match, the three cross-signature paths in §4.1
  apply (translation term / bridging axiom / reproofing), and the exporter's `Proved` result must
  not be reused directly; every library referenced by `libraries` must appear in the importer's
  `libraries` list, or the result is `Unproven` with a prompt to register the library or write a
  bridge.
- Multi-file/multi-module construction points reuse the same `judge_refined_obligation`;
  cross-module use introduces no second decision entry point (RFC-039's prohibition on silent
  channels).

#### 14.5 Type-Level `b.w`: `ConstExpr::FieldPath` + Evidence Term

Witness fields may **only be used at type level** (`b.w` is user-writable type-level syntax, as
described in the replacement of 4A at the end of this section); value-level reads are always
rejected:

- **Term representation**: `ConstExpr::FieldPath { base: Box<ConstExpr>, field: FieldId }` is a
  field-path term in the unified term world. In type position, `b.w` resolves to
  `FieldPath(NamedVar("b"), "w")`; it denotes the **evidence term** (proof term) corresponding to
  `EvidenceSlot.evidence_ref`.
- **Evidence term**: `EvidenceTerm(FieldPath, EvidenceRef, signature_hash)` is one source of
  `Certificate`'s `EvidenceRef` (§4.2), corresponding to the explicit evidence or verified
  certificate in the two slots `FieldObligation.evidence_ref` / `certificate_ref` (§14.2). When
  `b.w` is used in another proposition (such as `Q(b.w)`), the producer uses the `EvidenceTerm` as a
  premise of the candidate certificate, and `Kernel::check` replays it under the signature; it is
  not reused when `signature_hash` differs.
- **Type-level uses**: `FieldPath` may appear in predicate arguments, type-constructor argument
  positions, evidence-term premises of another proposition, and
  `TypeDefPayload.evidence_slots[i].proposition` (indexed per slot). Note: when `FieldPath` points
  to a witness, it is a **proof-term premise** and lies outside data-field arguments—the rule in
  §14.1 that "evidence-field arguments consume only strict predecessor data fields" constrains the
  data arguments of `P`; it does not prohibit using the proof term of an earlier evidence field as a
  premise of a new proposition (the latter is replayed by `check` through `EvidenceTerm`). `b.w`
  does not produce a runtime value and does not occupy a data slot.
- **Value-level rejection**: when `b.w` appears in a value expression (the `Struct` and
  `TypeRef→Struct` arms of `FieldAccess`), report **E1114** (`witness_field_not_readable`).
  `FieldPath` is not a value term, and neither the `Evaluator` nor IR generation materializes a
  value for it.
- The exhaustive `match` over `ConstExpr` (in `const_eval::substitute`, `free_names`, `Display`,
  `translate:` modules, `proof_execution`, `fold_proof_call_arg`, etc.) must handle `FieldPath`; an
  evaluator that does not support the item language returns `Unproven` when it encounters
  `FieldPath` and must not silently treat it as `NamedVar`.

```text
// Design sketch: b.w in type position resolves to FieldPath + evidence term
// Type-level use: use b.w as an evidence premise
useWitness: (b: Box) -> Type = { Proved(b.w) }   // b.w resolves to FieldPath + evidence term
// Value-level b.w => E1114
```

#### 14.6 Immutability, Erasure, and Diagnostic Codes

- **5A: Entire-record immutability**: a record containing any evidence field is wholly
  immutable—data fields must not declare `mut`, must not be assigned, must not be borrowed through
  `&mut`, and must not be a write-method receiver (including automatic `WriteBorrow`). Otherwise,
  the witness proposition could become invalid after a field is rewritten, and there is currently no
  runtime check or revalidation; violations report **E1115** (`witness_record_immutable`).
  Finer-grained linearity/uniqueness designs are deferred to a separate RFC.
- **Erasure**: an evidence field's `quantity=Zero` ⇒ it occupies no runtime slot; `CreateStruct` /
  `GetField` / `SetField` / `resolve_field_index` recognize only the data order of
  `runtime_field_index`; `Proved(checked)` certificates are retained at compile time and erased at
  runtime as described in §13; Runtime-mode Bool checks are unrelated to witnesses.
- **Division of responsibility among diagnostic codes** (each code handles one concern, with no
  borrowing and no silence):

| Code      | Trigger                                                                                                                         | Meaning                                                                         |
| --------- | ------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **E4018** | An evidence proposition at a construction point is disproved (a counterexample confirmed by `check` / a kernel-direct decision) | Refinement-predicate violation, with counterexample                             |
| **E2031** | An evidence proposition at a construction point is `Unproven` (refinement channel, with `assigned`/`var`/`constraint` slots)    | The refinement constraint cannot be proved; prompt for explicit evidence (§4.3) |
| **E1114** | Value-level read of witness field `b.w`                                                                                         | Witness fields cannot be read at value level                                    |
| **E1115** | `mut` / field assignment / `&mut` / write receiver on a witness-bearing record                                                  | The whole record is immutable                                                   |
| **E4023** | General `Unproven` outside the refinement channel (for example, the `FieldPath` evaluator does not support an item)             | General inability to prove, with proposition/reason/location (§12.3)            |

`ProofFunctionRequired` continues to use E4020; the division of responsibility between general
`Unproven` and E2031 remains unchanged (§12.3, RFC-013). The **declaration-time rejection list**
(aligned item by item with row 4 of §14.1 and the kind criterion in §14.3, for a total of four
categories) is:

| #   | Rejected shape                                                                                           | Description                                                                                                     |
| --- | -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` but a **forward reference** to a later field `fₕ (h > i)`                                  | Invalid location                                                                                                |
| 2   | **Referencing another evidence field** as an argument                                                    | Invalid location                                                                                                |
| 3   | **Using `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed: `P(fᵢ, fₕ)`) | Invalid location; pure self-reference `P(fᵢ)` is the admission data field in row 3 of §14.1 and is not rejected |
| 4   | The **kind of `P` is data family** (§14.3)                                                               | Kind mismatch; type error at declaration/instantiation                                                          |

**Additionally, giving an evidence field a default value** (`w: Pos(v) = expr`, DefaultOnEvidence,
the source-level rule in §14.1 / the construction rule in §14.2) is also rejected at declaration
time—it has no runtime value to supply and is not silently treated as a data field. Items (1)–(3)
above are the invalid-location shapes in row 4 of §14.1 (item 3 is SelfMixed), and item (4) is the
kind mismatch in §14.3; together they constitute the four declaration-time rejection categories.
Default values are an independent field-declaration check and are not counted with those four
categories.

All of these are rejected directly at declaration, do not enter the construction point, and are not
silently degraded into data fields. `space=Data` data type-family applications (including
`Array(Int, n)`) and `space=Proof` pure self-referential refinements (`v: Pos(v)`, admission) are
valid data fields. **An uninstantiated generic is not a declaration-time rejection**: under §14.3,
when `P` is unbound, the result sort of `w` remains `Proof` and the proposition is open, so the
**construction point** returns `Unproven` (E2031 / E4023), with no silent acceptance and no
degradation into a data field. Assignment of declaration-time diagnostic codes (a new
declaration-time code or reuse of E1001/E1114/E1092) is left to the implementation round's D2
decision; this section defines only the rejection list and semantics and does not reserve code
numbers.

## Detailed Design

### Syntax Changes

| Before (RFC-022)                                    | After (This RFC)                                                                                                                                                        |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `//! requires: NonEmpty(n) = n > 0`                 | Compile-time predicates as parameter types `(b: Positive(b))`                                                                                                           |
| `//! ensures: ExistsMax(result, arr)`               | Return types use return-value formal parameters `-> (result: IsMax(T, arr, result))`                                                                                    |
| `/*! invariant: ... !*/`                            | Compile-time predicate type annotations on variables—Floyd-Hoare invariants                                                                                             |
| `//! decreases: n`                                  | Measures are written in refinement-type position (`Terminates`); the compiler explores automatically first and requires an explicit measure only when exploration fails |
| Specifications are comments                         | Specifications are part of the type system                                                                                                                              |
| No evidence records beyond `/*! invariant: ... !*/` | Dependent records Σ: evidence fields (quantity Zero / q=0) and data-family fields are distinguished by the space template; see §14                                      |

### Syntax

**Compile-time predicates introduce no new keywords.** `{}` is the proof space and uses exactly the
same syntax as existing type definitions. A compile-time predicate is simply a function that returns
Type—`name: (params) -> Type = { assertions }`. It is used as a function call—`Positive(b)`,
`IsMax(T, arr, result)`.

```bnf
# A compile-time predicate is a function that returns Type; the compiler verifies assertions inside {}
# Uses existing function/type syntax; no new BNF rule is needed
predicate ::= identifier ':' params '->' 'Type' '=' '{' assertions '}'
```

**Implementation status: parseable forms of predicate bodies.** The parser currently accepts
predicate bodies of the form `{ name comparison expression }`, as well as conjunctions of the same
form joined by `and`; when the left side of a comparison is an arithmetic expression, it reports
E0010. The quantifier bodies in this RFC (`forall j in …: …`, such as `IsMax` and `Sorted`) and
predicate bodies with bound variables (`{ s: Int; … }`, such as `SumUpTo` and `UpTo`) are target
forms and currently also report E0010. The implementation of both forms is registered in the WBS in
the verification-core design outline (`docs/src/dev/design/verification.md` §10.0).

**The arguments in a predicate application must have a compile-time constant form**—literals,
variables (bound by name), type applications (recursively extracted), or **a referable compile-time
function reference** (a function name). If an argument cannot be converted to a constant expression,
report **E1092**; if the number of arguments does not match the number of formal parameters in the
predicate declaration, report **E1093**. Arguments are bound positionally to the formal-parameter
list, and the predicate's arity is determined by its declaration—`Positive(x)` has one argument,
`IsMax(T, arr, result)` has three, and `Terminates(m)` and `Terminates(FnType, m)` have one and two
arguments respectively. Refinement constraints are **never silently discarded** (previously, an
argument that could not be converted caused the constraint to disappear silently, allowing an
invalid binding to pass).

**New syntactic concept: return-value formal parameter**—in `-> (name: Type)`, `name` is the
return-value formal parameter.

A return-value formal parameter is one of the syntactic concepts YaoXiang introduces over its
existing function syntax (record evidence fields reuse the existing field syntax; see §14). Its
semantics are:

- The value of `name` is supplied by a `return` statement
- `name` exists only in the type signature and is referenced by postcondition predicates (such as
  `-> (result: IsMax(T, arr, result))`)
- `name` does not enter the function body's scope and does not appear at call sites
- Return-value formal parameters are **optional**—when there is no postcondition, the signature is
  exactly the same as that of an ordinary function (`-> Int`), with no additional burden

The reason for introducing it is that a postcondition must refer to "the value the function is about
to return." Without return-value formal parameters, the compiler could only allow a predicate to
refer to the return value through special rules (such as an implicit variable `$result` or
`__retval__`). A return-value formal parameter makes this reference explicit—it is merely a formal
parameter whose value is supplied by `return` rather than by the caller.

**A proof function** is not a new concept—it is simply a YaoXiang function whose return type is the
proposition being asserted. When the compiler returns Unproven, the programmer provides a proof
function, and the type checker verifies it in exactly the same way as it verifies any function's
return type. No new syntax, keywords, or rules are needed.

> **The boundary between the two.** In the correctness domain, a proof for an unproved predicate is
> supplied **in the body**: write a function whose return type is the proposition to be proved. In
> the termination domain (§6.9), a measure is supplied **in type position**: write
> `Terminates(measure)` as the type of a binding or function signature. The former means "write a
> proof for a proposition that cannot be proved"; the latter means "declare explicitly a measure
> that exploration cannot find." The mechanisms are the same (both are applications of refinement
> types), but their locations differ. The termination domain does **not** require a `_proof`
> function.

### Type-System Impact

- **Type universe**: compile-time predicates reside at the Type₂ level—they accept functions that
  return values of type Type, at the same level as type constructors
- **Generics interaction**: compile-time predicates may carry generic parameters, such as
  `NonEmpty: (T: Type) -> (arr: Array(T)) -> Type`
- **Ownership interaction**: expressions in compile-time predicates obey ownership rules and may
  only be read, not written
- **Type inference**: parameters of compile-time predicates participate in HM type inference
- **Dependent record Σ**: record fields are divided into data fields and evidence fields
  (`Quantity::Zero`) according to the space template and location rules in §14; proof-family
  parameter `P: T -> Proposition` and `TypeDefPayload.evidence_slots` provide the complete semantics
  for generics and cross-module use

### Runtime Representation

Compile-time predicates are handled at runtime **according to the dispatch result**. Automatic
dispatch is not implemented: all runtime free variables are currently handled in CompileTime mode,
and if they cannot be proved, compilation fails (§11's implementation status):

- **CompileTime mode** (all free variables known at compile time): after
  `Kernel::check(Γ, proof, proposition, signature)` verifies the proof, `Proved(checked)` is
  retained at compile time and completely erased at runtime. In
  `Positive: (x: Int) -> Type = { x > 0 }`, the runtime representation of parameter `b: Positive(5)`
  is simply `Int`; the refinement condition `{ 5 > 0 }` has passed, and the proof/certificate does
  not enter the runtime layout. Σ evidence fields behave the same way under §14: `base` does not
  enter the layout, `CreateStruct` is data-only, and a value-level `b.w` reports E1114.
- **Runtime mode** (runtime free variables exist): retain the runtime check—execute a Bool check at
  the value level and inject it into the flow-sensitive assumption set Γ. See the dispatch pipeline
  in §11 and the erasure model in §13.

Placing a compile-time predicate in type position (such as `f(x: Positive(x))`) does not create a
wrapper type and allocates no additional memory. However, if `x` comes from runtime input, a runtime
Bool check **is** inserted.

**Interaction constraint with `ref`**: compile-time predicates may refer only to immutable borrows
or values whose ownership has been transferred. A compile-time predicate that refers to a mutable
borrow cannot guarantee at compile time that the verification result remains valid at runtime—such
use is rejected with a compilation error.

### Compiler Changes

1. **Parser**: compile-time predicates and proof functions use standard function syntax and require
   no additional parsing rules
2. **Proof kernel**: `Kernel::check(Γ, proof, proposition, signature)` and `CheckVerdict`; replay
   the steps of a proof (a core proof term or `Certificate`) according to `signature.rules`, verify
   that `GammaVar` matches the entry Γ, and provide the sole exit for `Proved`
3. **Logic signatures and libraries**: `LogicSignature` (sorts / rules / axioms /
   `libraries: [LibraryRef]` / hash), with each `LibraryRef` carrying `kind/id/manifest/hash`; the
   signature hash covers every library, signatures are replaceable, and cross-signature use requires
   explicit translation or a bridging axiom
4. **Certificate producers** (untrusted): kernel-direct rules, Γ equality facts, q erasure readings,
   proof functions, SMT-LIB 2.6 translation (default Z3, alternative CVC5), tactics, and proof
   search; all submit only candidate proof terms / `Certificate`s, and `unsat` never leads directly
   to `Proved` (§8)
5. **Verification-condition generation**: WP/SP calculi, loop invariants, and the `FieldObligation`s
   for §14 record construction (field location rules / `bind_args_to_params` /
   `judge_refined_obligation`), producing propositions and candidate proofs/certificates without
   deciding them independently
6. **Error reporting**: counterexamples (confirmed by `check`) + unresolved propositions + reasons +
   evidence-supplement prompts + source-location association (§12.3)

### Backward Compatibility

- ✅ Code that does not use compile-time predicates remains completely unchanged
- ✅ Compile-time predicates have zero runtime overhead in CompileTime mode; Runtime mode (retaining
  only the necessary Bool checks) is a design target and is not implemented (§11)
- ⚠️ RFC-022's `//!` syntax is no longer supported—but 022 was never implemented, so there is no
  migration burden
- ⚠️ Record types gain the evidence-field location rules in §14: programs in which "a field name
  happens to be a predicate application and is silently treated as a data field" become compile-time
  witness decisions (value-level reads report E1114, and witness-bearing records are immutable with
  E1115). This is an externally visible behavior change and is registered as a semantic-correction
  change of class D/E
- ⚠️ The kernel entry point changes to `Kernel::check(Γ, proof, proposition, signature)`: old
  three-argument call sites use a compatibility layer for one version; `Certificate.context`
  retires, and assumptions come only from Γ
- ⚠️ `space` expands to `Data/Proof/TypeLevel` plus templates: programs using the old binary
  `SortSpace` for family registration must be reclassified; an unknown space is an error
- ⚠️ The call-side evidence obligation for `q=0` retires, while the `n: N` pin remains; the q view
  migrates according to 011c §5.6
- ✅ Existing accepted programs retain their behavior; each class-D change is registered, and the
  baseline is regenerated and manually reviewed in the same commit

## Trade-offs

### Advantages

- **Complete realization of the Curry-Howard correspondence**: types are propositions, programs are
  proofs, and `name: Proposition = Proof`; propositions and certificates inhabit the same unified
  term world
- **Uniformity**: compile-time predicates and ordinary functions use exactly the same syntax, with
  no conceptual split
- **Producer transparency**: programmers do not need to know that SMT exists; the mental model is
  "supply explicit evidence → the kernel verifies it under the signature"; backends are replaceable
- **Incremental adoption**: adoption can begin with one compile-time predicate and expand gradually
- **Minimal runtime overhead**: proofs/certificates and `q=0`/`n:N`/TypeLevel terms are retained at
  compile time and erased at runtime; Runtime mode retains only the necessary Bool checks

### Disadvantages

- **Compilation time**: certificate producer search and kernel replay both increase compilation
  time, but producer budgets (§8.4) and certificate-step limits keep it under control
- **Limits of automatic proving**: when a producer cannot provide a verifiable certificate, the
  kernel returns `Unproven` and prompts for evidence. This is an inevitable consequence of the
  halting problem. The kernel honestly distinguishes "cannot compute this" from "does not hold"
- **Learning curve**: writing effective compile-time predicates and proof functions and choosing a
  logic signature require understanding the Curry-Howard correspondence and the basic intuition of
  "signature relativity"
- **Implementation complexity**: unifying the compile-time proof pipeline requires careful design

### Risk Mitigation

- Hard producer budget limits (10,000 search steps / 100ms / instantiation depth 3) and a
  certificate replay-step limit; exceeding the budget returns `Unproven` (§8.4)
- Dependent-type pre-reduction: deterministic value computation is handled first by kernel-direct
  rules, and the producer handles only the nondeterministic portion
- `Unproven` is not a dead end: supply explicit evidence (a proof function, a proof library entry, a
  changed signature / bridging axiom, §4.3); in the termination domain, provide a measure in type
  position (§6.9)—everything is verified by `Kernel::check`
- Incremental verification: `Proved(checked)` is cached under
  `signature_hash + proposition + certificate`, and only modules whose signature changed or whose
  certificates became invalid are recomputed
- Clear error messages + counterexamples confirmed by `check` + unresolved propositions + reasons +
  evidence-supplement prompts + a one-line budget summary (§12.3)

## Alternatives

| Alternative                                                        | Why it was not selected                                                                                                                                                                                                                  |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| RFC-022: comment-style `//!` specifications                        | Splits specifications from types, violating the Curry-Howard correspondence                                                                                                                                                              |
| Separate specification files (such as CVL)                         | Separates specifications from code and increases maintenance cost                                                                                                                                                                        |
| Runtime assertions only                                            | Cannot statically guarantee correctness                                                                                                                                                                                                  |
| External proof assistants (such as Coq)                            | Fragment the compiler and require a separate proof language and trust boundary. YaoXiang instead makes proofs YaoXiang code and verifies certificates with `Kernel::check` under a replaceable signature, without hard-coded trust roots |
| **This proposal: compile-time predicates as first-class citizens** | ✅                                                                                                                                                                                                                                       |

## Implementation Strategy

### Phase Division

| Phase       | Content                                                                                                                                                                                                                                                                                                                        |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Phase 1** | `Kernel::check(Γ, proof, proposition, signature)` + `LogicSignature` + `ProofTerm`/`Certificate` + `CheckVerdict`; three-valued space and templates; kernel-direct rules (structural equivalence, βδι-reduction, defeq)                                                                                                        |
| **Phase 2** | Manifests and hashes for axiom libraries / proof libraries; conversion of proof functions to core proof terms; a proof-producing adapter expands `unsat` into registered rules' `ProofStep`s; differential tests for per-operator fidelity of SMT translation (§8.3); SMT in phase 1 conservatively degrades to `ProducerHint` |
| **Phase 3** | Exhaustive obligation generation (§3.4); loop-exit verification conditions + termination checking (§6, §6.9) + the field location rules, construction obligations, and type-level `FieldPath` use of dependent record Σ (§14) all use the same `check`                                                                         |
| **Phase 4** | Certificate caching by `signature_hash` + incremental verification + cross-module evidence slots in `TypeDefPayload` + cross-signature translation/bridging axioms + IDE support (§14.4)                                                                                                                                       |

### Dependencies

- RFC-010: Unified Type Syntax — compile-time predicates are based on `name: type = value`
- RFC-011: Generic Type System — compile-time predicates may carry generic parameters
- RFC-009: Ownership Model — expressions in compile-time predicates obey ownership rules
- RFC-011c: Complete Π/Σ Core — proof terms, three-valued space, erasure, and kernel (draft)
- RFC-027a: Termination Measures — `Terminates` and explicit measures (draft/accepted)
- RFC-027c: L2 Relational Specifications — State/Hoare/relational verification (draft)

## Open Questions

- [x] **Z3 availability for the wasm32 target**: Z3 is unavailable under wasm (all SMT code is
      excluded by `cfg(not(target_arch = "wasm32"))`). Scope and degradation direction: -
      `ownership.rs` `smt_cut` always returns `false` → back-edge traversal → **conservative
      rejection** (the sound direction, though it narrows fewer programs) - Termination-checking
      strategy 1 and predicate levels 2b/3 are skipped entirely

  Differences between wasm and native:

  | Path                                           | native   | wasm       | Degradation direction                                |
  | ---------------------------------------------- | -------- | ---------- | ---------------------------------------------------- |
  | Explicit termination-measure decision          | Decided  | `Unjudged` | Report as unproved (§6.9), without a counterexample  |
  | Well-foundedness decision                      | Decided  | `Unjudged` | Report as unproved (§6.9), with a checking direction |
  | SMT entailment level for refinement predicates | Executed | Skipped    | Falls back to `Unproven`                             |

  What wasm lacks is only a producer search path: anything that cannot be decided falls back to
  `Unproven` and reports a compilation error (§12.2). `Kernel::check` itself is unchanged. Under the
  terminology in §8.6, the difference is interpreted in terms of "producer availability": the
  native/wasm difference lies only in "whether it can be proved automatically," not in "whether it
  is accepted when proof fails." If identical precision is required on both ends, see issue #376 for
  the proposal and cost (the conclusion is to prioritize a JS-side Z3 instance rather than linking
  Z3 into the main wasm binary— the latter would require replacing the emcc build system and
  increase the artifact from 3 MB to ~20 MB).

- [x] **SMT solver selection**: Z3 by default (MIT license, the most widely used for verification).
      CVC5 as an SMT-LIB-compatible alternative, selected through a compiler flag. SMT-LIB 2.6 is
      the producer's translation target—it serves only as an input format for candidate
      certificates, and the trust boundary lies in the signature and kernel; `Proved` still has
      exactly one exit: `Kernel::check` (§8). No custom generic solver interface is implemented, and
      `unsat` is never treated as a decision result.
- [x] **Specific solver-budget figures**: producer search steps 10,000 / time 100ms / quantifier
      instantiation depth 3, plus a separate certificate replay-step limit (§8.4). Fixed internally
      by the compiler, with no knob. If real use cases demonstrate that these are insufficient (and
      not merely that the user made a mistake), they will be adjusted later.
- [x] **Scope of quantifier support**: the language layer does not restrict quantifier order.
      Compile-time predicates accept Type parameters—and Type includes function types—so
      higher-order quantifiers are a natural consequence of the type system and require no special
      syntax. The producer can handle first-order quantifiers (forall/exists, including interleaved
      nesting, limited by budget depth 3) and submit candidate certificates; when it cannot provide
      a verifiable certificate for a higher-order quantifier, the kernel returns `Unproven` and
      prompts for explicit evidence—write a YaoXiang proof function whose return type equals the
      proposition (§4.3), verified by `Kernel::check` under the current signature. No external
      export, AI, or interactive proof mode is needed. Everything is YaoXiang code, and everything
      is verified by the proof kernel.
- [x] **Counterexample formatting**: source variable names are used directly as SMT variable names
      (with module prefixes to avoid collisions). The producer's `sat + model` is a candidate
      counterexample and must be confirmed by `Kernel::check` as making the proposition false before
      it is rendered. Output format: variable name = concrete value + source location +
      predicate-definition location. No complex mapping layer is implemented.
- [x] ~~**How do compile-time predicates interact with the `ref` smart pointer?**~~ → Decision:
      compile-time predicates permit only immutable borrows or values whose ownership has been
      transferred. Values under a mutable borrow cannot appear in compile-time predicates.
- [x] **Extending the forall-predicate violation-count measure to non-adjacent operations?** → Do
      not extend the template sequence. Non-structural recursion (gcd-like non-direct decrease,
      mutual recursion, merge partitions) requires the programmer to provide an explicit measure in
      type position (§6.9); the hard-safety philosophy remains unchanged (an incorrect measure is
      still rejected by a counterexample confirmed by `check`, and a human may fail to prove
      termination but may not prove it incorrectly).
- [x] **Combinatorial explosion in linear-rank-function enumeration**: the candidate-enumeration
      limit is three bounded variables. At ≤3, enumerate all linear combinations and submit a
      candidate certificate for each to `Kernel::check`. At >3, try only single-variable measures
      (`v_i`, `u_i - v_i`), and report a compilation error immediately on failure—prompting the
      programmer with "the loop has >3 bounded variables, and the automatic producer cannot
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
