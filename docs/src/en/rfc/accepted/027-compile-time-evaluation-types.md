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
> - [RFC-011: Generics System Design](011-generic-type-system.md)
> - [RFC-024: Concurrency Model Based on spawn Blocks](024-concurrency-model.md)
>
> **Supersedes**:
> [RFC-022: Hoare Logic Static Verification Support (Specification Comments and Specification Types)](../deprecated/022-hoare-logic-static-verification.md)
> — Deprecated

## Abstract

This RFC proposes introducing **compile-time predicates** into YaoXiang as first-class citizens and
unifying all compile-time static verification into a single **proof pipeline**. Compile-time
predicates are not external specification comments—they are functions. A function that returns Type
can be used in type position; the compiler calls it at compile time and checks its return value.
Types are propositions, and compile-time evaluation is proof.

**Core thesis**: the sole job of type checking at compile time is to construct and verify proof
terms. Type equalities, token conflicts, dependent-type reduction, compile-time predicate
evaluation, and Hoare-logic implication are all different kinds of type checking within the
compile-time proof pipeline. They share the same pipeline and the same proof kernel,
`Kernel::check`. Proof terms and propositions inhabit the same **unified term world** (RFC-039);
propositions are given meaning by a **logic signature**, `LogicSignature`; proof terms are
represented as core proof terms, while external lemma and axiom libraries are encoded as
**certificates**, `Certificate`. Relative to a signature, both forms are verified solely by the
kernel according to the signature's rules. SMT solvers, tactics, and proof search are all
**untrusted certificate producers**: they only search for certificates; `unsat` is not `Proved`.
When the kernel returns Unproven, the programmer writes a YaoXiang proof function as explicit
evidence —it is a proof term, and the kernel verifies it in exactly the same way it verifies the
return type of any function. Everything is YaoXiang code, and everything is verified by the proof
kernel.

## Motivation

### Why Should RFC-022 Be Deprecated?

RFC-022 designs specifications as `//!` comments:

```yaoxiang
max: (T: Ord) -> ((arr: Array(T, n)) -> T) = {
    //! requires: NonEmpty(n) = n > 0          ← This is a comment independent of the type
    //! ensures: ExistsMax(result, arr[0..n])   ← This is a comment independent of the type
}
```

This commits a fundamental error in the Curry–Howard correspondence: **it splits specifications and
types into two layers**. Comments are not types. Comments do not participate in type checking.
Comments embody an "external tool" mental model.

The whitepaper states this clearly:

> "There are no `//!` comments. There is no separate specification language. Everything is within
> the type system."

### Current Problems

- RFC-022's `//!` comments are external syntax independent of the type system
- Specification types and ordinary types constitute two separate systems, causing conceptual
  redundancy
- The split between validating in Debug builds and ignoring validation in Release builds undermines
  uniformity
- In conventional understanding, SMT solvers are positioned as external tools or as instances of
  "trusting Z3's unsat"; YaoXiang instead positions them as untrusted certificate producers: they
  produce candidate certificates, which the proof kernel verifies
- Type checking, borrow checking, compile-time predicate checking, and macro expansion each follow
  different paths

### The Correct Mental Model

Type checking can be abstracted as a function:

```
Kernel::check(Γ, proof, proposition, signature) → Proved | Disproved(Model) | Unproven
```

All compile-time checks—simple type matching, borrow-conflict detection, and compile-time predicate
validation—are subtasks of this function. They share the same proof pipeline and differ only in
proof-term complexity and construction strategy.

Every obligation carries the currently active `LogicSignature`. When the kernel returns Unproven,
the programmer supplies explicit evidence: a proof function whose return type equals the proposition
to be proved serves as a certificate. The kernel validates it using the same signature—and this is
the same operation as ordinary type checking. Signatures are replaceable: replacing a signature
replaces a set of inference rules, but neither the kernel nor the three-valued result changes
(§4.1).

## Proposal

### 1. `{}` Is the Proof Space: Types Are Assertions, and Verification Is Type Checking

YaoXiang's `{}` is the compile-time proof space. Everything inside it is an assertion, and the proof
kernel guarantees under the current `LogicSignature` that every item has a verifiable
certificate—either found automatically by a producer or supplied explicitly by the programmer
(§4.3).

```
Point: Type = { x: Float, y: Float }
#               ^^^^^^^^^^^^^^^^^^^^^  编译器保证 x 是 Float，y 是 Float

List: (T: Type) -> Type = { data: Array(T) }
#                           ^^^^^^^^^^^^^^^  编译器保证 data 是 Array(T)
```

**Generics are a special case of compile-time predicates.**

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }
#          ^^^^^^              ^^^^^^
#          The parameter is at the signature level; only assertions are inside {}
#          The compiler verifies x > 0 when calling it at compile time

List: (T: Type) -> Type = { data: Array(T) }
#      ^^^^^^^^              ^^^^^^^^^^^^^^^
#      The parameter is at the signature level; the compiler verifies type_of(T) == Type and type_of(data) == Array(T)
```

The pattern is the same: `name: (params) -> Type = { assertions }`. The compiler does not
distinguish "type assertions" from "value assertions"—both are evaluation targets in the proof
pipeline.

**Loop invariants do not need to be written separately. Type annotations on variables are
Floyd–Hoare invariants.**

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation references i—it tells the compiler that s's type depends on i
    mut i: UpTo(arr.len) = 0     # At initialization i=0; verification: 0 <= 0 <= arr.len → True
    while i < arr.len {
        s += arr[i]  # The invariant temporarily does not hold here: s == sum(arr[0..i+1])
        i += 1       # It is restored at the back edge: for the new i, s == sum(arr[0..i]) holds again
    }
    return s  # s: SumUpTo(arr, arr.len) = sum(arr[0..arr.len])
}
```

The compiler generates a verification condition for every exit from the loop body—the invariant at
the loop header and the loop condition imply that after executing the body to that exit, the
invariant holds again. A producer produces a candidate certificate for this inductive step; after
`Kernel::check` verifies it, all iterations are covered automatically. No `: decreases` is needed,
no `: Invariant` is needed, and no handwritten inductive proof is needed—the inductive step is
covered by this single verification condition for the entire iteration, rather than being
distributed across individual assignments in the loop body (§6).

### 2. Preconditions/Postconditions: Compile-Time Predicates on Parameter and Return Types

Abandon RFC-022's `//! requires`/`//! ensures`. A compile-time predicate is used as a type
annotation on a parameter or return value.

**The parameter side is a function call.** A compile-time predicate is a function that returns Type,
so its use on the parameter side is a call—just like `factorial(5)`. The return-value side
introduces a new concept: a return-value parameter.

```yaoxiang
# Precondition: explicitly call the compile-time predicate in the parameter type
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b
#                       ^^^^^^^^^^  b is the current parameter name and is passed to Positive
#                       The compiler extracts the actual argument at the call site, substitutes it for b, and verifies Positive(actual argument)
#                       Example: divide(10, 2) → verifies Positive(2) = { 2 > 0 } → True
#                       Example: divide(10, 0) → verifies Positive(0) = { 0 > 0 } → False → compile error

# Postcondition: return-value parameter + compile-time predicate
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = {
    forall j in 0..arr.len: result >= arr[j]
}

NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
#                                            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
#                                            result is the return-value parameter; its value is provided by return
#                                            The compiler substitutes the return value at the return point and verifies the postcondition
    ...
}
```

The postcondition at `return` requires evidence: a candidate value maintained in a loop must carry
an invariant annotation so that the compiler has a usable inductive hypothesis. See the complete
`max` example with invariants in §6.

**Key rules**:

- **Parameter side**: `b: Positive(b)`—`b` is the current parameter name and is passed to
  `Positive`. This is ordinary function-call syntax, with zero implicitness.
- **Return side**: `-> (result: IsMax(T, arr, result))`—`result` is a return-value parameter whose
  value is provided by a `return` statement. `result` exists only in the type signature and is only
  referenced by the predicate; it does not enter the function body's scope and does not appear at
  call sites.
- **Return-value parameters are optional**: when there is no postcondition, omit them; the signature
  is identical to an ordinary function (`-> Int`).
- **Uniformity**: parameter and return-value parameters are the same
  concept—`parameter name: predicate call(actual argument)`—and differ only in whether the value is
  supplied by the caller or by `return`.

### 3. Path-Condition Propagation: Compile-Time Verification of Runtime Values

When a compile-time predicate is used in a binding position, its arguments are explicitly supplied
by the programmer. When a runtime value enters a refinement-type argument, the producer collects
path conditions and produces a candidate certificate, which `Kernel::check` verifies under the
current `LogicSignature`—there is no need for the programmer to implicitly pass a proof; explicit
evidence is a first-class form used to fill gaps (§4.3).

#### 3.1 Explicit Function Calls

When a compile-time predicate is used in a binding position, the programmer explicitly supplies the
arguments—this is an ordinary function call, with zero implicitness.

`Positive: (x: Int) -> Type = { x > 0 }` is a compile-time predicate constructor. When it appears in
a binding position (a parameter declaration, variable declaration, or return type), the programmer
explicitly supplies the name of an already bound variable:

```yaoxiang
b: Positive(b)
// b has already been declared as the current parameter; Positive(b) is a function call
// After normalization: b: { b > 0 }
```

The compiler does not need to fill in arguments implicitly—`b: Positive(b)` is a function call, just
like `f(5)`. `b` is bound as a parameter name, and its type annotation `Positive(b)` refers to `b`
itself. This is the standard dependent-type pattern, not an implicit-unfolding rule.

**Unification with RFC-010's `self`**: RFC-010 establishes that `self` is not a keyword but merely a
naming convention for parameters ("writing `p`, `this`, or `x` has exactly the same effect").
`b: Positive(b)` shares the same mechanism—a parameter name may be referenced in a type annotation.
`self` appears in the position `self: Point`, while `b` appears in `b: Positive(b)`; both type
annotations refer to the parameter itself. The only difference is the complexity of the type
annotation; the mechanism is exactly the same—after a name is bound, the type may depend on that
name.

Return types likewise use explicit function calls:

```yaoxiang
Sorted: (arr: Array(T)) -> Type = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }

sort: (arr: Array(T)) -> (result: Sorted(result)) = { ... }
//                        ^^^^^^^^^^^^^^^^^^^^^^^
//                        result is the return-value parameter; Sorted(result) is a function call
//                        The compiler substitutes the return value for result at the return point and verifies Sorted(return value)
```

The same applies to local-variable declarations:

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
    // The compiler automatically obtains the assumption here: { y > 0 }
    let result = divide(x, y)
    // Verification condition: (y > 0) ⇒ (y > 0)
    // The proof pipeline determines that the implication holds → Proved
} else {
// The assumption in this branch: { !(y > 0) }
// If divide(x, y) is called, the verification condition is !(y > 0) ⇒ y > 0
    // The proof pipeline determines that the implication does not hold → Disproved
}
```

This is not a special pattern hard-coded into the compiler—it is the natural behavior of the
compile-time proof pipeline. Each type-checking call site sends the following to the pipeline:

```
{background assumptions} ⇒ {verification target}
```

The proof pipeline determines implication. Proved → pass; Disproved → compile error +
counterexample; Unproven → compile error + unsolved proposition. Background assumptions come from
the path conditions at the current program point.

#### 3.3 Assumption Stack

While analyzing control flow, the compiler maintains an assumption set for each basic block:

- **if-guard**: `if y > 0` → push `y > 0` onto the true branch and `!(y > 0)` onto the false branch
  (if an else is used)
- **match pattern**: `if let Some(v) = opt` → push `opt == Some(v)` inside the branch
- **Logical conjunction**: `if x > 0 and y < 10` → push `x > 0` and `y < 10` inside the branch
- **Function precondition**: when calling `divide(a, b)`, evidence that `b` satisfies `Positive`
  must come either from the current assumptions or from the actual argument's own refinement-type
  annotation (`b` is annotated as `Positive`, so its type carries `b > 0`)
- **Assignment**: when executing `let z = y`, refinement conditions already attached to `y` are
  propagated to `z`

All assumptions are materialized as Proof variables in Γ during elaboration and passed to
`Kernel::check` with the entry Γ; only when the producer needs SMT does it translate the same Γ into
SMT-LIB background assertions. Certificates do not carry assumptions.

#### 3.4 A Compile Error Occurs When No Static Evidence Exists

If the programmer directly writes:

```yaoxiang
divide_user_input: (x: Int, y: Int) -> Int = divide(x, y)
```

There is no `y > 0` assumption at the current program point, and the actual argument `y` does not
itself have a `Positive` type annotation. The verification condition is:

```
{} ⇒ { y > 0 }
```

The pipeline returns `Disproved` (the implication does not hold) → compile error:

> Unable to prove that argument `b` satisfies `Positive` in the call to `divide`. `y` comes from a
> function input and has no proven bound. Consider guarding the call with an if branch:
> `if y > 0 { divide(x, y) }`.

YaoXiang requires static evidence whenever a runtime value enters a refinement-type argument. This
is central to the hard-safety philosophy: code for which `Kernel::check` cannot verify a certificate
under the current signature must not compile.

**Obligation generation must be exhaustive.** The verification condition in the example above arises
from the fact that an actual argument enters a refined parameter, independently of where the call
appears syntactically: `return divide(x, y)`, `divide(x, y) + 1`, or a `divide(x, y)` nested in a
condition or another call's argument all generate the same obligation. When an obligation has more
than one free variable, or when its shape falls outside the verification-condition generator's
supported forms, the result is `Unproven`—a compile error with an unsolved proposition (§12.3). The
verification-condition generator has no "skip this obligation for now" escape hatch: unsupported
shapes must produce an error rather than being skipped.

#### 3.5 Relationship to the Unified Pipeline

Path-condition propagation is not an additional mechanism. It is a direct extension of the
compile-time proof pipeline into control-flow analysis:

| Stage                             | Responsibility                                                                                                                                   |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Path-condition collection         | During compiler control-flow analysis, annotate each basic block with an assumption set                                                          |
| Verification-condition generation | When encountering a type constraint to verify, combine path conditions with actual-argument type information                                     |
| Proof-pipeline decision           | The certificate producer produces a candidate proof/certificate → `Kernel::check(Γ, proof, proposition, signature)` → three-valued result        |
| Result                            | `Proved` → pass; `Disproved` → compile error + counterexample; `Unproven` → compile error + unsolved proposition + evidence-supplementation hint |

There are no new components and no special rules. Path conditions are the local assumption set Γ of
a `LogicSignature`; they share the same pipeline and budget system as type equalities and borrow
constraints.

### 4. The Proof Kernel: `Kernel::check`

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
one thing—replay the derivation steps of the `proof` according to the `rules` in `signature`,
checking the rule instance, premises, Γ membership, and substitutions at every step, and verifying
that the final conclusion is exactly `proposition`. The kernel does not search, guess, or complete
proofs; a proof with a missing step, an incorrect rule, or a mismatched conclusion must not produce
`Proved`.

- **Γ is the real type context**: variable bindings + Proof type assumptions. Path conditions are
  materialized as Proof variables in Γ during elaboration; assumptions come only from here.
- **A proof has two forms**: internal proofs use core proof terms (011c); a `Certificate` encodes
  the steps of an external lemma or axiom library. Both forms use the same entry point and the same
  kernel; no second checker is created.
- **A `Certificate` does not carry a `context` field**: certificates do not supply assumptions;
  `Assumption` only references variables in Γ.
- **The signature supplies rules and libraries**: sorts/rules/axioms/libraries/hash all reside in
  `signature`; `check` accepts only rules and axioms registered in the signature.

This is the same picture as RFC-039's **unified term world**: type positions and value positions
share the same set of compile-time terms; propositions `Proposition`, proof terms
`ProofTerm`/`Certificate`, and the sorts/rules/axioms in the signature are all part of this same set
of terms, with no second proof language. Definitional equality (§12.1) is pure decision, the `q=0`
erasure reading is handled according to 011c §5.6 (`n: N` remains pinned, while the call-side
evidence obligation for ordinary bindings retires), and Σ witnesses (§13) are construction-point
obligations—all three flow into the same `check` rather than opening separate trust channels.

The three values of `CheckVerdict<Checked>` are consistent with §4.1: `Proved(checked)` carries a
proof/certificate verified by the kernel, `Disproved(model)` carries a counterexample confirmed by
the kernel, and `Unproven` carries an unsolved proposition and a reason. Only `Proved(checked)`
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
natural division of proof theory:

```text
CheckVerdict<C> = Proved(checked: C) | Disproved(model: Model) | Unproven(reason, subject)
```

- **`Proved(checked)`** → halt; the proof has been verified step by step according to `signature`,
  and its conclusion equals `proposition`. The obligation passes; `checked` is the proof/certificate
  that can be cached at compile time (§13).
- **`Disproved(model)`** → halt; a counterexample `model` exists. Compile error + counterexample +
  source location.
- **`Unproven(reason, subject)`** → within the current signature, evidence set, and resource limits,
  the producer did not supply a verifiable proof/certificate. Compile error + unsolved proposition +
  reason + **evidence-supplementation hint** (the diagnostic shape in §12.3).

**Public and implementation results**: the public type is `CheckVerdict<Checked>`, where `Checked`
is a kernel-verified `ProofTerm` or `Certificate`; on the implementation side,
`ProofResult = Result<C, ProofFailure>` is a payload adapter for the same result. `ProofFailure`
uniformly carries the failure side (Disproved/Unproven, etc.), so the diagnostic layer recognizes
only one failure algebra.

**Unproven ≠ False.** The kernel saying "I cannot compute this" is not equivalent to the proposition
being false—it means only that no certificate capable of passing the check exists under the current
`signature` and current evidence set. This is honesty, not a defect.

The **logic signature `LogicSignature`** determines "what counts as a valid derivation step." It is
replaceable data:

```text
LogicSignature {
    sorts        : Map<SortName, SortDecl>          // Categories of terms and propositions
    rules        : Map<RuleId, InferenceRule>       // Derivation rules that the kernel can replay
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
that inhabitants of the sort are proof terms (propositions/refinement types/results of proof
families), `Data` means that inhabitants are runtime data (`Int`, `Array`, `Vec`, ordinary records),
and `TypeLevel` means compile-time type-level terms that are erased at runtime. `Pos` (refinement
predicates such as `{ v > 0 }`), `Assert`, `Terminates`, and proof/type families returning
`space=Proof` types have `space=Proof`; **data type families** such as
`Array: (T: Type, N: Int) -> Type` have `space=Data`. The space of a record/Π is calculated by
joining the spaces of its fields/return type, and the space of a type-family application is obtained
by instantiating the template; `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`,
and `Data` joined with any template yields `Data`. The `space` is registered by the library manifest
or predicate declaration; it is not inferred from field names, argument shapes, or syntax that
"looks like a predicate"; §14.1's evidence classification reads only this field. `And(P,Q)` takes
the Proof space when P/Q are Proof, while `ExistsI` and `Acc` follow the singleton-elimination
criterion in 011c §5.7; if `space` cannot be resolved ⇒ elaboration reports an error, and the kernel
accepts only the resolved three-valued result.

`libraries` is a **list**: one signature may simultaneously use multiple axiom libraries and
multiple proof libraries (for example: the built-in `linarith` axiom library + a user's `zfc-core`
axiom library + the `std-proofs` proof library + project-private proof libraries). Each library
carries `kind`, `id`, `manifest`, and `hash`; every entry in `axioms` belongs to a `kind=Axiom`
library by `LibraryId`, and proof-library entries belong to a `kind=Proof` library by `LibraryId`.
`signature.hash` covers `sorts/rules/axioms` **and every entry in `libraries`** (not merely one);
adding or removing any library, or changing any byte of any manifest, changes the signature and
invalidates cache keys, certificates, and incremental reuse under that `hash`. Proof-term mode and
`Certificate` mode share the same signature-hash domain; changing the signature invalidates caching
and certificates in both modes.

- `sorts`, `rules`, and `axioms` are the signature proper; every entry in `axioms` must belong to a
  registered entry in the manifest of some `kind=Axiom` library in `libraries`; if a certificate
  references an axiom not registered in any library ⇒ `check` rejects it.
- Every `LibraryRef` in `libraries` has its own manifest and content hash: the manifest lists entry
  IDs, proposition/rule shapes, and provenance, and `hash` is computed over the manifest's canonical
  bytes; `kind` distinguishes axiom libraries from proof libraries. The signature `hash` covers
  `sorts/rules/axioms` and **all** `LibraryRef` entries in `libraries` (not two separate values).
- Built-in libraries (`Int` linear arithmetic, `Array` lengths, `Assert` bridging, etc.) are also
  ordinary `LibraryRef` entries in `libraries`; they merely ship with the compiler. They are listed
  alongside user and project libraries and are **not hard-coded trust roots in the kernel**. Trust
  derives from the fact that "the signature and its `libraries` list were adopted by this
  compilation," not from the name of a library or solver.

Signatures are replaceable, and replacement is data replacement rather than kernel replacement:

| Signature                                    | Values of sorts / rules                                                | Typical use                                           |
| -------------------------------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------- |
| Classical arithmetic fragment                | Linear-arithmetic sorts + no quantifier rules                          | `x > 0`, `0 <= idx < arr.len`                         |
| Classical first order (with excluded middle) | Classical sequent rules + excluded-middle axiom                        | Classical implication, proof by contradiction         |
| Constructive                                 | Constructive rules, no excluded middle, no double-negation elimination | Extracting witnesses, avoiding nonconstructive proofs |
| ZFC fragment                                 | Set-theory sorts + registered choice/extensionality axioms             | Propositions requiring set-theoretic vocabulary       |

`Proved` is always **relative to a signature**: the same proposition may be `Proved` under a
classical signature and `Unproven` under a constructive signature. A certificate carries
`signature_hash`; `check` first verifies that the hashes agree and then replays it; a mismatched
hash immediately yields `Unproven`, with no attempt at "roughly compatible" reuse.

**Cross-signature use must be explicit.** Let `A`/`B` be two signatures, `P` a proposition in `A`,
and `certA` a certificate verified under `A`. To use the conclusion in `B`, there are only three
legal paths, each of which must leave a checkable trace:

1. **Translation term**: provide `translate: A.Proposition → B.Proposition` and its certificate
   verified by `check` under `B`; obtain `Q = translate(P)`, and then prove `Q` under `B`.
2. **Bridging axiom**: register an explicit bridging axiom in a `kind=Axiom` library in
   `B.libraries` (for example, "this rule of `A` has a corresponding interpretation on the relevant
   sort of `B`"), and have the certificate reference `(LibraryId, AxiomId)`; `B.hash` changes with
   this registration.
3. **Reproof**: construct a new certificate for `P` directly under `B`.

Implicit transfer of the form "`Proved` under `A` ⇒ `Proved` under `B`" is never permitted, and
reusing `certA` under a different signature hash is never permitted. Σ's cross-module export (§13)
and the cross-module form of the `q` erasure reading likewise follow these three paths.

A hard budget limit is the engineering solution to the halting problem (values in §8.4). There is no
knob—providing one amounts to asking the user "do you think your program will halt?", which neither
the user nor the compiler knows. Exhausting the budget yields `Unproven(reason=BudgetExceeded)`, not
`Disproved`.

#### 4.2 `ProofTerm` / `Certificate`: Proof Terms Relative to Signatures

A **certificate** encodes the proof steps of an external lemma or axiom library and has meaning only
relative to a `LogicSignature`. Internal proofs directly use core proof terms (011c); both forms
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
EvidenceRef = ExplicitProof(ProofTerm)     // Proof functions / user-written explicit evidence; AstNodeId is used only for diagnostics
            | LibraryAxiom(LibraryId, AxiomId)
            | LibraryProof(LibraryId, ProofId)
            | ProducerHint(bytes)          // Hints from SMT/tactics/proof search; not trusted directly
```

`check` performs four mechanical operations on every `ProofStep`: ① `rule` exists in
`signature.rules`; ② `premises` refer to earlier steps, registered axioms, Γ variables, or explicit
evidence and are individually resolvable; a `GammaVar` must match an entry Γ, because certificates
do not supply assumptions; ③ after applying `subst` to the rule pattern, it is identical to
`conclusion` (equality is decided purely according to §12.1); ④ the last step's `conclusion` is
identical to the conclusion of `proof`. If any of these does not hold ⇒ `Unproven`, with the failing
step identified; the producer's `unsat` does not bypass these four operations.

`ProducerHint` is only a hint: a producer may attach it to a candidate certificate—for example, an
SMT-LIB script, model, or tactic trace—but the kernel neither executes it nor treats it as a rule;
the hint serves only to indicate "how to complete the candidate into checkable `steps`". If
completion fails, the result remains `Unproven`.

#### 4.3 After Unproven: Supplying Explicit Evidence (Proof Functions Are First-Class)

When the kernel returns `Unproven`, the diagnostic must suggest **supplying evidence** and
distinguish "cannot be computed" from "does not hold" (the diagnostic shape is in §12.3). Legal
forms of evidence are treated as **first-class**—they are proof terms in the unified term world:

- **Proof function**: a YaoXiang function whose return type equals the proposition to be proved.
  Elaboration converts it into a core proof term; `EvidenceRef::ExplicitProof(ProofTerm)` carries
  that term, and `AstNodeId` is used only for diagnostics. The kernel verifies it through exactly
  the same mechanism as verifying `add(a, b): Int`. During migration, a Bool execution form is
  permitted; the trust assumptions and migration inventory must be registered in the signature; new
  code requires a proof term returning a proposition.
- **axiom library entry**: an axiom registered in the signature, `EvidenceRef::LibraryAxiom`.
- **proof library entry**: a named proof (reusable and unit-testable, with a manifest hash),
  `EvidenceRef::LibraryProof`.
- **Existing kernel certificate**: a certificate already `Proved(checked)` under the same
  `signature_hash`, reused directly or used as a premise.
- **Change the signature / add an axiom / write a translation term**: follow the three
  cross-signature paths in §4.1, register the change explicitly, and run `check` again.

```text
命题    = 类型（统一项世界里的 Proposition）
证明    = 程序（该类型的一个值，即 core proof term / Certificate 的 steps）
验证    = Kernel::check(Γ, proof, proposition, signature)
信任    = 该签名被本次编译采用 + 证明逐步可重放；不来自求解器
```

If an SMT/tactics/proof-search candidate certificate cannot be completed into `steps`, it falls back
to `Unproven`—the programmer supplies explicit evidence or asks the producer to try another search
path. No AI, no export to Coq, and no new concepts are needed.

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
evidence (a first-class proof term) → the kernel verifies it according to the signature.** The
entire process is a smooth continuum—the producer finds easy certificates, leaving the difficult
cases to the programmer.

#### 4.4 Layered Dependencies Within the Pipeline

The producers above share the same `Kernel::check` interface, but there is an orchestration order.
Type equality is a prerequisite for all subsequent analysis; ownership/token checking depends on
type information; refinement-predicate validation depends on the results of the preceding two
layers. The compiler orchestrates the layers in order, and expressions that fail at a lower layer do
not proceed to a higher layer—this avoids wasting search budgets on programs with type errors; **the
conclusion of every layer must still be verified by `check`; the layer order only determines which
candidate certificate is requested from the producer first**.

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

### 5. Unification of the Three Kinds of Functions

| Layer                  | Execution time | Input      | Output | Example                                        |
| ---------------------- | -------------- | ---------- | ------ | ---------------------------------------------- |
| Value-level function   | Runtime        | Value      | Value  | `add: (a: Int, b: Int) -> Int = a + b`         |
| Type constructor       | Compile time   | Type/value | Type   | `List: (T: Type) -> Type = { data: Array(T) }` |
| Compile-time predicate | Compile time   | Value      | Type   | `Positive: (x: Int) -> Type = { x > 0 }`       |

All use the same `name: type = value` syntax. Compile-time predicates and type constructors use the
same compile-time proof pipeline—`{}` is the proof space.

### 6. Loops: Floyd–Hoare Verification-Condition Generation

Loops do not need separate `: Invariant(...)` or `: decreases(...)` annotations. Compile-time
predicate type annotations on variables define Floyd–Hoare-style assertions—the compiler generates
verification conditions from the type annotations and submits them to the proof pipeline for a
decision.

The core mechanism: the loop invariant `Inv` is the conjunction of the refinement constraints
affected by the loop body at the loop header. Let the set of variables assigned by the loop body be
`W`: `Inv` includes the refinement constraints for every variable that is still in scope at the loop
header and whose own type constraints or free variables intersect `W`; constraints on all other
variables are unaffected by the loop and remain usable as usual. The compiler generates a
verification condition for every exit from the loop body:

| Exit                                                    | Verification condition                              | Meaning                                                       |
| ------------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------- |
| Back edge (normal end of body, `continue`)              | `Inv ∧ cond ⇒ wp(path reaching the back edge, Inv)` | Inductive step: the invariant holds again after one iteration |
| `break` (refined variables remain observable afterward) | `Inv ∧ cond ⇒ wp(path reaching break, Inv)`         | The invariant holds on early exit                             |

`wp(s, Q)` is the weakest precondition of statement `s`. The assumption set after normal loop
termination is `Inv ∧ ¬cond`; a `return` that exits the function is checked using the local
assumption set at the program point containing the `return`.

**`Inv` is not an assumption inside the loop body.** Between two assignments, the invariant may
temporarily fail—this is the prerequisite for validating a multi-variable invariant: after
`s += arr[i]` and before `i += 1`, `s == sum(arr[0..i])` does not hold for the old `i`. The
assumption set at each program point inside the loop body contains only path conditions established
in the current iteration, assignment facts, and constraints unaffected by the loop; obligations for
call arguments, return values, and similar constructs inside the body are checked against this local
assumption set.

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation references i; at initialization i=0; verification: 0 == sum(arr[0..0]) → True
    mut i: UpTo(arr.len) = 0     # Verification: 0 <= 0 <= arr.len → True
    while i < arr.len {
        # The loop body assigns s and i; Inv = { s == sum(arr[0..i]), 0 <= i <= arr.len }.
        # Back-edge verification condition (one condition for the whole body):
        #   Inv ∧ i < arr.len ⇒ s + arr[i] == sum(arr[0..i+1]) ∧ 0 <= i + 1 <= arr.len
        #   s + arr[i] == sum(arr[0..i]) + arr[i] == sum(arr[0..i+1])   follows from Inv
        #   0 <= i + 1 <= arr.len                                        follows from Inv and i < arr.len
        # Compiler + SMT: linear arithmetic, milliseconds → Proved
        s += arr[i]
        i += 1
    }
    return s  # At this point s: SumUpTo(arr, arr.len), i.e. s == sum(arr[0..arr.len])
}
```

The loop invariant is the type annotation on a variable—the programmer writes a type, and the
compiler checks the inductive step. The compiler does not need to "discover" the invariant or
"perform induction automatically"; it generates a verification condition for each exit and submits
it to the proof pipeline.

**The invariant must be validated over the entire loop body.** Validating each assignment
individually is unsuitable for multi-variable invariants: it would reject the correct multi-variable
update above—after `s += arr[i]`, `s == sum(arr[0..i])` should not hold for the old `i` in the first
place. To accept correct multi-variable updates, the loop body must not be revalidated assignment by
assignment; but without assignment-by-assignment revalidation, some separate criterion is needed to
determine whether the invariant is actually preserved, or a loop body such as the following would
also pass:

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
compilation fails with a counterexample. Overall verification does not mean that "anything goes in
the loop body": if the body of the `sum` example above is changed to advance `i` first and then add
`arr[i]` to `s`, the back-edge verification condition becomes `s + arr[i+1] == sum(arr[0..i+2])`,
which likewise cannot be derived from `Inv`.

**Comprehensive example: `max`.** The postcondition in §2 requires evidence at the `return` site,
and that evidence comes from invariant annotations on the loop variables:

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

The mechanism above presupposes that the compiler knows that the type annotation `SumUpTo(arr, i)`
of `s` references `i`—when `i` changes, the type constraint of `s` changes as well. This requires
the compiler to maintain a **type-dependency graph between variables**.

**Data structure**:

```
TypeDepGraph: Map<VarName, Set<VarName>>
# The key is the depended-on variable; the value is the set of variables whose type annotations reference it
# Example: { i: {s}, j: {s, t}, ... }
```

**Construction**: when the type checker processes `mut v: Pred(... x ...) = init`, it parses
free-variable references in the arguments of `Pred(...)`. If an argument references a mutable
variable `x` in the current scope, the dependency graph records `x → v`. **`v` itself also counts**:
when the constraint's free variables include `v` (for example, `b: Positive(b)`), record a self-loop
`v → v`. When a variable with a refined type is assigned, the newly assigned value must satisfy its
own type constraint again—after `mut b: Positive(b) = 1`, writing `b = v` (where `v` is a function
parameter) produces the verification condition `Positive(v)`, for which the current program point
has no evidence, so compilation fails according to §3.4.

**Trigger**: when a depended-on variable `x` is assigned, the compiler:

1. Looks up all variables in the dependency graph that depend on `x` (including `x` itself when
   there is a self-loop)
2. Outside a loop: immediately generates a verification condition for every `v`: "`v`'s current
   value satisfies the updated type `Pred(... x_new ...)`", and submits it to the proof pipeline;
   any result other than `Proved` is a compile error (§3.4)
3. Inside a loop: does not revalidate assignment by assignment; the exit verification conditions
   described at the beginning of this section cover it uniformly. Here, the dependency graph only
   answers "does this loop need an invariant verification condition?"—if a variable assigned in the
   loop body appears in the free variables of any refinement constraint (including the constraint's
   owning variable itself), such a condition is generated

**Combined dependencies**: one variable may depend on multiple variables. The type annotation
`{ v: Int; v == x + y }` depends on both `x` and `y`—a change to either triggers revalidation.

**Relationship to the proof pipeline**: dependency tracking is a trigger for VC generation, not an
independent verification mechanism. It answers "when a VC must be generated"; the proof pipeline
answers "whether the VC holds". Assignment order inside a loop body is decided by the exit
verification conditions (see the two counterexamples at the beginning of this section), not by
assignment-by-assignment revalidation.

### 7. Termination Checking and Layered Static Verification

**Layers are enabled on demand (`--verify=l0|l1|l2`)**:

| Level          | Name                               | Coverage                                                                                                                                                                                                                                                                                                                    | Z3 overhead |
| -------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| `L0`           | Fast checking                      | Ordinary type and ownership structure checking; skips refinement-predicate proofs, termination proofs, and ownership back-edge SMT cuts                                                                                                                                                                                     | No Z3       |
| `L1` (default) | Lazy refinement + explicit measure | Calls Z3 on demand only when a module contains refinement constraints, an explicit `Terminates(m)`, or a cross-loop borrow guard requiring precise decision (`smt_cut`); ordinary sequential code and regular loops incur no Z3 cost; an unannotated `while` loop with refined variables does not implicitly report `E4021` | On demand   |
| `L2`           | Strict verification mode           | On top of `L1`, enables fully automatic termination proofs for `while` loops whose measure variables carry refinement annotations (strategies 1–4; supports loop-invariant pure read-only length calls such as `list.len(nums)` / `nums.len()`); inability to prove reports `E4021`                                         | On demand   |

Two consequences follow:

- **Loops**: a bare `while` does not enter termination checking; at the default `L1` level, only
  loops with explicit `Terminates(m)` are checked; at `L2`, `while` loops whose measure variables
  carry refinement annotations (such as `i: UpTo(n)`) enter automatic termination proving.
- **Recursion**: functions with explicit `Terminates(m)` annotations are checked at both `L1`/`L2`
  for strict decrease and well-foundedness at every recursive call site (violations report `E4022`).

At `L2`, automatic termination proving first explores for a measure; proofs that succeed pass. If
exploration fails and no explicit measure has been supplied, compilation fails. Automatic
exploration runs only at `L2`: `L1` verifies only explicit `Terminates(m)`, while `L0` skips
termination proving. There is no **annotation-syntax** escape hatch—the measure and termination
proposition are written in type position, without introducing `decreases`-style new syntax. See §6.9
for the measure and explicit fallback forms.

#### 6.1 Design Principles

The compiler automatically extracts the information required for termination proofs from two places:

1. **Variable type annotations**: bounds in refinement types (such as `UpTo(n)` supplying an upper
   bound `n` and a lower bound `0`)
2. **Loop-body operations**: the operations applied to variables on each iteration

The compiler tries four measure-synthesis strategies in priority order and stops when one succeeds.
The four strategies are a **restricted template sequence for measure exploration**; their input
consists of refinement constraints (all of strategies 1–4 start from "a variable with a bounded
type"), not "code evaluated at compile time"; they are the automatic and manual sides of the same
measure mechanism described in §6.9.

**The four strategies only propose candidate measures; there is only one set of acceptance
obligations.** Regardless of where a candidate comes from, the obligation is always the same: when
the loop condition holds, the measure is nonnegative, and on **every path through the loop body that
reaches a back edge**, the measure strictly decreases (paths are enumerated by branches in the body,
with guards taken from the branch conditions on that path). When an assignment occurs in a
conditional branch, only paths that pass through that branch obtain the decrease from that
assignment; paths that do not pass through it must satisfy the same obligation by other means, and
no path may be omitted. Therefore, "decreases on every execution" in strategies 3 and 4 means that
the measure decreases on every path, not merely that the assignment appears somewhere in the loop
body:

```yaoxiang
while i > 0 {
    if c { i = i - 1 }   # On the path where c is false, i does not change: no measure based only on i decreases
}
```

The example has no provable measure (if `c` is always false, the loop does not terminate), so both
automatic exploration and an explicit measure can only end with "termination cannot be proved."

> **Measure exploration is exploration, not inference.** Exploration only enumerates templates
> (linear rank, violation count, bounded pattern, multiplicative scaling) and does not guarantee
> that a solution exists—general measure inference is generally undecidable (it reduces to the
> halting problem). Cases outside these templates must therefore be given an explicit measure by the
> programmer (§6.9), or compilation fails.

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
bounded-type annotation. This includes `i += const`, `i -= const`, and interval contraction in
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

> ⚠️ **Current status: experimental strategy; whether to include it will be decided during Phase 3
> implementation based on practical feasibility.** This strategy is effective for adjacent-swap
> operations (bubble sort, insertion sort), but cannot automatically prove non-adjacent operations
> (quicksort partition, heap-sort sift-down). The coverage boundary is shown in the table below. If
> Phase 3 validation proves infeasible, this strategy will be removed or downgraded to future work.

Core insight: **the specifications written by the user are the material for compiler inference.**
The compiler does not need a built-in definition of "what it means to be sorted"—it reads the
definition of `Sorted` and automatically extracts a measure from it.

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

| Algorithm      | Operation pattern | Can Strategy 2 Prove It? | Reason                                                 |
| -------------- | ----------------- | :----------------------: | ------------------------------------------------------ |
| Bubble sort    | Adjacent swap     |            ✅            | `violation_count` strictly decreases on each swap      |
| Insertion sort | Adjacent movement |            ✅            | Each shift removes one violating pair                  |
| Selection sort | Non-adjacent swap |            ❌            | A single swap may increase `violation_count`           |
| Quicksort      | partition         |            ❌            | Non-adjacent swaps do not guarantee monotonic decrease |
| Heap sort      | sift-down         |            ❌            | Tree operations are not monotonic in `violation_count` |

**Complementary strategies**: for quicksort, interval contraction via `low < high` can be covered by
strategy 1 (the linear rank function)—the outer partition recursion halves the interval on each
level. Strategies 1 and 2 provide complementary coverage, and the termination of most practical
algorithms can be proved by one or the other. However, generalizing strategy 2 (non-adjacent
operations, tree operations) remains an open problem.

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

#### 6.4 Strategy 4: Bounded Increasing/Decreasing Patterns

`v += const` (a positive constant), with an upper-bound type annotation on the variable → the
measure `upper_bound - v` decreases by `const` each time, with a lower bound of 0. This is a
degenerate case of strategy 1, which the compiler handles first for speed.

Precondition: the assignment executes on every path through the loop body that reaches a back edge
(see the acceptance obligations in "6.1 Design Principles"). An assignment such as `v += const`
inside a conditional branch does not qualify for this strategy.

#### 6.5 Strategy 4: Multiplicative Scaling Measure Template

`v *= const` (const > 1), with upper- and lower-bound type annotations on the variable. The compiler
has a built-in logarithmic measure template `ceil(log_const(upper/v))`; multiplying by const
decreases the measure by 1.

This likewise requires the multiplication to execute on every path through the loop body that
reaches a back edge.

```yaoxiang
mut i: Positive(i) = 1
while i < n {
    # 编译器自动推导：度量 ceil(log₂(n/i))，每次乘 2 度量减 1
    i *= 2
}
```

#### 6.6 Separation of Termination and Correctness

Termination proving and correctness proving are independent:

- **Termination**: the four strategies above automatically prove that the loop exits in finitely
  many steps; when exploration fails, the programmer supplies a measure in type position (§6.9)
- **Correctness**: whether the loop body makes progress toward the target type is checked by the
  compile-time proof pipeline through verification conditions

If both pass, compilation succeeds. If termination is proved but correctness fails → compile error +
counterexample. If correctness is proved but termination cannot be proved → compile error
identifying the variable or operation that could not be analyzed. If both fail → compile error
reporting both failure reasons separately.

#### 6.7 Termination Checking of Recursive Functions

For recursive functions with refined signatures, the compiler checks that the arguments decrease at
every recursive call site:

```yaoxiang
gcd: (a: NonNegative(a), b: NonNegative(b)) -> Int = {
    if b == 0 { return a }
    return gcd(b, a % b)  // The compiler explores: the well-founded order measure for (b, a % b) decreases → terminates
}
```

Argument decrease is the strongest automatic path (structural recursion). When exploration fails,
the programmer explicitly supplies a measure in type position (§6.9).

#### 6.8 Hard Boundary

`i = f(i)` where `f` is not invertible, not closed, and does not preserve any monotonicity—automatic
termination proving is mathematically impossible. Compile error:

> This loop cannot be automatically proved to terminate. The loop variable depends on the
> unanalyzable function `f`. Use an iteration pattern that the compiler can analyze, or give the
> loop a name and provide a measure in type position (§6.9).

Failure of static proof is an expected capability boundary. Code that cannot be statically proved
safe must not compile. Even when an explicit measure is supplied, each of the decrease and
well-foundedness obligations must yield a certificate verified by `Kernel::check`—an incorrect
measure is rejected with a counterexample; a human can fail to prove something but cannot prove
something false.

#### 6.9 Explicit Measure: `Terminates`

When automatic exploration cannot find a measure, the programmer writes the measure in **type
position**—the same mechanism as `Positive(b)` and `IsMax(T, arr, result)` (predicate application),
with no new syntax:

```yaoxiang
// Measure: an ordinary function that can be unit-tested, reused, and excluded from runtime
gcd_measure: (a: Int, b: Int) -> Int = { b }

// The termination component grows in the function's own type position
gcd: Terminates((a: NonNegative(a), b: NonNegative(b)) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}

// Loop: the binding name is the anchor; the measure obtains values from names in scope
loop: (n: Int) -> Int = {
    mut i = 0
    acc: Terminates(n - i) = while i < n {
        i = i + 1
        i
    }
    return acc
}
```

The rationale for the loop case: `Terminates(m)` refines the value type of the loop body's tail
expression, and the binding name `acc` provides the anchor—the loop can therefore be referred to,
eliminating the problem of "an anonymous construct has no name."

> **The body tail must provide a value**: the value of the loop = the value of the loop-body block
> (§2.9), and the value of the block = the tail expression. If the body tail is an assignment
> statement (such as `{ i = i + 1 }`), the block's value is `Void`, and `return acc` returns `Void`
> from `-> Int`, so the types do not agree. This example therefore explicitly writes `i` as the body
> tail. This does not change the measure's semantics—the measure `n - i` is a **state expression**,
> independent of the loop's value type.

**`Terminates` is a built-in predicate**, at the same level as `Int` and `Never`. It is the only
predicate for which the **compiler writes the function body**—its assertion ("the measure strictly
decreases at every recursive call site/loop back edge") grows out of the computational structure,
and a user-written predicate cannot reference a function body or loop body; it therefore cannot be
expressed using the predicate-definition syntax in the "Syntax" section. The built-in surface is
therefore limited to this one name.

**Arity**. `Terminates(FnType, m)` and `Terminates(m)` are two arities of the same predicate, not
two different constructs:

| Form                    | Anchor                        | Use                                                           |
| ----------------------- | ----------------------------- | ------------------------------------------------------------- |
| `Terminates(m)`         | Name of the enclosing binding | Self-recursive functions and loops—the default form           |
| `Terminates(FnType, m)` | Explicit function type        | Cases such as mutual recursion where the anchor is not unique |

The two are essentially identical: a termination obligation always applies to "the computation
annotated at the type position of the refinement."

**The measure does not restrict the return type.** A measure may be an expression of any type
(natural numbers are not required); strict decrease on it is determined by a well-founded order
available on that type. Whether the measure is well-founded (for example, whether an `Int` return is
`>= 0`) is an **independent obligation**, just like the decrease obligation, with the producer
producing a candidate certificate and `Kernel::check` verifying it. **Both obligations must be
`Proved`**: if either is disproved, compilation fails with a counterexample; if either cannot be
proved, compilation fails and the diagnostic provides a direction to investigate (whether the
measure has a valid lower bound and whether recursive arguments actually move in that direction). If
only a measure is written but its well-foundedness cannot be proved, "termination" is merely an
unproved assertion and must be reported as `Unproven` according to §12.2; it must not be silently
accepted. On platforms where the solver cannot determine the obligation, it is likewise treated as
unprovable.

**Relationship to automatic exploration**: an explicit measure is input for the producer after
exploration fails and does not open a separate pipeline. Once the measure is supplied, the producer
still produces candidate certificates and submits them to the same `Kernel::check` to verify
decrease and well-foundedness; if either does not hold, compilation fails with a counterexample.

The implementation mechanisms for obligation generation, the decision pipeline, diagnostic
directions, and the shared measure for mutual recursion (SCC) are described in
[RFC-027a: Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md).

### 8. Certificate Producers: SMT / Tactics / Proof Search Are All Untrusted

SMT solvers, tactic scripts, and proof-search procedures all have the same role in this design:
**certificate producers**. They are untrusted: the compiler does not treat their return values as
proofs, only as hints for "finding a candidate certificate." The only trusted component is
`Kernel::check(Γ, proof, proposition, signature)` (§4).

#### 8.1 Trust Model

- **The kernel is the verifier**: `check` replays the steps of `proof` according to
  `signature.rules` (§4.2) and verifies that each `GammaVar` matches an entry Γ. It does not call
  solvers, parse `unsat`, or read producer logs.
- **The producer is the searcher**: given Γ, `proposition`, and `signature`, the producer makes a
  best effort to supply a core proof term or `Certificate`. Whatever it returns or claims does not
  constitute `Proved`.
- **Prohibiting `Unsat ⇒ Proved`**: `unsat` says at most that "no negative model was found under the
  producer's own translation and theory." It does not constitute a proof and does not guarantee that
  the `proof`'s steps exist. Mapping `unsat` directly to `Proved` outsources the trust root to the
  solver and directly conflicts with §4's pure-function kernel. **This RFC explicitly prohibits that
  mapping**.
- **`sat` is not sufficient for `Disproved` either**: `sat + model` is only a candidate
  counterexample supplied by the producer; it must become a disproof certificate decidable by
  `Kernel::check` (replayed according to the signature's disproof rules, or computed by a direct
  kernel rule such as "the two sides differ after normalization"; see §12.1) before
  `Disproved(model)` can be returned; an unconfirmed model returns `Unproven`. Translation
  distortion (for example, the fidelity problem for integer literals, issue #561) can cause `sat` to
  carry a spurious model; blindly trusting it would falsely reject valid programs.
- **`unknown` / timeout / budget exhaustion ⇒ `Unproven`**: the diagnostic includes the unsolved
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

Producers may run in parallel, may cache, and may switch backends; none of these freedoms changes
the requirement to "supply a replayable certificate." SMT-LIB 2.6 remains the translation target (an
ISO standard supported natively by Z3 / CVC5 / MathSAT / Yices), with Z3 as the default backend,
CVC5 as an alternative, and the choice made at compile time—**SMT-LIB is an input format for
producers, not a trust boundary**. There is no "generic solver abstraction layer" and no "generic
producer abstraction layer": the producer's output contract is "supply a core proof term or
`Certificate`."

#### 8.3 From `unsat` to a Legal Certificate: Translation-Rule Registration

For `unsat` to become useful, the producer's theory must first be folded into rules registered by
`signature`. For example, the linear-arithmetic fragment registers a set of `linarith` rules in the
manifest of a `kind=Axiom` library in `libraries` (including their applicable sorts and premise
shapes); an SMT-LIB `unsat` result is expanded by a **proof-producing adapter** into a sequence of
`ProofStep`s for those rules and then submitted to `check`. The adapter is itself an untrusted
producer: the steps it produces are still replayed one by one. The proof format (Alethe or a
proprietary step format) is an implementation-round decision; the kernel recognizes only rules
registered in the signature.

This requirement turns "trust Z3's unsat" into "trust that the `linarith` rules are registered in
the signature and that the certificate can be checked step by step." Translation bugs are no longer
papered over by the hope that "some other test will expose them"—if a translation bug produces a
certificate with missing steps or incorrect rules, `check` immediately returns `Unproven`. An
`unsat` result for an unregistered theory must never enter the `Proved` path.

**Translation fidelity is a precondition for the producer.** The SMT-LIB encoding must have the same
semantics as language evaluation for every operator over all inputs. Rule registration and
certificate replay guarantee only that "the rules are used correctly"; they cannot guarantee that
"the proposition was translated correctly." Example: for the predicate `{ a >= a / 2 }`, the path
condition for `a` is `-1 <= a <= 0`. In the language, `-1 / 2 = 0`, and `-1 >= 0` is false; in
SMT-LIB, integer `div` is Euclidean division, `-1 div 2 = -1`, and `-1 >= -1` is true—the "result"
obtained from the SMT encoding is therefore wrong under the language's semantics. Each operator's
encoding is consequently pinned by dual testing: the same set of values is evaluated through
compile-time evaluation and SMT evaluation, and the results must be identical. An operator whose
semantics differ from the SMT-LIB operator must either be explicitly rewritten so that it falls
within a registered rule fragment or be marked as not translated—obligations containing that
operator return `Unproven` and must not be approximated using a "similar SMT-LIB operator." Integer
`/` truncates toward zero, whereas `%` is remainder with a result sign matching the divisor
(RFC-011b); both differ from SMT-LIB `div` and `mod` for negative operands and must therefore be
explicitly rewritten according to their respective semantics during translation.

Before the proof-producing adapter is implemented, a **conservative degradation** is permitted: the
arithmetic fragment uses direct kernel rules (structural equivalence, constant folding,
βδι-reduction) and registered proof-library entries; the producer's `unsat` is attached to the
candidate proof only as a `ProducerHint` and does not independently trigger `Proved`. Any missing
certificate yields `Unproven`; the degradation scope, deadline, and user-visible diagnostics must be
documented, and behavior changes in category D require adjudication.

#### 8.4 Budgets (The Producer's, Not the Kernel's)

Budgets constrain the producer's search, not `check`'s correctness—`check` is deterministic replay,
and its step count is determined by the certificate's length.

| Budget dimension               | Default    | Description                                                                         |
| ------------------------------ | ---------- | ----------------------------------------------------------------------------------- |
| Search steps                   | 10,000     | Upper bound on the producer's solving/search steps; exceeding it returns `Unproven` |
| Time                           | 100ms      | Per-obligation search-time limit                                                    |
| Quantifier-instantiation depth | 3          | Depth of nested quantifiers translated by the producer                              |
| Certificate-replay steps       | Hard limit | Maximum `steps.len()` for `check`; exceeding it ⇒ `Unproven`                        |

Exceeding the budget returns `Unproven`, resulting in a compile error + predicate location + a
one-line budget summary (§12.3). There is no degradation, no runtime check, and no silent pass.
Dependent-type pre-reduction (`factorial(5) → 120`, `append([1,2],[3]) → [1,2,3]`) uses direct
kernel rules and does not consume the producer's budget.

The producer's search budget and the kernel's replay-step limit are independent: the kernel
deterministically replays according to certificate length and does not scale with the producer's
budget; exceeding the replay-step limit likewise returns `Unproven`.

#### 8.5 Relationship to the Three-Valued Result, Γ, and the q Erasure Reading

Constant-equality facts in `Γ` (§12) are Γ facts available to the producer; q is the
erasure/ownership reading (011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings
retires, while the `n: N` pin remains; `q=0` evidence is no longer an independent `EvidenceRef`
source. §3.5's statement that "path conditions are background knowledge" is refined precisely to
"path conditions are the `signature`'s local Γ context, passed to `check` with the entry Γ";
certificates do not carry a `context` field.

#### 8.6 wasm and Backend Differences

When wasm has no Z3 (the SMT code is excluded by `cfg(not(target_arch = "wasm32"))`), the producer
has one fewer search path and degrades to `Unproven` (conservative, accepting less). This is
unrelated to "whether signatures agree": under the same `signature`, native has one more producer
candidate and wasm has one fewer, while `Kernel::check`'s behavior is exactly the same. The existing
native/wasm difference table (§Open Questions) is now interpreted in terms of "producer
availability" rather than "decision precision."

Programmers do not need to know that SMT exists. The mental model is: **the compiler passes if it
can verify a proof under the current signature; otherwise, it reports Unproven and suggests
supplying evidence—if the automatic producer cannot find one, write a proof function (a first-class
form of explicit evidence) and let the kernel inspect it.**

#### 8.7 Acceptance Tests

The four groups of R-22 acceptance tests:

- **Adversarial tests**: forged Γ assumptions, forged `GammaVar`, forged `unsat`, forged models,
  unregistered axioms, cross-signature reuse, unknown `space`, and proof functions with incorrect
  types;
- **Mutation testing**: deleting one check (Γ membership, signature hash, final conclusion, or
  counterexample confirmation) must turn the corresponding test red;
- **Regression**: old accepted programs + corpus differential testing; category D changes regenerate
  the baseline in the same commit;
- **Scope/diagnostics**: the three elements of `Unproven` (proposition/reason/location), a
  verifiable `Disproved` counterexample, and a one-line budget summary.

Acceptance goals: zero false acceptances; permanently failing tests cover all the above entry
points; native/wasm produce the same conclusion under the same signature.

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
implementation status.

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

### 11. Runtime Values: No Automatic Dispatch; Failure to Prove Is a Compile Error

The compiler does not switch verification modes according to the source of a predicate's free
variables, nor does it automatically insert runtime checks. When free variables take runtime values
(function parameters, external inputs, `mut` variables), obligations still enter the proof pipeline,
and the decision has only three possible results—`Proved`, `Disproved`, and `Unproven`
(§4.1)—failure to prove is a compile error (§3.4).

When a runtime value needs to be checked, the programmer explicitly writes the check (for example,
the standard library's `assert`), or guards the call with a branch: the guard enters the
flow-sensitive assumption set Γ (§12), and the obligation at the call site derives evidence from it.
An explicit runtime check is value-level behavior: it checks a runtime value, does not enter a
certificate, and does not replace compile-time proof.

### 12. Flow-Sensitive Assumption Set Γ: Strongest-Postcondition Propagation

The compiler maintains a flow-sensitive assumption set Γ that tracks the propositions known to hold
at each control-flow point.

**SP (strongest-postcondition) propagation**:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
y = x + 1           // Γ = {x > 0, y > 1}  ← SP propagation
```

**Kill set for `mut` variables**: after a `mut` variable is reassigned, all assumptions involving
that variable are removed from Γ:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
mut x = x - 5       // Γ = {}  ← x > 0 is killed
```

This is a hard soundness requirement—once a variable's value changes, old assumptions are invalid.

**Branch confluence**: when IF/ELSE or match branches are merged, Γ is the intersection of the
branch assumptions. Only propositions that hold on every path are carried out of the branch.

**Equality bridge (Γ equality facts)**: constant-equality facts in Γ are background knowledge for
elaboration and type equality. In the guard branch of `if y == 42 { f(y)(y) }`, Γ records `y == 42`,
and the call is checked along the existing path for `f(42)`; the verification condition
`{y == 42} ⇒ {y ≡ 42}` uses the existing implication decision. q is the erasure/ownership reading
(011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings retires, while the `n: N`
pin remains; Γ facts are passed to the kernel with the entry Γ, and certificates do not carry
`context`.

#### 12.1 Definition of Definitional Equality (defeq)

This section was added by RFC-039: the equality bridge above supplies Γ equality facts; q is handled
according to 011c §5.6. This section completes the definition of equality itself, where Unproven
occurs for type equalities, and the diagnostic shape.

Definitional equality is the sole equivalence relation on types. It is given by exactly one rule:
after each side is normalized, they are **identical**.

- **Normalization** consists of three kinds of reduction: δ unfolds type aliases and definitions; β
  reduces type-family and dependent-type applications; ι normalizes literal types—the identity of a
  literal type depends only on its value, not on its source spelling (`03` and `3` are the same
  type).
- **Identity** is fully structural: type constructors have the same name, and arguments are
  identical one by one. Definitional equality does not read cache keys, rendered text, or perform
  any inference on refinement predicates.
- **Subtyping is an independent relation**: `A <: B` is decided by subtyping rules; the fact that
  `A <: B` and `B <: A` both hold is not a definition of definitional equality. Bidirectional
  subtyping would mix covariance and interface duck-typing rules into equivalence, contaminating the
  distinction between "assignable" and "equivalent."
- **Different predicates on `Refined` ⇒ Unproven**: when the base types are identical but the
  predicates differ, the compiler returns Unproven, not Disproved. Predicate equivalence belongs to
  the assumption-set Γ layer (the equality bridge above and the Γ equality rules that follow it);
  until that layer is implemented, the compiler can only say "cannot determine equality."

The failure modes of definitional equality are consistent with the three-valued algebra in §4.1:
both sides normalize successfully and are identical ⇒ `Proved`; both sides normalize successfully
but differ ⇒ `Disproved`; either side fails to normalize ⇒ `Unproven` (budget exhaustion or
capability boundary). **Failure to reduce does not produce `Disproved`**—inability to compute does
not imply inequality.

Definitional equality is pure decision: it **does not bind** type variables, accepts success
immediately, and leaves no instantiation behind. Decision points (assignment, actual arguments,
return positions) first use unification; after unification fails, definitional equality may be used,
but any partial bindings produced by the unification attempt must first be rolled back. Without
rollback, an attempt judged unequal leaves bindings behind and contaminates later inference.

#### 12.2 Unproven ≠ False: Where Type Equality Lands

The three-valued algebra in §4.1 applies to every obligation point, and type equality is one of
them. This section applies "Unproven ≠ False" to this layer.

- When an obligation point returns `Unproven`, the compiler **must** report a compile error and must
  not accept the code. The diagnostic must suggest supplying evidence: in the refinement domain,
  write a proof function or reference a proof library entry (§4.3); in the equality domain, provide
  a normalizable form; changing the signature or adding a bridging axiom follows the three
  cross-signature paths in §4.1.
- `Unproven` and `Disproved` must be distinguishable: `Disproved` includes a counterexample (a
  concrete assignment or two unequal sides), while `Unproven` includes an unsolved proposition and
  its reason. Rendering `Unproven` as "does not hold" is an incorrect report.
- `Unproven` **must not** be downgraded to an internal compiler error (E8001). E8001 indicates only
  a consistency failure in the compiler itself; budget exhaustion and capability boundaries are
  boundaries of the compiler's reasoning ability and belong to user-facing diagnostics (RFC-013
  "Message Quality Specification" §5).
- `Unproven` **must not** be silently accepted. When a decision point ends in failure, the user's
  diagnostic must come only from an existing failure path; no second diagnostic path is added, and
  code is not accepted merely because equality could not be determined.

#### 12.3 Diagnostic Shape

An `Unproven` diagnostic must carry all three of the following; if any is missing, it is not
complete:

- **Unsolved proposition**: renderable proposition text (a refinement constraint, the two sides of
  an equality, or a termination measure);
- **Reason**: capability boundary (outside the kernel's inference rules), budget exhaustion, or an
  unbound symbol name—one of these;
- **Location**: source location. A decision point with genuinely no location uses the default
  location, and the implementation comment must state the reason.

Budget details are presented as a **one-line summary** (for example, "budget 10000 steps, 10000
steps used"). The full step count, solver-internal trace, and failure shape go to the verbose
channel or logs, not default output.

This section formally relaxes §4.1's "Unproven → compile error + unsolved proposition +
budget-consumption report": the substance is unchanged—the user must still be able to distinguish
"cannot compute" from "does not hold"; only the presentation granularity of the "budget-consumption
report" is relaxed. The rationale is that the full step count has no action value for the user (who
cannot modify the program based on it) and drifts with implementation details; after narrowing it to
a one-line summary, diagnostic stability and readability improve, while distinguishability is
guaranteed by the "reason" field.

An `Unproven` "evidence-supplementation hint" belongs to the diagnostic's **reason** field: a
capability boundary explains that the current `signature.rules` are insufficient, budget exhaustion
gives a one-line summary, and an unbound symbol name identifies the name for which evidence is
needed. The division of labor between general `Unproven` and refinement-specific codes is described
in RFC-013's draft code table (E4023 / E2031).

### 13. Erasure Model: Proofs/Certificates Are Retained at Compile Time and Erased at Runtime

The three kinds of "erasure" must be distinguished; they apply to different objects:

| Object                                                               | Compile time                                                                                                            | Runtime                                                                                              | Basis                 |
| -------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | --------------------- |
| `ProofTerm` / `Certificate` (a proof verified by `Kernel::check`)    | Retained: `Proved(checked)` enters the compile-time cache for incremental reuse and checking Σ construction obligations | Completely erased: no runtime code is generated and no data slot is occupied                         | §4.1, §4.2            |
| `q=0` compile-time value parameters / `n: N` pins / Σ witness fields | Compile-time values/erasure readings exist; Σ witnesses exist as evidence obligations (§14)                             | Do not occupy slots; `CreateStruct` contains only data fields; value-level `b.w` is rejected (E1114) | 011c §5.6, I4/I6, §14 |
| `TypeLevel` type-level terms / indices                               | Exist as type/index information                                                                                         | Completely erased; do not enter the runtime layout                                                   | 011c §5.7             |

**Proofs/certificates are compile-time objects.** After `check` succeeds, `Proved(checked)` exists
only at compile time: it pins the fact that "the obligation has been verified according to
`signature.hash`," and the cache key contains `signature_hash + proposition + proof`; changing the
signature invalidates it (§4.1). The runtime neither needs nor may carry proofs—type-level proofs
are erased, and `q=0` slots, `n: N` pins, TypeLevel terms, and Σ witnesses likewise do not occupy
the runtime layout (quantifier-reading I4 "erasure completeness", I6 "witness erasure ≠ runtime
check").

**Consistent with the unified term world**: propositions, proofs/certificates, `q=0` terms,
TypeLevel terms, and Σ witnesses are all part of the same set of compile-time terms; erasure is
uniformly defined by the single rule "compile-time terms do not enter the runtime layout," with no
separate rules. How Σ record fields become evidence obligations, how constructors produce proofs,
and how `b.w` is used at type level are described in §14. `Proved(checked)` is cached by
`signature_hash + proposition + proof`, and changing the signature invalidates the cache.

### 14. Dependent Record Σ: Evidence Fields, Construction, and Type-Level Use

A dependent record Σ is a **record type** in the unified term world: later fields may refer to the
names of earlier fields. This section's record is one source of obligations for the §4 proof
kernel—the constructor must supply, for every evidence field, a proof/certificate verified by
`Kernel::check(Γ, proof, proposition, signature)`; proofs are retained at compile time and erased at
runtime as described in §13.

This section provides complete semantics: position rules (§14.1), construction and layout (§14.2),
generics (§14.3), cross-module export (§14.4), type-level use (§14.5), and immutability and
diagnostics (§14.6). Generics, cross-module behavior, and type-level use are all defined here rather
than deferred.

#### 14.1 Field Position Rules: The Space-Template Criterion

Let the fields of a record declaration `R`, in source order, be `f₀, f₁, …, fₙ₋₁`, and let the type
of field `fᵢ` be `Tᵢ`. The decision has three steps: **first determine `space` (Data / Proof /
TypeLevel), then determine the argument positions (earlier / self / forward), and finally determine
the field category**, with no cross-field inference and no guessing from field names:

**First step (space-template criterion, the sole criterion).** Normalize `Tᵢ` and take the value
obtained by instantiating the `SortDecl.space` template (§4.1):

- `space = Proof` (after `Tᵢ` is reduced to a proposition/refinement
  type/`Assert`/`Terminates`/result of a proof family) ⇒ enter evidence classification;
- `space = Data` (`Tᵢ` is `Int`, `Array`, `Vec`, an ordinary record, or a **data type-family
  application**) ⇒ a **data field**, regardless of how many earlier fields it references;
- `space = TypeLevel` (a type-level record/term or index) ⇒ a **compile-time field**, used at type
  level and erased at runtime; it does not enter the evidence position rules;
- if `space` cannot be resolved ⇒ report an error at declaration time; the kernel and field
  classification read only the resolved three-valued result.

The `n` in `Array(Int, n)` references an earlier data field and changes the "length of the data
slot"; it does not generate a proof. Classifying it as a witness would erase the buffer from the
runtime layout—the misclassification this section is intended to eliminate. `space` is calculated
from the template in `signature.sorts` or the library manifest, and `Kernel::check` and field
classification read the same registration; `And(P,Q)`, `ExistsI`, and `Acc` follow the
singleton-elimination criterion in 011c §5.7.

**Second step (position criterion).** This applies only to `space = Proof` and `Tᵢ = P(a₀,…,aₖ)`,
and distinguishes three cases according to the positions indicated by the arguments:

- If all arguments are **strictly earlier data fields** `fₕ (h < i)`, **compile-time constants**,
  **compile-time value parameters** (q=0 parameters such as `Rows` and `Cols` in the `Matrix` of
  RFC-011 §4.1 / SPEC §4.3), or **type parameters** ⇒ the third step classifies the field as
  evidence. A compile-time value parameter takes a concrete constant after instantiation and is
  counted as a compile-time constant (exactly as in SPEC §8.3.1); an uninstantiated open term is
  left to produce `Unproven` at the construction point (§14.3);
- If an argument **is `fᵢ` itself** (a self-referencing refinement such as `v: Pos(v)`) ⇒ the third
  step classifies it as a **data field (admission)**: the field is the variable carrying the value,
  and the `Refined` constraint checks only its own value rather than proving facts elsewhere;
- **Forward references** to a later field `fₕ (h > i)`, **references to another evidence field**, or
  **using `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed:
  `P(fᵢ, fₕ)`; pure self-reference `P(fᵢ)` is the admission case above) ⇒ rejected at declaration
  time. A `P` whose kind is a data family is another category, handled by §14.3 at
  declaration/instantiation.

**Third step (category criterion).** `space=Data` ⇒ data field; `space=Proof` + earlier arguments
(including compile-time value parameters/constants/type parameters) ⇒ evidence; `space=Proof` +
self-reference ⇒ data field (admission); `space=TypeLevel` ⇒ compile-time field (type level,
erased).

| #   | Form                                                                                                                                                                                                                                             | Classification                                                   | Quantity               | Runtime layout                                                                                                                    |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------- | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` and all arguments are strictly earlier data fields / compile-time constants / compile-time value parameters / type parameters (positive example `w: Pos(v)`)                                                                       | **evidence / witness field**                                     | `Some(Quantity::Zero)` | Does not occupy a slot or enter `CreateStruct`; `base` does not enter the runtime layout                                          |
| 2   | `space=Data`: ordinary value types (`n: Int`), data type-family applications (positive example `data: Array(Int, n)`), ordinary records                                                                                                          | **Data field**                                                   | `None`                 | Occupies a data slot and enters `CreateStruct`                                                                                    |
| 3   | `space=Proof` but an argument is `fᵢ` itself (self-referencing refinement `v: Pos(v)`)                                                                                                                                                           | **Data field (admission)**                                       | `None`                 | Occupies a data slot; the `Refined` constraint is checked at the construction point under the existing obligations in §3.1 / §3.3 |
| 4   | `space=Proof` but with a **forward reference** to a later field `fₕ (h > i)`, **a reference to another evidence field**, or **`fᵢ` itself used as an evidence argument while mixed with other fields** (SelfMixed; pure self-reference is row 3) | **Illegal**: rejected at declaration time; no silent degradation | —                      | No field is produced                                                                                                              |
| 5   | `space=TypeLevel` (type-level record/term or index)                                                                                                                                                                                              | **Compile-time field (type level)**                              | `Some(Quantity::Zero)` | Does not occupy a slot or enter `CreateStruct`; does not enter the evidence position rules                                        |

The five rows are not conflated: row 2 means that "ordinary value types/data families" are always
data fields; row 3 is the admission data field for a "proposition family with pure self-reference";
row 4 means that a "proposition family with an invalid position" is always rejected at declaration
time; row 5 covers type-level/index compile-time fields. **SelfMixed belongs to row 4**: pure
self-reference `P(fᵢ)` is the admission data field in row 3, whereas using itself together with
other fields as an evidence argument, `P(fᵢ, fₕ)`, is a declaration-time rejection. These are
distinguished by whether the set of free names is exactly `{fᵢ}`. **There is no path in which "a
forward reference also counts as a data field"**—a forward reference neither occupies a data slot
nor enters `runtime_field_index`.

**A witness may depend only on strictly earlier data fields.** The arguments of an evidence field
`fᵢ: P(fₕ,…)` must not reference another evidence field, a later field, or `fᵢ` itself as an
evidence argument (pure self-reference is the admission data field in row 3 of the table, while
mixing self-reference with other fields is the declaration-time SelfMixed rejection in row 4); the
kind criterion for `P` is given in §14.3. This "space template + strict precedence + data fields
only" rule guarantees that, when construction reaches `fᵢ` in declaration order, all arguments
already have compile-time values, the proposition is closed, and `check` can be called.

**Positive example (evidence) and negative example (data family):**

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }        // space=Proof

Box: Type = {                            // Positive example: w is evidence
    v: Int,          // f0 data field
    w: Pos(v),       // f1 evidence: P=Pos is Proof, the argument v is a strictly earlier data field => q=0
    z: Int,          // f2 data field; runtime index = 1 (w is skipped)
}

Buf: Type = {                            // Negative example: data is still a data field
    n: Int,                 // f0 data field
    data: Array(Int, n),    // f1 data field: Array is a Data family, n only determines the length, and does not generate a proof
                            // runtime index = 1, occupies a slot, enters CreateStruct
}

Admission: Type = {                      // Self-referencing refinement: data field, not evidence
    v: Pos(v),              // Proof family but the argument is itself => admission (row 3 of the table)
}

// Compile-time value parameters as evidence arguments (RFC-011 §4.1 / SPEC §4.3, §8.3.1)
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    _assert_rows: Assert(Rows > 0),   // Rows is a compile-time value parameter (q=0) => evidence
    data: Array(Array(T, Cols), Rows), // Array is a Data family => data field
}
```

The `Rows` and `Cols` of `Matrix` are compile-time value parameters (they take concrete constants
after instantiation), and `Assert(Rows > 0)` has `space=Proof` with an argument that is a
compile-time value parameter ⇒ `_assert_rows` is an evidence field; `data` references the same
compile-time value parameters, but `Array` has `space=Data` ⇒ it is still a data field. The B.2
decision procedure therefore has an explicit criterion for "compile-time value parameters": it looks
at whether they are referenced in type position (the strength declaration in RFC-011 §4.1), rather
than guessing from field names.

**`base` does not enter the runtime layout**: `w: Pos(v)` is the proof of `Pos(v)` and does not
carry an Int value. Its `Refined.base` (`Int`) is only type information for kernel
equality/normalization and never receives a runtime slot. `StructType.fields` uses
`Vec<StructFieldInfo>{ name, ty, quantity, is_mut, has_default }` to represent this separately:
`quantity == Some(Quantity::Zero)` denotes a witness, and `None` denotes a data field; here, `None`
means "data field," not "unresolved."

**Evidence fields must not have default values (source-level rule).** An evidence field has no
runtime value to supply, and the construction view in §14.2 has no argument position for it;
consequently, the form `field: Type = expression` must not appear on an evidence field;
`StructFieldInfo.has_default` is always `false` for a witness. Giving an evidence field a default
value (`w: Pos(v) = expr`) is rejected at declaration time (DefaultOnEvidence); it is not silently
treated as a data field with a default and does not enter the constructor's default-value filling.
Data-field default rules (optional at construction / required when there is no default) apply only
to data fields; the corresponding clauses in SPEC §3.1.1 and §8.3.1 use this rule as their basis.

Representation-layer interfaces: `ast::StructField.quantity`, `mono::StructFieldInfo.quantity`, and
`ir::TypeDeclField.quantity` all have the same type; `mono::quantity_is_witness` /
`StructFieldInfo::is_witness` / `is_witness_bearing` are the sole decision procedures; and
`mono::runtime_field_index` is the **sole mapping point** from declaration order to runtime data
order (a witness returns `None`). The pre-classification `space` query reads `signature.sorts` /
`LibraryRef.manifest`, not a second classification table.

#### 14.2 Constructors: Data-Only at Source Level, Evidence Automatically Synthesized at Compile Time

**There is only one source-level construction form: `Box(v, z)` (data arguments, in declaration
order).** An evidence field **does not occupy any construction-argument position**—there is neither
a form that passes a witness as a value nor an "evidence argument position"; the arity of `Box`
counts only the data fields `v` / `z`, not `w`. **Evidence does not come from construction
arguments; it comes from proof obligations generated automatically at the construction point.** This
distinguishes three views:

| View                                                                              | Form        | Arity                                                                         | Who produces the evidence                                                                                                                                                              |
| --------------------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source-level / compile-time construction view                                     | `Box(3, 5)` | **compile-time arity = runtime arity = number of data fields (2 here: v, z)** | The construction point automatically generates a `FieldObligation`; the producer supplies a candidate `Certificate` → `Kernel::check`                                                  |
| Runtime construction view (`translator::synthesize_constructor` / `CreateStruct`) | `Box(3, 5)` | runtime arity = 2                                                             | None: `CreateStruct.operands` contains only the data-field local slots `v=3, z=5` (the runtime index of `z` is 1, skipping `w`), and `local_count` counts the data fields, with no `w` |

The automatic synthesis path substitutes the compile-time values of strictly earlier data fields
into `P` to obtain a closed proposition; the producer (§8: direct kernel rules / `Γ` evidence /
proof library / SMT search) supplies a candidate proof/certificate, and
`Kernel::check(Γ, proof, proposition, signature)` verifies it; `Proved(checked)` is retained at
compile time and erased at runtime as described in §13.

**Default values serve data fields only.** Under the source-level rule in §14.1, evidence fields
cannot have default values: the `optional` values generated by `bind_args_to_params` come only from
the `has_default` of **data fields**; witness fields enter neither `param_names` nor `optional`; the
default-value filling in `translator::synthesize_constructor` and the default-field slicing in
`ir_gen` follow the non-witness field order and do not generate a default expression or zero
register for an evidence field. When `Box(3, 5)` omits a data field, the data field's default/zero
value is filled in; omitting an evidence field is not possible—it has no argument position to omit.

**Explicit evidence is not a construction argument; it is an independent declaration.** When the
automatic producer cannot supply a verifiable certificate (`Unproven`), the programmer supplies
explicit evidence as described in §4.3—writing an **independent proof function** (whose return type
equals the proposition to be proved) or registering a named proof in a `proof library`, referenced
by `FieldObligation` as `EvidenceRef::ExplicitProof` / `LibraryProof`; the construction expression
is not rewritten, no `Box(..., proof)` form is added, and no default value is written for an
evidence field (the DefaultOnEvidence rule in §14.1 rejects it at declaration time). **Passing one
extra evidence argument in a source-level construction** (`Box(3, 5, evidence)`) is **not allowed**:
under the six argument-binding rules for a single point, the extra argument cannot be bound to any
data-parameter slot and reports an argument error in the E1010 / E1014 family; it is not silently
swallowed.

`FieldObligation` must be able to represent both "no certificate has been produced yet" and "a
verified certificate has been produced," so the original `evidence: EvidenceRef` (which could only
refer to explicit evidence and could not hold a producer-synthesized `Certificate`) is split into
two slots:

```text
FieldObligation {
    record         : TypeId,
    field          : FieldId,
    proposition    : Proposition,
    evidence_ref   : Option<EvidenceRef>,   // Explicit evidence supplied by the programmer; None during automatic synthesis
    certificate_ref: Option<CertificateRef>,// Certificate synthesized by the producer and verified by check; None when unverified
    signature_hash : ContentHash,
}
CertificateRef { id: CertId, signature_hash: ContentHash }  // Points to Proved(checked) in the §13 compile-time cache
```

The legal combinations of the two slots are: `(Some(ev), None)` = explicit evidence awaiting replay;
`(None, Some(cr))` = automatically synthesized and already verified; `(None, None)` = awaiting the
producer's search; `(Some, Some)` is illegal (one obligation does not consume two proofs). After
`check` succeeds, `certificate_ref` is written, while `evidence_ref` is retained as provenance.

`FieldObligation` is generated during the refined walk in `checker/refinement.rs`; field binding
reuses `bind_args_to_params` (the six rules for argument binding at a single point), and decision
reuses the sole unit `judge_refined_obligation`. **No value is supplied when proof fails**: supply
explicit evidence according to §4.3 or return `Unproven` (E2031 / general E4023); there is no such
thing as an incorrectly written witness value.

A self-referencing refinement field (`v: Pos(v)`) is a data field: its `Refined` constraint is
decided at the construction point under the existing call-site obligations (§3.1 / §3.3), is not an
evidence field, does not generate a `FieldObligation`, and does not change `runtime_field_index`.

#### 14.3 Generic Records: Proof-Family Parameter `P` (Kind `T -> Proposition`)

A type is a "parameterized record + **proof-family parameter**." The kind of `P` has the same source
as §14.1's space-template criterion: **the result sort must be `space=Proof`**, meaning that `P` is
a proof/type family (a family of propositions); a data family's kind does not satisfy this
criterion. `T -> Proposition` is kind notation (`Proposition` is an alias for the `SortSpace::Proof`
sort in §4.1), and **does not appear in source-level type-name positions**: the following `yaoxiang`
block uses the currently parseable form `P: (T: Type) -> Type`, while the kind constraint is decided
at declaration and instantiation and is not written into parseable code.

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

// Source-level form: P is a type-level function parameter; the kind constraint (result space=Proof) is explained in the prose
Cell: (T: Type, P: (T: Type) -> Type) -> Type = {
    v: T,            // Data field
    w: P(v),         // Evidence: P is a Proof family, the argument v is a strictly earlier data field
}
```

- **Kind criterion** (prose notation, not source-level syntax): in `P: T -> Proposition`,
  `Proposition` is an alias for the `SortSpace::Proof` sort (§4.1); equivalently, the application
  result of `P` has `space=Proof`. The `space=Data` of `Array: (T: Type, N: Int) -> Type` means that
  passing it to `Cell` is a **kind mismatch, rejected at declaration time** (the parameter
  declaration's kind is `T -> Proposition`, so binding a data family is a type error, not a case in
  which "`w` degenerates into a data field"; §14.1 row 2 applies only to fields that **directly
  name** a data type family). The multi-argument form `(T, U) -> Proposition` is analogous; all
  arguments appear in declaration order on strictly earlier data fields.
- `P` and `T: Type` both occupy compile-time parameter positions (q=0, RFC-011 §4.1). When
  `Cell(Int, Pos)` is instantiated, `P` is bound to the concrete predicate `Pos` (`space=Proof`),
  and the proposition of `w` becomes `Pos(v)`; the position rules are exactly those in §14.1;
  `Cell(Int, Array)` is rejected at declaration/instantiation time for the kind mismatch.
- `P` is not a value parameter and occupies no runtime slot; while `P` is unbound (the generic is
  not instantiated), the result sort of `w` is still `Proof` (its kind has been declared), but the
  proposition is an open term and the **construction point returns `Unproven`** (not a
  declaration-time rejection); it is not silently accepted and does not degenerate into a data
  field. After instantiation, the decision is rerun according to §14.1.
- Evidence classification for a generic record is rerun according to §14.1 **after instantiation**:
  `StructType`'s `quantity` remains `Some(Zero)` after `P` is substituted by `substitute`;
  `mono::substitute` and the Struct arm of `types::solver` propagate `quantity` field by field and
  do not create a second decision procedure.
- The export of the generic `Cell` carries `P`'s kind (`T -> Proposition` notation) and the
  field-obligation template in `TypeDefPayload` (§14.4); the correspondence between the source-level
  `(T) -> Type` and the kind notation is defined by the declaration/instantiation criterion.

#### 14.4 Cross-Module Export: `TypeDefPayload` Carries Propositions/Evidence Slots

When a record containing evidence fields is used across modules, its propositions and evidence slots
must be exported with the type definition, so that the importer does not "re-guess by field name."
The carrier is `frontend::module::TypeDefPayload`:

```text
TypeDefPayload {
    // …existing fields…
    type_params      : [TypeParam { name, kind }]        // Includes P: T -> Proposition (§14.3)
    field_obligations: [FieldObligation]                 // See §14.2; [] for records without witnesses
    evidence_slots   : [EvidenceSlot {
        field          : FieldId,
        quantity       : Quantity,                       // Always Zero
        proposition    : Proposition,                    // May contain earlier FieldPath references
        evidence_ref   : Option<EvidenceRef>,            // Explicit evidence source; None during automatic synthesis
        certificate_ref: Option<CertificateRef>,         // Verified-certificate reference; None when unverified
        signature_hash : ContentHash,                    // Invalidated according to the signature in §4.1
    }]
    libraries        : [LibraryRef]                      // Libraries referenced by propositions/evidence; carried across modules
}
```

- Export surface: when `checker.rs` constructs `TypeDefPayload`, it fills one `EvidenceSlot` for
  every field whose `quantity == Some(Zero)`; `field_obligations` and `evidence_slots` have the same
  source and are not maintained separately.
- Import surface: after obtaining an `EvidenceSlot`, the importer validates it using **its own
  current `LogicSignature`**—if the `signature_hash` differs, it follows the three cross-signature
  paths in §4.1 (translation term / bridging axiom / reproof) and must not directly reuse the
  exporter's `Proved`; every library referenced in `libraries` must appear in the importer's
  `libraries` list, or the result is `Unproven` with a prompt to register the library or write a
  bridge.
- Construction points in multiple files/modules reuse the same `judge_refined_obligation`;
  cross-module use does not introduce a second decision entry point (RFC-039's prohibition on silent
  channels).

#### 14.5 Type-Level `b.w`: `ConstExpr::FieldPath` + Evidence Term

A witness field may **only be used at type level** (`b.w` is user-writable type-level syntax, as
explained by the replacement of 4A at the end of this section); value-level reads are always
rejected:

- **Term representation**: `ConstExpr::FieldPath { base: Box<ConstExpr>, field: FieldId }` is a
  field-path term in the unified term world. `b.w` in a type position resolves to
  `FieldPath(NamedVar("b"), "w")`; it denotes the **evidence term** (proof term) corresponding to
  `EvidenceSlot.evidence_ref`.
- **Evidence term**: `EvidenceTerm(FieldPath, EvidenceRef, signature_hash)` is one `EvidenceRef`
  source for a `Certificate` (§4.2), corresponding to the explicit evidence or verified certificate
  in the two slots `FieldObligation.evidence_ref` / `certificate_ref` (§14.2). When `b.w` is used in
  another proposition (such as `Q(b.w)`), the producer treats `EvidenceTerm` as a premise of the
  candidate certificate, and `Kernel::check` replays it according to the signature; it is not reused
  if `signature_hash` differs.
- **Type-level uses**: `FieldPath` may appear in predicate arguments, type-constructor argument
  positions, as an evidence-term premise in another proposition, and in
  `TypeDefPayload.evidence_slots[i].proposition` (indexed slot by slot). Note: a `FieldPath`
  pointing to a witness is a **proof-term premise** and falls outside data-field arguments—the §14.1
  constraint that "evidence-field arguments accept only strictly earlier data fields" governs the
  data arguments of `P`; it does not prohibit using the proof term of an earlier evidence field as a
  premise of a new proposition (the latter is replayed through `check`). `b.w` does not produce a
  runtime value or occupy a data slot.
- **Value-level rejection**: `b.w` in a value expression (the `Struct` arm of `FieldAccess` and the
  `TypeRef→Struct` arm) reports **E1114** (`witness_field_not_readable`). `FieldPath` is not a value
  term, and neither the `Evaluator` nor IR generation materializes a value for it.
- The exhaustive `match` on `ConstExpr` (including `const_eval::substitute`, `free_names`,
  `Display`, the `translate:` family, `proof_execution`, `fold_proof_call_arg`, and others) must
  handle `FieldPath`; an evaluator in the item language that does not support it returns `Unproven`
  when it encounters `FieldPath`, rather than silently treating it as `NamedVar`.

```text
// Design sketch: b.w in a type position resolves to FieldPath + evidence term
// Type-level use: use b.w as an evidence premise
useWitness: (b: Box) -> Type = { Proved(b.w) }   // b.w resolves to FieldPath + evidence term
// Value-level b.w => E1114
```

#### 14.6 Immutability, Erasure, and Diagnostic Codes

- **5A is wholly immutable**: a record containing any evidence field is wholly immutable—data fields
  must not declare `mut`, must not be assigned, must not be borrowed through `&mut`, and must not
  serve as the receiver of a write method (including automatic `WriteBorrow`). Otherwise, a witness
  proposition might become invalid due to a field rewrite, and there is currently no runtime check
  or revalidation; violations report **E1115** (`witness_record_immutable`). A finer-grained
  linear/uniqueness design is deferred to a separate RFC.
- **Erasure**: an evidence field's `quantity=Zero` ⇒ it does not occupy a runtime slot;
  `CreateStruct` / `GetField` / `SetField` / `resolve_field_index` recognize only the data order in
  `runtime_field_index`; a `Proved(checked)` certificate is retained at compile time and erased at
  runtime as described in §13.
- **Division of diagnostic-code responsibilities** (each code governs one concern; no code borrowing
  and no silence):

| Code      | Trigger                                                                                                                         | Meaning                                                                      |
| --------- | ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| **E4018** | An evidence proposition at a construction point is disproved (a counterexample confirmed by `check` / a direct kernel decision) | A refinement-predicate violation, with counterexample                        |
| **E2031** | An evidence proposition at a construction point is `Unproven` (refinement path, with the `assigned`/`var`/`constraint` slots)   | The refinement constraint cannot be proved; suggest explicit evidence (§4.3) |
| **E1114** | Value-level read of witness field `b.w`                                                                                         | A witness field cannot be read at value level                                |
| **E1115** | `mut` / field assignment / `&mut` / write receiver on a witness-bearing record                                                  | The record is wholly immutable                                               |
| **E4023** | General `Unproven` outside the refinement path (e.g. the `FieldPath` evaluator is unsupported)                                  | General inability to prove, with proposition/reason/location (§12.3)         |

`ProofFunctionRequired` still uses E4020; the division between general `Unproven` and E2031 is
unchanged (§12.3, RFC-013). The **declaration-time rejection list** (aligned item by item with row 4
of §14.1 and the kind criterion in §14.3, comprising four categories) is:

| #   | Rejected form                                                                                            | Explanation                                                                                                     |
| --- | -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` but with a **forward reference** to a later field `fₕ (h > i)`                             | Invalid position                                                                                                |
| 2   | **Referencing another evidence field** as an argument                                                    | Invalid position                                                                                                |
| 3   | **Using `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed: `P(fᵢ, fₕ)`) | Invalid position; pure self-reference `P(fᵢ)` is the admission data field in row 3 of §14.1 and is not rejected |
| 4   | `P`'s **kind is a data family** (§14.3)                                                                  | Kind mismatch; a type error at declaration/instantiation time                                                   |

In addition, giving an evidence field a default value (`w: Pos(v) = expr`, DefaultOnEvidence, §14.1
source-level rule / §14.2 construction rule) is also rejected at declaration time—it has no runtime
value to supply and is not silently treated as a data field. Items (1)–(3) in the table above are
the invalid-position forms in row 4 of §14.1 (item 3 is SelfMixed), and item (4) is the kind
mismatch in §14.3; together they constitute the four declaration-time rejection categories. Default
values constitute an independent field-declaration check and are not counted as part of those four
categories.

All these forms are rejected directly at declaration; they do not proceed to the construction point
and are not silently degraded into data fields. A `space=Data` data type-family application
(including `Array(Int, n)`) and a pure self-referencing refinement with `space=Proof` (`v: Pos(v)`,
admission) are both legal data fields. **An uninstantiated generic is not a declaration-time
rejection**: according to §14.3, while `P` is unbound, the result sort of `w` is still `Proof` and
the proposition is an open term, so the **construction point** returns `Unproven` (E2031 / E4023);
it is not silently accepted and does not degenerate into a data field. The assignment of
declaration-time diagnostic codes (new declaration-time codes or reuse of E1001/E1114/E1092) is
deferred to implementation round D2; this section defines only the rejection list and semantics and
does not reserve code numbers.

## Detailed Design

### Syntax Changes

| Before (RFC-022)                            | After (This RFC)                                                                                                                                                         |
| ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `//! requires: NonEmpty(n) = n > 0`         | Compile-time predicate as a parameter type `(b: Positive(b))`                                                                                                            |
| `//! ensures: ExistsMax(result, arr)`       | Return type uses a return-value parameter `-> (result: IsMax(T, arr, result))`                                                                                           |
| `/*! invariant: ... !*/`                    | Compile-time predicate type annotations on variables—Floyd–Hoare invariants                                                                                              |
| `//! decreases: n`                          | The measure is written in the refined type position (`Terminates`); the compiler explores automatically first and requests an explicit measure only if exploration fails |
| Specifications are comments                 | Specifications are part of the type system                                                                                                                               |
| No evidence beyond `/*! invariant: ... !*/` | Dependent record Σ: evidence fields (quantity Zero / q=0) are distinguished from data-family fields using the space template; see §14                                    |

### Syntax

**Compile-time predicates introduce no new keywords.** `{}` is the proof space and is exactly
consistent with the existing type-definition syntax. A compile-time predicate is simply a function
returning Type—`name: (params) -> Type = { assertions }`. At a use site, it is an ordinary function
call—`Positive(b)`, `IsMax(T, arr, result)`.

```bnf
# 编译期谓词 = 返回 Type 的函数，{} 内为编译器验证的断言
# 使用现有函数/类型语法，无需新增 BNF 规则
predicate ::= identifier ':' params '->' 'Type' '=' '{' assertions '}'
```

**Implementation status: parseable forms of predicate bodies.** The parser currently accepts
predicate bodies of the form `{ name comparison expression }`, as well as conjunctions of the same
kind connected by `and`; when the left side of the comparison is an arithmetic expression, it
reports E0010. The quantifier bodies in this RFC (`forall j in …: …`, such as `IsMax` and `Sorted`)
and the predicate bodies with bound variables (`{ s: Int; … }`, such as `SumUpTo` and `UpTo`) are
target forms and currently also report E0010. The implementation of both forms is registered in the
WBS of the Verification Core Design Outline (`docs/src/dev/design/verification.md` §10.0).

**Predicate-application arguments must have compile-time constant forms**—literals, variables (bound
by name), type applications (recursively extracted), or **compile-time referable function
references** (function names). An argument shape that cannot be converted to a constant expression
reports **E1092**, and a mismatch between the number of arguments and the predicate declaration's
parameter count reports **E1093**. Arguments are bound positionally to the parameter list, and
predicate arity is determined by the declaration—`Positive(x)` has one parameter,
`IsMax(T, arr, result)` has three, and `Terminates(m)` and `Terminates(FnType, m)` have one and two
parameters respectively—refinement constraints are **never silently discarded** (previously,
arguments that could not be converted caused the constraint to disappear silently, and bindings that
violated the constraint passed silently).

**New syntactic concept: return-value parameter**—in `-> (name: Type)`, `name` is the return-value
parameter.

A return-value parameter is one of the syntactic concepts YaoXiang introduces over the existing
function syntax (record evidence fields reuse existing field syntax; see §14). Its semantics are:

- The value of `name` is provided by a `return` statement
- `name` exists only in the type signature and is referenced by postcondition predicates (such as
  `-> (result: IsMax(T, arr, result))`)
- `name` does not enter the function body's scope and does not appear at call sites
- A return-value parameter is **optional**—when there is no postcondition, the signature is
  identical to an ordinary function (`-> Int`), with no additional burden

The reason for introducing it is that a postcondition needs to refer to "the value the function is
about to return." Without a return-value parameter, the compiler could only enable predicates to
refer to the return value through a special rule (such as an implicit variable `$result` or
`__retval__`). A return-value parameter makes this reference explicit—it is simply a parameter whose
value is provided by `return` rather than by the caller.

A **proof function** is not a new concept—it is simply a YaoXiang function whose return type is the
proposition being asserted. When the compiler returns Unproven, the programmer supplies a proof
function, and the type checker verifies it in exactly the same way it verifies any function's return
type. No new syntax, keywords, or rules are needed.

> **The boundary between the two.** In the correctness domain (a predicate's Unproven), evidence is
> supplied **in the body**: write a function whose return type is the proposition to be proved. In
> the termination domain (§6.9), a measure is supplied **in type position**: write
> `Terminates(measure)` as the type of a binding or function signature. The former is "write a proof
> for a proposition that cannot be proved," while the latter is "explicitly declare a measure that
> cannot be explored"; the mechanism is the same in both cases (both are refinement-type
> applications), but the location differs. The termination domain does **not** require writing a
> `_proof` function.

### Type-System Impact

- **Type universe**: compile-time predicates reside at the Type₂ level—functions accepting values
  and returning Type are at the same level as type constructors
- **Interaction with generics**: compile-time predicates may carry generic parameters, such as
  `NonEmpty: (T: Type) -> (arr: Array(T)) -> Type`
- **Interaction with ownership**: expressions in compile-time predicates obey ownership rules and
  may only be read, not written
- **Type inference**: arguments of compile-time predicates participate in HM type inference
- **Dependent record Σ**: record fields are divided into data fields and evidence fields
  (`Quantity::Zero`) according to §14's space template + position rules; proof family parameter
  `P: T -> Proposition` and `TypeDefPayload.evidence_slots` provide complete semantics for generics
  and cross-module use

### Runtime Representation

Compile-time predicates are completely erased at runtime: obligations are decided at compile time
(§11), a failed decision is a compile error, and proofs that pass do not enter the runtime layout:

- **Representation after erasure**: after `Kernel::check(Γ, proof, proposition, signature)` verifies
  a proof, `Proved(checked)` is retained at compile time and completely erased at runtime.
  `Positive: (x: Int) -> Type = { x > 0 }`—the runtime representation of the parameter
  `b: Positive(5)` is simply `Int`; the refinement condition `{ 5 > 0 }` has passed, and the
  proof/certificate does not enter the runtime layout. Σ evidence fields behave the same way
  according to §14: `base` does not enter the layout, `CreateStruct` is data-only, and a value-level
  `b.w` reports E1114.

Placing a compile-time predicate in a type position (such as `f(x: Positive(x))`) does not create a
wrapper type or allocate extra memory; when `x` comes from runtime input, no runtime check is
inserted either.

**Interaction constraints with borrows and shared-library values**: a compile-time predicate may
reference only immutable borrows or values whose ownership has been transferred. A compile-time
predicate that references a mutable borrow is rejected with a compile error, because the compiler
cannot guarantee at compile time that the validation result will still hold at runtime.

### Compiler Changes

1. **Parser**: compile-time predicates and proof functions use standard function syntax and require
   no additional parsing rules
2. **Proof kernel**: `Kernel::check(Γ, proof, proposition, signature)` and `CheckVerdict`; replays
   the `signature.rules` steps of a proof (core proof term or `Certificate`) and verifies that
   `GammaVar` matches an entry Γ; it is the sole exit for `Proved`
3. **Logic signatures and libraries**: `LogicSignature` (sorts / rules / axioms /
   `libraries: [LibraryRef]` / hash), where every `LibraryRef` carries `kind/id/manifest/hash`; the
   signature hash covers every library; signatures are replaceable, and cross-signature use follows
   an explicit translation or bridging axiom
4. **Certificate producers** (untrusted): direct kernel rules, Γ equality facts, q erasure readings,
   proof functions, SMT-LIB 2.6 translation (Z3 by default, CVC5 as an alternative), tactics, and
   proof search; all supply only candidate proof terms / `Certificate`s, and `unsat` does not
   directly produce `Proved` (§8)
5. **Verification-condition generation**: WP/SP calculi, loop invariants, and §14's
   record-construction `FieldObligation` (field position rules / `bind_args_to_params` /
   `judge_refined_obligation`), producing propositions and candidate proofs/certificates without
   deciding them independently
6. **Error reporting**: a counterexample confirmed by `check` + unsolved proposition + reason +
   evidence-supplementation hint + associated source location (§12.3)

### Backward Compatibility

- ✅ Code that does not use compile-time predicates remains completely unchanged
- ✅ Compile-time predicates have zero runtime overhead: proofs are erased at compile time, and no
  runtime check is inserted (§11)
- ⚠️ RFC-022's `//!` syntax is no longer supported—but 022 was never implemented, so there is no
  migration burden
- ⚠️ Record types gain §14's evidence-field position rules: programs in which "a field name happens
  to be a predicate application and is silently treated as a data field" now receive compile-time
  witness classification (value-level read E1114; witness-bearing record immutability E1115). This
  is an externally visible behavior change and is registered as a semantic-correction D/E category
- ⚠️ The kernel entry point changes to `Kernel::check(Γ, proof, proposition, signature)`: old
  three-argument call sites use a one-version compatibility layer; `Certificate.context` retires,
  and assumptions come only from Γ
- ⚠️ `space` expands to `Data/Proof/TypeLevel` + templates: programs using the previously binary
  `SortSpace` must be reclassified by family; an unknown space is an error
- ⚠️ The call-side evidence obligation for `q=0` retires, while the `n: N` pin remains; the q view
  migrates according to 011c §5.6
- ✅ Behavior of old accepted programs remains unchanged; category D changes are registered
  individually, and baselines are regenerated and manually reviewed in the same commit

## Trade-offs

### Advantages

- **Full realization of the Curry–Howard correspondence**: types are propositions, programs are
  proofs, `name: Proposition = Proof`; propositions and certificates inhabit the unified term world
- **Uniformity**: compile-time predicates and ordinary functions use exactly the same syntax, with
  no conceptual split
- **Producer transparency**: programmers do not need to know that SMT exists; the mental model is
  "supply explicit evidence → the kernel verifies it according to the signature"; the backend is
  replaceable
- **Incremental adoption**: start with one compile-time predicate and gradually expand coverage
- **Minimal runtime overhead**: proofs/certificates and `q=0`/`n:N`/TypeLevel terms are retained at
  compile time and erased at runtime; the compiler does not insert runtime checks

### Disadvantages

- **Compilation time**: the certificate producer's search and the kernel's replay both increase
  compilation time, but the producer budget (§8.4) and certificate-step limit keep this under
  control
- **Boundary of automatic proof**: when the producer cannot supply a verifiable certificate, the
  kernel returns `Unproven` and suggests supplying evidence. This is an inevitable consequence of
  the halting problem. The kernel honestly distinguishes "cannot compute" from "does not hold"
- **Learning curve**: writing effective compile-time predicates and proof functions and choosing a
  logic signature require understanding the Curry–Howard correspondence and the basic intuition of
  "signature relativity"
- **Implementation complexity**: unifying the compile-time proof pipeline requires careful design

### Risk Mitigation

- A hard producer budget (10,000 search steps / 100ms / instantiation depth 3) and a
  certificate-replay-step limit; exceeding the budget returns `Unproven` (§8.4)
- Dependent-type pre-reduction: deterministic value computation is handled first by direct kernel
  rules, and the producer handles only nondeterministic parts
- `Unproven` is not a dead end: supply explicit evidence (a proof function, a proof library entry,
  or a changed signature / bridging axiom, §4.3); in the termination domain, supply a measure in
  type position (§6.9)—all are verified by `Kernel::check`
- Incremental verification: `Proved(checked)` is cached by
  `signature_hash + proposition + certificate`, and only modules whose signatures changed or whose
  certificates became invalid are recomputed
- Clear error messages + counterexamples confirmed by `check` + unsolved proposition + reason +
  evidence-supplementation hint + a one-line budget summary (§12.3)

## Alternatives

| Option                                                             | Why It Was Not Chosen                                                                                                                                                                                                                                            |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| RFC-022: `//!` comment-style specifications                        | Specifications and types are split apart, violating the Curry–Howard correspondence                                                                                                                                                                              |
| Separate specification files (such as CVL)                         | Specifications and code are separated, increasing maintenance cost                                                                                                                                                                                               |
| Runtime assertions only                                            | Cannot statically guarantee correctness                                                                                                                                                                                                                          |
| External proof assistants (such as Coq)                            | Disconnected from the compiler and require a separate proof language and trust boundary. YaoXiang's choice is that proofs are YaoXiang code and certificates are verified by `Kernel::check` according to a replaceable signature, with no hard-coded trust root |
| **This proposal: compile-time predicates as first-class citizens** | ✅                                                                                                                                                                                                                                                               |

## Implementation Strategy

### Phase Division

| Phase       | Content                                                                                                                                                                                                                                                                                                                              |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Phase 1** | `Kernel::check(Γ, proof, proposition, signature)` + `LogicSignature` + `ProofTerm`/`Certificate` + `CheckVerdict`; three-valued spaces and templates; direct kernel rules (structural equivalence, βδι-reduction, defeq)                                                                                                             |
| **Phase 2** | Manifests and hashes for axiom libraries / proof libraries; conversion of proof functions into core proof terms; a proof-producing adapter that expands `unsat` into `ProofStep`s for registered rules; dual tests for per-operator fidelity of SMT translation (§8.3); conservative degradation of SMT in Phase 1 to `ProducerHint` |
| **Phase 3** | Exhaustive obligation generation (§3.4); loop-exit verification conditions + termination checking (§6, §6.9) + dependent record Σ field position rules, construction obligations, and type-level `FieldPath` use (§14), all through the same `check`                                                                                 |
| **Phase 4** | Certificate caching by `signature_hash` + incremental verification + cross-module evidence slots in `TypeDefPayload` + cross-signature translation/bridging axioms + IDE support (§14.4)                                                                                                                                             |

### Dependencies

- RFC-010: Unified Type Syntax — compile-time predicates are based on `name: type = value`
- RFC-011: Generics System — compile-time predicates may carry generic parameters
- RFC-009: Ownership Model — expressions in compile-time predicates obey ownership rules
- RFC-011c: Complete Π/Σ Core — proof terms, three-valued spaces, erasure, and the kernel (draft)
- RFC-027a: Termination Measures — `Terminates` and explicit measures (draft/accepted)
- RFC-027c: L2 Relation Specification — State/Hoare/relation verification (draft)

## Open Questions

- [x] **Z3 availability for the wasm32 target**: wasm has no Z3 (all SMT code is excluded by
      `cfg(not(target_arch = "wasm32"))` ). Scope and degradation direction: - `ownership.rs`
      `smt_cut` always returns `false` → back-edge traversal → **conservative rejection** (sound
      direction, merely less precision) - Termination-checking strategy 1 and predicate levels 2b/3
      are skipped entirely

  Differences between wasm and native:

  | Path                                            | native   | wasm       | Degradation direction                                        |
  | ----------------------------------------------- | -------- | ---------- | ------------------------------------------------------------ |
  | Explicit termination-measure decision           | Decided  | `Unjudged` | Report as unprovable (§6.9), without a counterexample        |
  | Well-foundedness decision                       | Decided  | `Unjudged` | Report as unprovable (§6.9), with a direction to investigate |
  | SMT implication level for refinement predicates | Executed | Skipped    | Falls back to `Unproven`                                     |

  wasm merely lacks producer search paths: every undecidable case falls back to `Unproven` and
  reports a compile error (§12.2), while `Kernel::check` itself is unchanged. Under §8.6's
  interpretation, the difference is in "producer availability": the difference between native and
  wasm lies only in "whether it can be proved automatically," not in "whether unprovable code is
  accepted." To achieve equal precision on both targets, see issue #376 for the proposal and cost
  (conclusion: prioritize a JS-side Z3 instance rather than linking Z3 into the main wasm binary—
  the latter requires replacing the emcc build system and growing the artifact from 3 MB to ~20 MB).

- [x] **SMT solver selection**: Z3 by default (MIT license, the most widely used verifier). CVC5 is
      an SMT-LIB-compatible alternative selected by a compiler flag. SMT-LIB 2.6 is the producer's
      translation target—it is only an input format for candidate certificates, and the trust
      boundary is the signature and kernel; `Proved` still has exactly one exit: `Kernel::check`
      (§8). No custom generic solver interface is implemented, and `unsat` is not treated as a
      decision result.
- [x] **Specific solver-budget values**: producer search steps 10,000 / time 100ms /
      quantifier-instantiation depth 3, plus a separate certificate-replay-step limit (§8.4). These
      are fixed internally by the compiler, with no knob. They are adjusted only if a real use case
      demonstrates that they are insufficient (not because "the user wrote it incorrectly").
- [x] **Quantifier support scope**: the language does not restrict quantifier order. Compile-time
      predicates accept Type parameters—Type includes function types—so higher-order quantifiers are
      a natural consequence of the type system and require no special syntax. The producer can
      process first-order quantifiers (forall/exists, including interleaved nesting, limited by
      budget depth 3) and supply candidate certificates; when it cannot supply a verifiable
      certificate for a higher-order quantifier, the kernel returns `Unproven` and suggests
      supplying explicit evidence—write a YaoXiang proof function whose return type equals the
      proposition (§4.3), verified by `Kernel::check` under the current signature. No external
      export, no AI, and no interactive proof mode are needed. Everything is YaoXiang code, and
      everything is verified by the proof kernel.
- [x] **Counterexample formatting**: source variable names are used directly as SMT variable names
      (with module prefixes to avoid collisions). The `sat + model` returned by the producer is a
      candidate counterexample and must be confirmed by `Kernel::check` before the proposition is
      rendered as false. Output format: variable name = concrete value + source location +
      predicate-definition location. No complex mapping layer is implemented.
- [x] **Interaction between compile-time predicates and borrows/shared-library values?** → Decision:
      compile-time predicates may reference only immutable borrows or values whose ownership has
      been transferred. Mutable-borrowed values may not appear in compile-time predicates.
- [x] **Extending the forall-predicate violation-count measure to non-adjacent operations?** → Do
      not extend the template sequence. Non-structural recursion (gcd-like non-direct decrease,
      mutual recursion, merge partition) requires an explicit measure in type position from the
      programmer (§6.9); the hard-safety philosophy remains unchanged (an incorrect measure is still
      rejected by a counterexample confirmed by `check`; a human can fail to prove something but
      cannot prove something false).
- [x] **Combinatorial explosion when enumerating linear rank functions**: the candidate-enumeration
      limit is three bounded variables. For ≤3, all linear combinations are enumerated and each
      candidate certificate is submitted to `Kernel::check`. For >3, only single-variable measures
      are attempted (`v_i`, `u_i - v_i`), and failure immediately reports a compile error—prompting
      the programmer with "the loop has >3 bounded variables; the automatic producer cannot
      synthesize a multivariable measure; please supply explicit evidence." This is intended to
      force programmers to write simpler loops.

## References

- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-011: Generics System Design](011-generic-type-system.md)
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
