---
title: 'RFC-027: Compile-Time Predicates and Unified Static Verification'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-06-07'
updated: '2026-12-07'
impl_status: 'in-progress'
impl_percent: 82
issue_number: 90
issue_url: 'https://github.com/ChenXu233/YaoXiang/issues/90'

issue: '#90'
---

# RFC-027: Compile-Time Predicates and Unified Static Verification

> **References**:
>
> - [RFC-009: Ownership Model](009-ownership-model.md)
> - [RFC-010: Unified Type Syntax — `name: type = value` Model](010-unified-type-syntax.md)
> - [RFC-011: Generic Type System Design](011-generic-type-system.md)
> - [RFC-024: Concurrency Model Based on `spawn` Blocks](024-concurrency-model.md)
>
> **Supersedes**:
> [RFC-022: Hoare Logic Static Verification Support (Specification Comments and Specification Types)](../deprecated/022-hoare-logic-static-verification.md)
> — Deprecated

## Abstract

This document proposes introducing **compile-time predicates** into YaoXiang as first-class citizens
and unifying all compile-time static verification into a single **proof pipeline**. A compile-time
predicate is not an add-on specification comment—it is a function. A function that returns `Type`
can be used in type positions, where the compiler calls it at compile time and checks its result.
Types are propositions, and compile-time evaluation is proof.

**Core thesis**: The sole job of type checking at compile time is to construct and verify proof
terms. Type equalities, token conflicts, dependent type reduction, compile-time predicate
evaluation, and Hoare-logic implications are all different kinds of type checking within the same
compile-time proof pipeline. They share one pipeline and one proof kernel, `Kernel::check`. Proof
terms and propositions inhabit the same **unified term world** (RFC-039); propositions are given
meaning by a **logic signature** `LogicSignature`; proof terms are represented as core proof terms;
external lemma and axiom libraries are encoded as **certificates** `Certificate`. Relative to a
signature, both forms are validated only by the kernel according to that signature’s rules. SMT
solvers, tactics, and proof search are all **untrusted certificate producers**: they merely search
for certificates; `unsat` is not `Proved`. When the kernel returns `Unproven`, the programmer writes
a YaoXiang proof function as explicit evidence —which is itself a proof term, validated by the
kernel in exactly the same way as validating the return type of any function. Everything is YaoXiang
code, and everything is verified by the proof kernel.

## Motivation

### Why Deprecate RFC-022?

RFC-022 designed specifications in the form of `//!` comments:

```yaoxiang
max: (T: Ord) -> ((arr: Array(T, n)) -> T) = {
    //! requires: NonEmpty(n) = n > 0          ← 这是独立于类型的注释
    //! ensures: ExistsMax(result, arr[0..n])   ← 这是独立于类型的注释
}
```

This commits a fundamental error in the Curry–Howard correspondence: **splitting specifications and
types into two layers**. Comments are not types. Comments do not participate in type checking.
Comments reflect an “external tool” mental model.

The white paper states this clearly:

> “There are no `//!` comments. There is no separate specification language. Everything is within
> the type system.”

### Current Problems

- RFC-022’s `//!` comments are an add-on syntax independent of the type system.
- Specification types and ordinary types form two separate systems, creating conceptual redundancy.
- The split behavior of validating in Debug builds while ignoring specifications in Release builds
  undermines uniformity.
- SMT solvers are traditionally perceived as external tools or as “trusting Z3’s `unsat`”—YaoXiang
  instead treats them as untrusted certificate producers: they produce candidate certificates, which
  the proof kernel validates.
- Type checking, borrow checking, compile-time predicate checking, and macro expansion each follow
  different paths.

### The Correct Mental Model

Type checking can be abstracted as a function:

```
Kernel::check(Γ, proof, proposition, signature) → Proved | Disproved(Model) | Unproven
```

All compile-time checks—simple type matching, borrow conflict detection, and compile-time predicate
validation—are subtasks of this function. They share one proof pipeline and differ only in
proof-term complexity and construction strategy.

Every obligation carries the currently effective `LogicSignature`. When the kernel returns
`Unproven`, the programmer supplies explicit evidence: a proof function whose return type equals the
proposition to be proved serves as a certificate. The kernel validates it with the same
signature—and this is the same operation as ordinary type checking. Signatures are replaceable:
changing the signature changes the inference rules, but the kernel and its three-valued result
remain unchanged (§4.1).

## Proposal

### 1. `{}` Is the Proof Space: Types Are Assertions, and Verification Is Type Checking

YaoXiang’s `{}` is the compile-time proof space. Everything inside it is an assertion, and the proof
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
#          参数在签名处          {} 内只有断言
#          编译器在编译期调用时验证 x > 0

List: (T: Type) -> Type = { data: Array(T) }
#      ^^^^^^^^              ^^^^^^^^^^^^^^^
#      参数在签名处           编译器验证 type_of(T) == Type，type_of(data) == Array(T)
```

The pattern is always the same: `name: (params) -> Type = { assertions }`. The compiler does not
distinguish “type assertions” from “value assertions”—both are evaluation targets in the proof
pipeline.

**Loop invariants do not need to be written separately. Type annotations on variables are
Floyd–Hoare invariants.**

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # 标注引用 i——告诉编译器 s 的类型依赖 i
    mut i: UpTo(arr.len) = 0     # 初始化时 i=0，验证：0 == sum(arr[0..0]) → True
    while i < arr.len {
        s += arr[i]  # 编译器验证：s_new == sum(arr[0..i+1])
        i += 1       # i 变更→触发 s 依赖重验证：s 满足 SumUpTo(arr, i_new)
    }
    return s  # s: SumUpTo(arr, arr.len) = sum(arr[0..arr.len])
}
```

The compiler generates one verification condition for the loop body: induction hypothesis (type
annotation) → assignment operation → whether the new value satisfies the type annotation. Once the
producer supplies a candidate certificate for the induction step and `Kernel::check` accepts it,
every iteration is covered automatically. No `: decreases` is needed, no `: Invariant` is needed,
and no inductive proof is needed—induction is decomposed into local VCs for each assignment.

### 2. Preconditions/Postconditions: Compile-Time Predicates on Parameter and Return Types

Abandon RFC-022’s `//! requires`/`//! ensures`. Compile-time predicates become type annotations on
parameters or return values.

**On the parameter side, there is a function call.** A compile-time predicate is a function that
returns `Type`; using it on the parameter side means calling it—just like `factorial(5)`. The
return-value side introduces a new concept: a return-value parameter.

```yaoxiang
# 前置条件：参数类型中显式调用编译期谓词
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b
#                       ^^^^^^^^^^  b 是当前形参名，传给 Positive 做参数
#                       编译器在调用点提取实参值，代入 b，验证 Positive(实参)
#                       例：divide(10, 2) → 验证 Positive(2) = { 2 > 0 } → True
#                       例：divide(10, 0) → 验证 Positive(0) = { 0 > 0 } → False → 编译错误

# 后置条件：返回值形参 + 编译期谓词
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = {
    forall j in 0..arr.len: result >= arr[j]
}

NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
#                                            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
#                                            result 是返回值形参，值由 return 提供
#                                            编译器在 return 点代入返回值，验证后置条件
    candidate = arr[0]
    for i in 1..arr.len {
        if arr[i] > candidate { candidate = arr[i] }
    }
    return candidate
}
```

**Key rules**:

- **Parameter side**: `b: Positive(b)`—`b` is the current parameter name and is passed to `Positive`
  as an argument. This uses function-call syntax, with no implicit behavior.
- **Return side**: `-> (result: IsMax(T, arr, result))`—`result` is a return-value parameter whose
  value is supplied by a `return` statement. `result` exists only in the type signature and is
  referenced only by predicates; it does not enter the function body’s scope and does not appear at
  the call site.
- **Return-value parameters are optional**: without a postcondition, omit them; the signature is
  exactly like an ordinary function (`-> Int`).
- **Uniformity**: parameter and return-value parameters are the same
  concept—`parameter_name: predicate_call(argument)`—and differ only in whether the value is
  supplied by the caller or by `return`.

### 3. Path-Condition Propagation: Compile-Time Verification of Runtime Values

When a compile-time predicate is used at a binding position, its arguments are supplied explicitly
by the programmer. When a runtime value enters a refinement-type argument, the producer collects
path conditions and produces a candidate certificate, which `Kernel::check` validates under the
current `LogicSignature`—there is no need for the programmer to implicitly pass proof; explicit
evidence is a first-class form of supplementary evidence (§4.3).

#### 3.1 Explicit Function Calls

When a compile-time predicate is used at a binding position, arguments are supplied explicitly by
the programmer—it is a function call, with no implicit behavior.

`Positive: (x: Int) -> Type = { x > 0 }` is a compile-time predicate constructor. When it appears at
a binding position (a parameter declaration, variable declaration, or return type), the programmer
explicitly supplies the name of an already-bound variable:

```yaoxiang
b: Positive(b)
// b 已被声明为当前形参，Positive(b) 是函数调用
// 正格化后：b: { b > 0 }
```

The compiler does not need to fill in arguments implicitly—`b: Positive(b)` is a function call, just
like `f(5)`. `b` is bound as a parameter name, and its type annotation `Positive(b)` refers to `b`
itself. This is the standard dependent-type pattern, not an implicit expansion rule.

**Unification with RFC-010’s `self`**: RFC-010 establishes that `self` is not a keyword but merely a
naming convention for parameters (“writing `p`, `this`, or `x` has exactly the same effect”).
`b: Positive(b)` shares the same mechanism: a parameter name can be referenced in a type annotation.
`self` appears in the position `self: Point`, while `b` appears in `b: Positive(b)`. In both cases,
the type annotation refers to the parameter itself. The only difference is the complexity of the
type annotation; the mechanism is exactly the same—once a name is bound, the type may depend on that
name.

Return types likewise use explicit function calls:

```yaoxiang
Sorted: (arr: Array(T)) -> Type = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }

sort: (arr: Array(T)) -> (result: Sorted(result)) = { ... }
//                        ^^^^^^^^^^^^^^^^^^^^^^^
//                        result 是返回值形参，Sorted(result) 是函数调用
//                        编译器在 return 点将返回值代入 result，验证 Sorted(返回值)
```

The same applies to local variable declarations:

```yaoxiang
let x: Positive(x) = 5
// x 绑定为 5，Positive(5) → { 5 > 0 } → True → 通过

// let y: Positive(y) = 0
// y 绑定为 0，Positive(0) → { 0 > 0 } → False → 编译错误
```

#### 3.2 Path-Condition Collection

When runtime values occur in conditional branches, the compiler automatically collects path
conditions to form an **assumption set** for the current scope. These assumptions serve as
background knowledge for compile-time Bool evaluation.

```yaoxiang
if y > 0 {
    // 编译器在此分支内自动获得假设：{ y > 0 }
    let result = divide(x, y)
    // 验证条件：(y > 0) ⇒ (y > 0)
    // 证明管道判蕴含成立 → Proved
} else {
// 此分支假设：{ !(y > 0) }
// 如果要调用 divide(x, y)，验证条件为 !(y > 0) ⇒ y > 0
    // 证明管道判不蕴含 → Disproved
}
```

This is not a special pattern hard-coded into the compiler—it is the natural behavior of the
compile-time proof pipeline. At every type-checking call site, the pipeline receives:

```
{背景假设} ⇒ {验证目标}
```

The proof pipeline determines entailment. `Proved` → accepted, `Disproved` → compile error plus a
counterexample, `Unproven` → compile error plus an unsolved proposition. Background assumptions come
from the path conditions at the current program point.

#### 3.3 Assumption Stack

While analyzing control flow, the compiler maintains an assumption set for each basic block:

- **if guard**: `if y > 0` → push `y > 0` onto the true branch and `!(y > 0)` onto the false branch
  (if an `else` is present)
- **match pattern**: `if let Some(v) = opt` → push `opt == Some(v)` within the branch
- **Logical conjunction**: `if x > 0 and y < 10` → push `x > 0` and `y < 10` within the branch
- **Function precondition**: when calling `divide(a, b)`, the evidence that `b` satisfies `Positive`
  must come either from the current assumptions or from the argument’s own refinement-type
  annotation (`b` is already annotated as `Positive`, so its type carries `b > 0`)
- **Assignment**: when `let z = y` is executed, the refinement conditions already attached to `y`
  are transferred to `z`

All assumptions are materialized during elaboration as Proof variables in Γ and passed to
`Kernel::check` with the entry Γ; only when the producer needs SMT does it translate the same Γ into
SMT-LIB background assertions. Certificates do not carry assumptions.

#### 3.4 Compile Error When No Static Evidence Exists

If the programmer directly writes:

```yaoxiang
divide_user_input: (x: Int, y: Int) -> Int = divide(x, y)
```

The current program point has no `y > 0` assumption, and the argument `y` itself has no `Positive`
type annotation. The verification condition is:

```
{} ⇒ { y > 0 }
```

The pipeline returns `Disproved` (not entailed) → compile error:

> Unable to prove that argument `b` satisfies `Positive` in the `divide` call. `y` comes from the
> function input and has no proven bound. Consider guarding the call with an if branch:
> `if y > 0 { divide(x, y) }`.

YaoXiang requires static evidence whenever a runtime value enters a refinement-type argument. This
is central to the hard-safety philosophy: no code may pass compilation unless `Kernel::check` can
validate a certificate under the current signature.

#### 3.5 Relationship to the Unified Pipeline

Path-condition propagation is not an additional mechanism. It is a direct extension of the
compile-time proof pipeline into control-flow analysis:

| Stage                             | Responsibility                                                                                                                                       |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Path-condition collection         | The compiler’s control-flow analysis stage annotates each basic block with an assumption set                                                         |
| Verification-condition generation | When a type constraint requiring verification is encountered, merge path conditions with argument type information                                   |
| Proof-pipeline decision           | The certificate producer produces a candidate proof/certificate → `Kernel::check(Γ, proof, proposition, signature)` → three-valued result            |
| Result                            | `Proved` → accepted; `Disproved` → compile error + counterexample; `Unproven` → compile error + unsolved proposition + suggestion to supply evidence |

There are no new components and no special rules. Path conditions are the local assumption set `Γ`
of a `LogicSignature`; they share the same pipeline and budget system as type equalities and borrow
constraints.

### 4. Proof Kernel: `Kernel::check`

All compile-time checks share one pipeline and one **proof kernel**. The kernel’s sole decision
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
returns the same result; it does not read solver state, the clock, or file paths. It does exactly
one thing—replay the derivation steps of the `proof` according to the `rules` of the `signature`,
checking the rule instance, premises, Γ membership, and substitutions of every step, and verifying
that the final conclusion is exactly the `proposition`. The kernel does not search, guess, or
complete proofs; if a proof is missing a step, uses the wrong rule, or has a mismatched conclusion,
it must not return `Proved`.

- **Γ is a real type context**: variable bindings plus Proof-type assumptions. Path conditions are
  materialized into Γ Proof variables during elaboration; assumptions come only from here.
- **`proof` has two forms**: internal proofs use core proof terms (011c); a `Certificate` encodes
  the steps of an external lemma or axiom library. Both forms use the same entry point and the same
  kernel; there is no second checker.
- **`Certificate` does not carry a `context` field**: certificates provide no assumptions;
  `Assumption` may only refer to variables in Γ.
- **The signature provides rules and libraries**: sorts/rules/axioms/libraries/hash all reside in
  `signature`; `check` recognizes only rules and axioms registered in the signature.

This is the same picture as RFC-039’s **unified term world**: type positions and value positions
share one set of compile-time terms; the proposition `Proposition`, proof terms `ProofTerm` /
`Certificate`, and the sorts/rules/axioms in the signature are all terms in this one set; there is
no separate proof language. Definitional equality (§12.1) is pure decision, the erased reading of
`q=0` is handled according to 011c §5.6 (`n: N` remains pinned, while the call-site evidence
obligation for ordinary bindings retires), and Σ witnesses (§13) are construction-site
obligations—all three feed into the same `check`; none opens a separate trust channel.

The three values of `CheckVerdict<Checked>` are consistent with §4.1: `Proved(checked)` carries a
kernel-validated proof/certificate, `Disproved(model)` carries a kernel-confirmed counterexample,
and `Unproven` carries the unsolved proposition and reason. Only `Proved(checked)` allows an
obligation to pass; `checked` is the proof/certificate that can be cached at compile time and reused
incrementally.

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
division of proof theory:

```text
CheckVerdict<C> = Proved(checked: C) | Disproved(model: Model) | Unproven(reason, subject)
```

- **`Proved(checked)`** → halt; the proof has been validated step by step under the `signature`, and
  its conclusion equals the `proposition`. The obligation passes; `checked` is the proof/certificate
  that can be cached at compile time (§13).
- **`Disproved(model)`** → halt; a counterexample `model` exists. Compile error + counterexample +
  source location.
- **`Unproven(reason, subject)`** → within the current signature, evidence, and resource limits, the
  producer did not deliver a verifiable proof/certificate. Compile error + unsolved proposition +
  reason + **suggestion for supplementary evidence** (the diagnostic shape in §12.3).

**Public result and implementation result**: the public type is `CheckVerdict<Checked>`, where
`Checked` is a kernel-validated `ProofTerm` or `Certificate`; on the implementation side,
`ProofResult = Result<C, ProofFailure>` adapts the payload of the same result. `ProofFailure`
uniformly carries the failure side (`Disproved` / `Unproven`, etc.), so the diagnostic layer
recognizes only one failure algebra.

**`Unproven` ≠ `False`.** The kernel saying “this cannot be computed” is not equivalent to the
proposition being false—it only means that no certificate capable of passing the check exists under
the current `signature` and evidence set. This is honest, not a defect.

**The logic signature `LogicSignature`** determines “what counts as a valid derivation step.” It is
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

Each `SortDecl` in `sorts` has a `space` template, which is the **sole criterion for whether an
application of a type family is a proposition, data, or a type-level term**. `space = Proof` means
that inhabitants of the sort are proof terms (the results of propositions, refinement types, or
proof families), `Data` means that inhabitants are runtime data (`Int`, `Array`, `Vec`, ordinary
records), and `TypeLevel` means compile-time type-level terms that are erased at runtime. `Pos`
(refinement predicates such as `{ v > 0 }`), `Assert`, `Terminates`, and `proof/type family`
functions that return `space=Proof` types have `space=Proof`; data type families such as
`Array: (T: Type, N: Int) -> Type` have `space=Data`. The space of a record or Π type is computed by
`Join` over the field or return types, and the space of a type-family application is computed by
template instantiation; `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and
`Data` joined with any template yields `Data`. The `space` is registered by library manifests
/predicate declarations, not guessed from field names, argument shapes, or syntax that “looks like a
predicate”; §14.1’s evidence classification reads only this field. `And(P,Q)` takes `Proof` when P
and Q are both `Proof`; `ExistsI` and `Acc` follow the singleton-elimination criterion in 011c §5.7;
if `space` cannot be resolved, elaboration reports an error, and the kernel accepts only the
resolved three-valued result.

`libraries` is a **list**: one signature may adopt multiple axiom libraries and multiple proof
libraries simultaneously (for example, the built-in `linarith` axiom library + the user’s `zfc-core`
axiom library + the `std-proofs` proof library + a project-private proof library). Each library
carries `kind`, `id`, `manifest`, and `hash`; every entry in `axioms` belongs to a `kind=Axiom`
library according to its `LibraryId`, while proof-library entries belong to a `kind=Proof` library
according to their `LibraryId`. `signature.hash` covers `sorts/rules/axioms` **and every entry in
`libraries`** (not merely one); adding or removing any library or changing any byte of a manifest
changes the signature and invalidates cache keys, certificates, and incremental reuse. Proof-term
and `Certificate` modes share the same signature hash domain; changing the signature invalidates the
caches and certificates of both modes.

- `sorts`, `rules`, and `axioms` are the body of the signature; every entry in `axioms` must belong
  to a `kind=Axiom` library’s `manifest` in `libraries`. If a certificate references an axiom not
  registered by any library, `check` rejects it.
- Every `LibraryRef` in `libraries` has its own manifest and content hash: the manifest lists entry
  IDs, proposition/rule shapes, and provenance, while `hash` is computed over the manifest’s
  canonical bytes; `kind` distinguishes axiom libraries from proof libraries. The signature `hash`
  covers `sorts/rules/axioms` and **all** `LibraryRef` entries (not two).
- Built-in libraries (`Int` linear arithmetic, `Array` lengths, `Assert` bridging, etc.) are also
  ordinary `LibraryRef`s in `libraries`, merely distributed with the compiler; they stand alongside
  user and project libraries and are **not hard-coded trust roots in the kernel**. Trust comes from
  the fact that “this signature and its `libraries` list were adopted by this compilation,” not from
  the name of a library or solver.

Signatures are replaceable, and replacement means replacing data, not replacing the kernel:

| Signature                                         | sorts / rules                                                          | Typical use                                              |
| ------------------------------------------------- | ---------------------------------------------------------------------- | -------------------------------------------------------- |
| Classical arithmetic fragment                     | Linear-arithmetic sorts + no quantifier rules                          | `x > 0`, `0 <= idx < arr.len`                            |
| Classical first order (including excluded middle) | Classical sequent rules + excluded-middle axiom                        | Classical implications, proof by contradiction           |
| Constructive                                      | Constructive rules, no excluded middle, no double-negation elimination | Extracting witnesses and avoiding nonconstructive proofs |
| ZFC fragment                                      | Set-theory sorts + registered choice/extension axioms                  | Propositions requiring set-theoretic vocabulary          |

`Proved` is always **relative to a signature**: the same proposition may be `Proved` under a
classical signature but `Unproven` under a constructive signature. A certificate carries
`signature_hash`; `check` first verifies that the hash matches and then replays the certificate; a
mismatched hash immediately yields `Unproven`, with no attempt at “roughly compatible” reuse.

**Cross-signature use must be explicit.** Let `A`/`B` be two signatures, `P` a proposition in `A`,
and `certA` a certificate validated under `A`. To use the conclusion under `B`, there are only three
legal paths, each of which must leave a checkable trace:

1. **Translation term**: provide `translate: A.Proposition → B.Proposition` and a certificate for it
   validated under `B` by `check`; obtain `Q = translate(P)`, and then prove `Q` under `B`.
2. **Bridging axiom**: register an explicit bridging axiom in a `kind=Axiom` library under
   `B.libraries` (for example, “the relevant rule of `A` has a corresponding interpretation on the
   relevant sort of `B`”); the certificate references `(LibraryId, AxiomId)`, and `B.hash` changes
   accordingly.
3. **Re-proving**: construct a fresh certificate for `P` directly under `B`.

Implicit transport of the form “`Proved` under `A` ⇒ `Proved` under `B`” is never permitted, nor is
it permitted to reuse `certA` under a different signature hash. Cross-module export of Σ (§13) and
cross-module forms of erased `q` readings follow the same three paths.

The hard budget limit is the engineering answer to the halting problem (figures in §8.4). There is
no knob—providing one would amount to asking users “do you think your program will halt?”, which
neither users nor compilers know. Exhausting the budget yields `Unproven(reason=BudgetExceeded)`,
not `Disproved`.

#### 4.2 `ProofTerm` / `Certificate`: Proof Terms Relative to a Signature

A **certificate** encodes proof steps from an external lemma or axiom library and has meaning only
relative to a `LogicSignature`. Internal proofs use core proof terms directly (011c); both forms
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

`check` performs four mechanical checks on every `ProofStep`: ① `rule` exists in `signature.rules`;
② `premises` refer to earlier steps, registered axioms, Γ variables, or explicit evidence, and each
is resolvable; a `GammaVar` must match an entry Γ, and certificates provide no assumptions; ③ after
applying `subst` to the rule pattern, it is identical to `conclusion` (equality is determined by the
pure decision procedure in §12.1); ④ the conclusion of the final step is identical to the proof’s
conclusion. If any check fails, the result is `Unproven`, and the failing step is identified; a
producer’s `unsat` does not bypass these four checks.

A `ProducerHint` is only a hint: a producer may attach it to a candidate certificate (for example,
an SMT-LIB script, model, or tactic trace), but the kernel neither executes it nor treats it as a
rule; the hint only serves to “show how to complete the candidate into checkable `steps`”. If
completion fails, the result remains `Unproven`.

#### 4.3 After `Unproven`: Supply Explicit Evidence (Proof Functions Are First-Class)

When the kernel returns `Unproven`, the diagnostic must suggest **supplementary evidence** and
distinguish “cannot be computed” from “does not hold” (diagnostic shape in §12.3). Valid forms of
supplementary evidence are treated as “first-class”—they are proof terms in the unified term world:

- **Proof function**: a YaoXiang function whose return type equals the proposition to be proved.
  Elaboration converts it to a core proof term; `EvidenceRef::ExplicitProof(ProofTerm)` carries that
  term, and `AstNodeId` is used only for diagnostics. The kernel validates it by the same mechanism
  used to validate `add(a, b): Int`. During migration, a Bool execution form is permitted, but trust
  assumptions and a migration inventory must be registered in the signature; new code must return a
  proof term for the proposition.
- **axiom library entry**: an axiom registered in the signature, via `EvidenceRef::LibraryAxiom`.
- **proof library entry**: a named proof (reusable, unit-testable, and carrying a manifest hash),
  via `EvidenceRef::LibraryProof`.
- **Existing kernel certificate**: a certificate already `Proved(checked)` under the same
  `signature_hash`, reused directly or as a premise.
- **Change signature / add axiom / write translation term**: follow the three cross-signature paths
  in §4.1, explicitly register the relevant item, and run `check` again.

```text
命题    = 类型（统一项世界里的 Proposition）
证明    = 程序（该类型的一个值，即 core proof term / Certificate 的 steps）
验证    = Kernel::check(Γ, proof, proposition, signature)
信任    = 该签名被本次编译采用 + 证明逐步可重放；不来自求解器
```

If an SMT/tactic/proof-search-produced candidate certificate cannot be completed into `steps`, it
falls back to `Unproven`—the programmer supplies explicit evidence or asks the producer to try
another search path. No AI, no export to Coq, and no new concepts are needed.

```yaoxiang
# 命题：编译器无法自动证明的精化属性
FirstIsMin: (T: Ord, arr: Sorted(T)) -> Type = {
    forall i in 0..arr.len: arr[0] <= arr[i]
}

# 显式证据：程序员写一个函数，返回类型就是上面的命题
# 内核验证它——和验证 add(a,b): Int 完全一致
first_is_min: (T: Ord, arr: Sorted(T)) -> FirstIsMin(T, arr) = {
    ...
}
```

**A property that cannot be proved automatically at compile time → the programmer supplies explicit
evidence (a first-class proof term) → the kernel validates it under the signature.** The entire
process is a smooth gradient—the producer handles easy certificates, leaving the difficult reasoning
to you.

#### 4.4 Layered Dependencies Within the Pipeline

The producers above share the same `Kernel::check` interface, but there is an orchestration order.
Type equalities are prerequisites for all subsequent analyses; ownership/token checks depend on type
information; refinement-predicate validation depends on the results of the first two layers. The
compiler orchestrates by layer, and expressions that fail at a lower layer do not enter higher
layers, avoiding wasted search budget on programs with type errors; **the conclusion of every layer
must still be validated by `check`; the layer order only determines which candidate certificate is
requested from the producer first**.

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

| Layer                  | Execution Time | Input      | Output | Example                                        |
| ---------------------- | -------------- | ---------- | ------ | ---------------------------------------------- |
| Value-level function   | Runtime        | Value      | Value  | `add: (a: Int, b: Int) -> Int = a + b`         |
| Type constructor       | Compile time   | Type/value | Type   | `List: (T: Type) -> Type = { data: Array(T) }` |
| Compile-time predicate | Compile time   | Value      | Type   | `Positive: (x: Int) -> Type = { x > 0 }`       |

All use the same `name: type = value` syntax. Compile-time predicates and type constructors use the
same compile-time proof pipeline—`{}` is the proof space.

### 6. Loops: Floyd–Hoare Verification-Condition Generation

Loops do not require separate `: Invariant(...)` or `: decreases(...)` annotations. Compile-time
predicate type annotations on variables define Floyd–Hoare-style assertions—the compiler generates
verification conditions from the type annotations, and the proof pipeline checks whether each
assignment preserves the type.

The core mechanism is that each assignment corresponds to a Hoare triple `{P} x := e {Q}`, with the
verification condition `P ⇒ Q[e/x]`. The compiler generates one verification condition for the loop
body—once the proof pipeline establishes the induction step, every iteration is covered
automatically.

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # 标注引用 i；初始化时 i=0，验证：0 == sum(arr[0..0]) → True
    mut i: UpTo(arr.len) = 0     # 验证：0 <= 0 <= arr.len → True
    while i < arr.len {
        # 编译器对循环体生成一次 VC。前提：s 满足 SumUpTo(arr, i)，i 满足 UpTo(arr.len)。
        #
        # s += arr[i]：
        #   验证义务：s_new 满足 SumUpTo(arr, i)（当前 i 不变）
        #   代入 s_new = s_old + arr[i]：
        #     需要 s_old + arr[i] == sum(arr[0..i+1])
        #     从归纳假设 s_old == sum(arr[0..i])，两边加 arr[i]：
        #     sum(arr[0..i]) + arr[i] == sum(arr[0..i+1])
        #   编译器 + SMT：线性算术，毫秒级 → Proved
        #
        # i += 1：
        #   i 变更 → 依赖图中 s 的类型标注引用了 i → 触发重验证
        #   新的验证目标：s 满足 SumUpTo(arr, i_new)
        #   即 s == sum(arr[0..i_new)，由上一步保证 → Proved
        s += arr[i]
        i += 1
    }
    return s  # 此时 s: SumUpTo(arr, arr.len)，即 s == sum(arr[0..arr.len])
}
```

A loop invariant is the type annotation on a variable—the programmer writes the type, and the
compiler checks the induction step. The compiler need not “discover” invariants or “perform
induction automatically”—it decomposes inductive proofs into local verification conditions for each
assignment operation and hands them to the proof pipeline to solve piecewise.

#### 6.1 Dependency Tracking: Dependent Types on Mutable Variables

The mechanism above requires the compiler to know that the type annotation `SumUpTo(arr, i)` of `s`
refers to `i`—when `i` changes, the type constraint of `s` changes accordingly. This requires the
compiler to maintain a **type dependency graph between variables**.

**Data structure**:

```
TypeDepGraph: Map<VarName, Set<VarName>>
# 键是被依赖的变量，值是类型标注中引用了该变量的变量集合
# 例：{ i: {s}, j: {s, t}, ... }
```

**Construction**: when the type checker processes `mut v: Pred(... x ...) = init`, it resolves
free-variable references in the arguments of `Pred(...)`. If an argument refers to another mutable
variable `x` in the current scope, it records `x → v` in the dependency graph.

**Trigger**: when the depended-on variable `x` is assigned, the compiler:

1. Finds every variable `{v₁, v₂, ...}` in the dependency graph that depends on `x`.
2. For each `v`, generates the verification condition: “does the current value of `v` satisfy the
   updated type `Pred(... x_new ...)`?”
3. Sends the VC into the proof pipeline.

**Assignment-order sensitivity**: dependency tracking naturally enforces the correct assignment
order. Using `SumUpTo(arr, i)` as an example:

```yaoxiang
# 正确顺序
s += arr[i]   # s_new 满足 SumUpTo(arr, i+1)
i += 1        # i 变更 → 重验证 s 满足 SumUpTo(arr, i_new) → True

# 错误顺序——编译器拒绝
i += 1        # i 变更 → 重验证 s 满足 SumUpTo(arr, i_new)
              # s 尚未更新，s_old == sum(arr[0..i_old]) ≠ sum(arr[0..i_new])
              # → 编译错误：变量 s 不满足类型 SumUpTo(arr, i_new)
s += arr[i]   # 不可达
```

**Combined dependencies**: one variable may depend on several variables. A type annotation such as
`{ v: Int; v == x + y }` depends on both `x` and `y`—a change to either triggers revalidation.

**Relationship to the proof pipeline**: dependency tracking is a trigger for VC generation, not an
independent validation mechanism. It answers “when must a VC be generated?”—the proof pipeline
answers “does the VC hold?”.

### 7. Termination Checking

**Scope: refinement types.** Termination is not an independent switch; it is part of a **validation
mode**: once a type is refined (`Refined { base, constraint }`), the computation annotated by it
enters validation mode, and termination must be proved within that mode. Ordinary types that are not
refined do not enter validation mode and generate no termination obligations.

Two consequences follow:

- **Loops**: a bare `while` does not enter validation mode; when a measure variable has a refinement
  annotation (such as `i: UpTo(n)`), it enters validation mode and termination must be proved.
- **Recursion**: when a function signature contains a refinement (a refined parameter or a return
  type containing a refinement), it enters validation mode, and every recursive call site must prove
  that the measure strictly decreases.

Fully automatic handling is preferred within the mode: the compiler first explores for a measure
automatically; if it can prove termination, the code passes; if exploration fails and no explicit
measure was supplied, compilation fails. There is no **annotation syntax** escape hatch—the measure
and termination proposition belong in the type position, with no new `decreases`-style syntax. See
§6.9 for the shape of measures and explicit fallbacks.

#### 6.1 Design Principles

The compiler automatically extracts the information needed for termination proofs from two places:

1. **Variable type annotations**: boundary constraints in refinement types (for example, `UpTo(n)`
   provides the upper bound `n` and lower bound `0`)
2. **Loop-body operations**: the operation applied to variables on each iteration

The compiler tries four measure-synthesis strategies in priority order and stops when it finds one.
The four strategies form a **restricted template sequence for measure exploration**; their input
consists of refinement constraints (strategies 1–4 all start from a “variable of bounded type”),
rather than “compile-time-evaluated code.” They are the automatic and manual sides of the same
mechanism as the explicit measures in §6.9.

> **Measure exploration is exploration, not inference.** Exploration only enumerates templates
> (linear rank, violation count, bounded patterns, multiplicative scaling); it does not guarantee
> that a solution exists—general measure inference is undecidable (it reduces to the halting
> problem). Cases outside the templates must therefore be explicitly supplied by the programmer
> (§6.9), or compilation fails.

#### 6.2 Strategy 1: Automatic Synthesis of Linear Rank Functions

When variables have linear bound annotations, the producer enumerates candidate linear measures and
produces candidate certificates for the decreasingness obligations, which `Kernel::check` validates.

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
bounded type annotation. This includes `i += const`, `i -= const`, and interval-shrinking binary
searches:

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

> ⚠️ **Current status: experimental strategy; whether to include it will be decided in Phase 3 based
> on practical feasibility.** This strategy works for adjacent-swap operations (bubble sort,
> insertion sort), but cannot automatically prove non-adjacent operations (quick sort partition,
> heap-sort sift-down). See the coverage boundary below. If Phase 3 validation proves infeasible,
> this strategy will be removed or deferred to future work.

Core insight: **the specifications users write are the material for compiler reasoning.** The
compiler needs no built-in definition of “what sorting means”—it reads the definition of `Sorted`
and automatically extracts a measure from it.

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

| Algorithm      | Operation Pattern | Provable by Strategy 2? | Reason                                                  |
| -------------- | ----------------- | :---------------------: | ------------------------------------------------------- |
| Bubble sort    | Adjacent swap     |           ✅            | violation_count strictly decreases on each swap         |
| Insertion sort | Adjacent move     |           ✅            | Each shift eliminates one violating pair                |
| Selection sort | Non-adjacent swap |           ❌            | A single swap may increase violation_count              |
| Quick sort     | Partition         |           ❌            | Non-adjacent swap; monotonic decrease is not guaranteed |
| Heap sort      | sift-down         |           ❌            | Tree-shaped operation; violation_count is not monotonic |

**Complementary strategy**: for quick sort, the shrinking `low < high` interval can be covered by
Strategy 1 (linear rank functions)—the outer partition recursion halves the interval each time.
Strategies 1 and 2 provide complementary coverage, and most practical algorithms can be proved by
one or the other. Generalizing Strategy 2 (non-adjacent operations, tree-shaped operations) remains
an open problem.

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

For `v += const` (a positive constant) with an upper-bounded type annotation on the variable, the
measure `upper_bound - v` decreases by `const` each time and has lower bound 0. This is a degenerate
case of Strategy 1, and the compiler handles it first as a fast path.

#### 6.5 Strategy 4: Multiplicative Scaling Measure Template

For `v *= const` (const > 1) with upper and lower bound annotations on the variable, the compiler
includes the logarithmic measure template `ceil(log_const(upper/v))`, which decreases by 1 each time
the value is multiplied by const.

```yaoxiang
mut i: Positive(i) = 1
while i < n {
    # 编译器自动推导：度量 ceil(log₂(n/i))，每次乘 2 度量减 1
    i *= 2
}
```

#### 6.6 Separation of Termination and Correctness

Termination proofs and correctness proofs are independent:

- **Termination**: the four strategies above automatically prove that a loop exits in finitely many
  steps; if exploration fails, the programmer supplies a measure in the type position (§6.9)
- **Correctness**: whether the loop body advances toward the target type is checked by the
  compile-time proof pipeline through verification conditions

If both pass, compilation succeeds. If termination is proved but correctness fails → compile error +
counterexample. If correctness is proved but termination cannot be proved → compile error
identifying the variable or operation that could not be analyzed. If both fail → compile error
reporting both failure reasons separately.

#### 6.7 Termination Checking for Recursive Functions

For recursive functions with refined signatures, the compiler checks parameter decrease at every
recursive call site:

```yaoxiang
gcd: (a: Int, b: NonNegative(b)) -> Int = {
    if b == 0 { return a }
    return gcd(b, a % b)  // 编译器探索：(b, a % b) 的适定序测度递减 → 终止
}
```

Parameter decrease is the strongest automatic path (structural recursion). If exploration fails, the
programmer explicitly supplies a measure in the type position (§6.9).

#### 6.8 Hard Boundary

When `i = f(i)` and `f` is non-invertible, non-closure-preserving, and preserves no monotonicity,
automatic termination proof is mathematically impossible. Compilation fails:

> This loop cannot be automatically proved to terminate. The loop variable depends on the
> unanalyzable function `f`. Use an iteration pattern that the compiler can analyze, or bind a name
> to this loop and provide a measure in the type position (§6.9).

Failure of static proof is an expected capability boundary. No code that cannot be statically proved
safe may pass compilation. Even when an explicit measure is supplied, a certificate validated by
`Kernel::check` must be provided for both decrease and well-foundedness—an incorrect measure is
rejected by a counterexample; a human can fail to prove something, but cannot prove something false.

#### 6.9 Explicit Measures: `Terminates`

When automatic exploration cannot find a measure, the programmer writes the measure in the **type
position**—using exactly the same mechanism as `Positive(b)` and `IsMax(T, arr, result)` (predicate
application), with no new syntax:

```yaoxiang
// 测度：普通函数，可单测、可复用、不参与运行时
gcd_measure: (a: Int, b: Int) -> Int = { b }

// 终止分量长在函数自己的类型位
gcd: Terminates((a: Int, b: Int) -> Int, gcd_measure) = {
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

The rationale for the loop case is that `Terminates(m)` refines the value type of the loop body’s
tail expression, and the binding name `acc` provides the anchor—the loop can therefore be referred
to, eliminating the “an anonymous construct has no referent” corner case.

> **The tail must provide a value**: the value of a loop = the value of the loop body block (§2.9),
> and the value of a block = its tail expression. If the tail is an assignment statement (such as
> `{ i = i + 1 }`), the block value is `Void`, and `return acc` would be returning `Void` from
> `-> Int`, which is ill-typed. The example therefore explicitly writes `i` as the tail. This does
> not change the semantics of the measure—the measure `n - i` is a **state expression**, independent
> of the loop’s value type.

**`Terminates` is a built-in predicate**, belonging to the core primitives alongside `Int` and
`Never`. It is the only predicate for which the **compiler writes the function body**—its assertion
(“the measure at every recursive call site/loop back-edge strictly decreases”) is embedded in the
computational structure, and user-written predicates cannot refer to function or loop bodies, so it
cannot be expressed using the predicate-definition syntax described in the “Syntax” section. The
built-in surface is thus limited to this single name.

**Arity**. `Terminates(FnType, m)` and `Terminates(m)` are the two arities of the same predicate,
not two separate constructs:

| Shape                   | Anchor                        | Use                                                           |
| ----------------------- | ----------------------------- | ------------------------------------------------------------- |
| `Terminates(m)`         | Name of the enclosing binding | Self-recursive functions and loops—the default shape          |
| `Terminates(FnType, m)` | Explicit function type        | Cases such as mutual recursion where the anchor is not unique |

The two are essentially the same: a termination obligation always belongs to “the computation
annotated in the type position where the refinement occurs.”

**The measure does not constrain the return type.** The measure may be an expression of any type (it
is not required to be a natural number); “strict decrease” is determined by the well-founded order
available on that type. Whether the measure is well-founded (for example, whether a returned `Int`
is `>= 0`) is an **independent obligation**, just like the decrease obligation; the producer
produces candidate certificates for both and hands them to `Kernel::check` for validation. If
neither can be derived, the diagnostic **does not reject directly**; instead, it suggests checking
the direction (whether the measure’s lower bound holds and whether recursive arguments actually move
in that direction).

**Relationship to automatic exploration**: an explicit measure is input after producer exploration
fails and does not open a separate pipeline. Once a measure is supplied, the producer still produces
candidate certificates and hands them to the same `Kernel::check` to validate decrease and
well-foundedness; if they do not hold, compilation fails with a counterexample.

The implementation mechanisms for obligation generation, the decision pipeline, diagnostic
directions, and shared measures for mutual recursion (SCC) are described in
[RFC-027a: Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md).

### 8. Certificate Producers: SMT / Tactics / Proof Search Are All Untrusted

SMT solvers, tactic scripts, and proof-search processes all have the same role in this design:
**certificate producers**. They are untrusted: the compiler does not treat their return values as
proofs, only as hints for “finding a candidate certificate.” The only trusted component is
`Kernel::check(Γ, proof, proposition, signature)` (§4).

#### 8.1 Trust Model

- **The kernel is the validator**: `check` replays the `steps` of a `proof` according to
  `signature.rules` (§4.2) and verifies that each `GammaVar` matches an entry in Γ. It does not call
  solvers, parse `unsat`, or read producer logs.
- **The producer is the searcher**: given Γ, `proposition`, and `signature`, the producer makes a
  best effort to deliver a core proof term or `Certificate`. Whatever it returns or says does not
  constitute `Proved`.
- **`Unsat ⇒ Proved` is forbidden**: `unsat` says at most that “no counterexample was found under
  the producer’s own translation and theory.” It is not a proof and does not guarantee that `proof`
  has any `steps`. Mapping `unsat` directly to `Proved` amounts to outsourcing the trust root to a
  solver, directly conflicting with the pure-function kernel in §4. **This RFC explicitly forbids
  that mapping**.
- **`sat` is also not sufficient for `Disproved`**: `sat + model` is merely a candidate
  counterexample supplied by the producer; it must become a falsification certificate decidable by
  `Kernel::check` (replayed under the signature’s falsification rules, or computed by a direct
  kernel rule showing that “the two sides differ after normalization,” see §12.1) before
  `Disproved(model)` can be returned; an unconfirmed model returns `Unproven`. Translation
  distortion (for example, fidelity problems with integer literals, issue #561) can cause `sat` to
  carry a spurious model; accepting it blindly would falsely reject valid programs.
- **`unknown` / timeout / exhausted budget ⇒ `Unproven`**: the diagnostic includes the unsolved
  proposition, reason, and suggestion for supplementary evidence (§12.3), and must not be downgraded
  to an internal compiler error (E8001).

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
the single requirement that they “deliver a replayable certificate.” SMT-LIB 2.6 remains the
translation target (an ISO standard natively supported by Z3 / CVC5 / MathSAT / Yices), with Z3 as
the default backend, CVC5 as an alternative, and switching at compile time—**SMT-LIB is an input
format for producers, not a trust boundary**. There is no “generic solver abstraction layer,” nor
any “generic producer abstraction layer”: the producer’s output contract is “deliver a core proof
term or `Certificate`.”

#### 8.3 From `unsat` to a Valid Certificate: Registration of Translation Rules

For `unsat` to become useful, the producer’s theory must first be folded into rules registered in
the `signature`. For example, the linear-arithmetic fragment registers a set of `linarith` rules in
the `manifest` of a `kind=Axiom` library in `libraries` (including their applicable sorts and
premise shapes); the SMT-LIB `unsat` result is expanded by a **proof-producing adapter** into a
sequence of `ProofStep`s for those rules and then handed to `check`. The adapter is itself an
untrusted producer: the steps it produces are still replayed one by one. The proof format (Alethe or
a custom step format) is an implementation-round decision; the kernel recognizes only rules
registered in the signature.

This requirement turns “trusting Z3’s `unsat`” into “trusting that the `linarith` rules are
registered in the signature and that the certificate is step-by-step checkable.” Translation bugs
are no longer left to the hope that “some other test will expose them”—if they produce missing steps
or use the wrong rules, `check` immediately returns `Unproven`. An `unsat` result from an
unregistered theory must never enter the `Proved` path.

Before the proof-producing adapter is implemented, a **conservative fallback** is permitted: the
arithmetic fragment uses direct kernel rules (structural equality, constant folding, βδι-reduction)
and entries from registered proof libraries; the producer’s `unsat` is attached to the candidate
proof only as a `ProducerHint`, and does not independently trigger `Proved`. Any missing certificate
yields `Unproven`; the fallback scope, duration, and user-visible diagnostics must be documented,
and behavior changes in category D require adjudication.

#### 8.4 Budgets (for Producers, Not the Kernel)

Budgets constrain producer search, not the correctness of `check`—`check` is deterministic replay,
and its step count is determined by the certificate length.

| Budget Dimension               | Default    | Description                                                                 |
| ------------------------------ | ---------- | --------------------------------------------------------------------------- |
| Search steps                   | 10,000     | Maximum solver/search steps for a producer; exceeding it returns `Unproven` |
| Time                           | 100ms      | Maximum search time per obligation                                          |
| Quantifier instantiation depth | 3          | Nested-quantifier depth translated by the producer                          |
| Certificate replay steps       | Hard limit | Maximum `steps.len()` for `check`; exceeding it ⇒ `Unproven`                |

Exceeding the budget returns `Unproven`, a compile error + predicate location + a one-line budget
summary (§12.3). There is no downgrade, no runtime check, and no silent pass. Dependent-type
pre-reduction (`factorial(5) → 120`, `append([1,2],[3]) → [1,2,3]`) is handled by direct kernel
rules and consumes no producer budget.

The producer search budget and the kernel replay-step limit are independent: the kernel
deterministically replays according to certificate length and does not scale with the producer
budget; exceeding the replay-step limit likewise returns `Unproven`.

#### 8.5 Relationship to the Three-Valued Result, Γ, and Erased `q` Readings

Constant-equality facts in `Γ` (§12) are Γ facts that producers may reference; `q` is an
erased/ownership reading (011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings
retires, while the `n: N` pin remains; `q=0` evidence is no longer an independent `EvidenceRef`
source. §3.5’s statement that “path conditions are background knowledge” is refined here to “path
conditions are the local Γ context of the `signature`, handed to `check` with the entry Γ”;
certificates do not carry a `context` field.

#### 8.6 wasm and Backend Differences

When Z3 is unavailable under wasm (SMT code is excluded by `cfg(not(target_arch = "wasm32"))`), the
producer has one fewer search path and falls back to `Unproven` (conservative, accepting less). This
is unrelated to “whether the signature matches”: under the same `signature`, native has one more
producer candidate and wasm has one fewer, while `Kernel::check` behaves exactly the same. The
existing native/wasm difference table (§Open Questions) is now interpreted in terms of “producer
availability,” not “decision precision.”

Programmers do not need to know that SMT exists. The mental model is: **the compiler accepts code if
it can validate a proof under the current signature; otherwise it reports `Unproven` and suggests
supplying evidence—if the automatic producer cannot find one, write a proof function (a first-class
form of explicit evidence) and let the kernel inspect it.**

#### 8.7 Acceptance Tests

R-22 has four groups of acceptance tests:

- **Adversarial tests**: forged Γ assumptions, forged `GammaVar`, forged `unsat`, spurious models,
  unregistered axioms, cross-signature reuse, unknown `space`, and proof functions with incorrect
  types;
- **Mutation testing**: removing one check (Γ membership, signature hash, final conclusion, or
  counterexample confirmation) must make the corresponding test fail;
- **Regression**: old accepted programs + corpus differential testing; category-D changes regenerate
  the baseline in the same commit;
- **Scope/diagnostics**: the three elements of `Unproven` (proposition/reason/location), a checkable
  `Disproved` counterexample, and a one-line budget summary.

Acceptance goals: zero false acceptances; permanently failing tests cover all the above entry
points; native and wasm produce the same result under the same signature.

### 9. Composition of Compile-Time Predicates

A compile-time predicate is a function that returns `Type`, and composition is implemented naturally
through function composition:

```yaoxiang
SortedNonEmpty: (T: Ord, arr: Array(T)) -> Type = {
    Sorted(T, arr) and NonEmpty(arr)
}
```

### 10. Code Examples

#### 9.1 Division Safety

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b

result = divide(10, 2)   # ✅ 编译器验证 Positive(2) = { 2 > 0 } → True
# result = divide(10, 0)  # ❌ 编译器验证 Positive(0) = { 0 > 0 } → False
```

#### 9.2 Array-Access Safety

```yaoxiang
InBounds: (idx: Int, arr: Array(T)) -> Type = { 0 <= idx and idx < arr.len }

get: (arr: Array(T), idx: InBounds(idx, arr)) -> T = arr.data[idx]

arr = Array(Int)(1, 2, 3)
x = get(arr, 1)   # ✅ 编译器验证 InBounds(1, arr) = { 0 <= 1 and 1 < 3 } → True
# y = get(arr, 5)  # ❌ 编译器验证 InBounds(5, arr) = { 0 <= 5 and 5 < 3 } → False
```

#### 9.3 Sorting Correctness

```yaoxiang
Sorted: (T: Ord, arr: Array(T)) -> Type = {
    forall i in 0..arr.len-1: arr[i] <= arr[i+1]
}

sort: (T: Ord) -> ((arr: Array(T))) -> (result: Sorted(T, result)) = {
    result = arr.clone()
    # ... 排序算法实现 ...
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

### 11. The `dispatch` Pipeline: Unified Compile-Time and Runtime Dispatch

`assert` and `Assert` are two sides of the same refinement-type primitive. The `dispatch` pipeline
automatically decides between compile-time proof and runtime checking according to **whether the
predicate’s free variables are accessible at compile time**:

| Criterion                                                                                      | Mode            | Behavior                                                                                                                                                                           |
| ---------------------------------------------------------------------------------------------- | --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| All free variables are known at compile time (generic parameters, compile-time constants)      | **CompileTime** | Enter the proof pipeline: producer delivers a candidate proof term/certificate → `Kernel::check` → Proved and erased / Disproved compile error / Unproven with evidence suggestion |
| Some free variables come from runtime (function parameters, external input, mutable variables) | **Runtime**     | Insert a runtime check and inject refinement facts into the flow-sensitive assumption set Γ; runtime Bool checks do not enter certificates                                         |

**Key point**: “cannot decide” and “disproved” are different outcomes. In CompileTime mode, Unknown
requires proof (there is no silent downgrade); in Runtime mode, the proposition has no truth value
at compile time—no matter how strong the prover is, it cannot write a universally true proof for
“the user may enter a negative number,” so a runtime check is the only sound choice. Runtime checks
are value-layer behavior, do not enter certificates, and do not substitute for kernel proofs.

### 12. Flow-Sensitive Assumption Set Γ: Strongest Postcondition Propagation

The compiler maintains a flow-sensitive assumption set Γ that tracks the propositions known to hold
at each control-flow point.

**SP (strongest postcondition) propagation**:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
y = x + 1           // Γ = {x > 0, y > 1}  ← SP 传播
```

**Kill set for mutable variables**: after a `mut` variable is reassigned, all assumptions involving
that variable are removed from Γ:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
mut x = x - 5       // Γ = {}  ← x > 0 被 kill
```

This is a hard soundness requirement—when a variable’s value changes, old assumptions are invalid.

**Branch confluence**: when IF/ELSE or match branches are merged, Γ takes the intersection of the
branch assumption sets. Only propositions that hold on every path are carried out of the branch.

**Equality bridge (Γ equality facts)**: constant-equality facts in Γ are background knowledge for
elaboration and type equality. In `if y == 42 { f(y)(y) }`, the guard branch records `y == 42` in Γ,
and the call is checked along the existing path for `f(42)`; the verification condition
`{y == 42} ⇒ {y ≡ 42}` follows the existing entailment decision procedure. `q` is an
erased/ownership reading (011c §5.6): the call-side `q=0` evidence obligation for ordinary bindings
retires, while the `n: N` pin remains; Γ facts are handed to the kernel with the entry Γ, and
certificates do not carry `context`.

#### 12.1 Definition of Equality (`defeq`)

This section was added by RFC-039: the equality bridge above provides Γ equality facts; `q` is
handled according to 011c §5.6. This section completes the definition of equality itself, where
`Unproven` applies to type equality, and the diagnostic shape.

Equality is the sole equivalence relation on types. It is given by exactly one rule: after each side
is normalized, they are **identical**.

- **Normalization** consists of three kinds of reduction: δ expansion of type aliases and
  definitions; β reduction of type families and dependent-type applications; and ι normalization of
  literal types—the identity of a literal type is determined only by its value, not by source
  spelling (`03` and `3` are the same type).
- **Identity** is fully structural: type constructors have the same name and arguments are
  individually identical. Equality does not read cache keys, rendered text, or perform any reasoning
  over refinement predicates.
- **Subtyping is an independent relation**: `A <: B` is determined by the subtyping rules; `A <: B`
  and `B <: A` both holding does not define equality. Bidirectional subtyping would mix covariance
  and interface/duck-typing rules into equivalence, contaminating the notions of “assignable” and
  “equivalent.”
- **Different predicates on `Refined` ⇒ `Unproven`**: when the base types are identical but the
  predicates differ, the compiler returns `Unproven`, not `Disproved`. Predicate equivalence belongs
  to the assumption-set Γ layer (the equality bridge above and the subsequent Γ equality rules);
  until that layer is implemented, the compiler can only say “cannot determine this.”

The failure modes of equality are consistent with the three-valued algebra in §4.1: both sides
normalize successfully and are identical ⇒ `Proved`; both sides normalize successfully but differ ⇒
`Disproved`; either side fails to normalize ⇒ `Unproven` (budget exhausted or capability boundary).
**Reduction failure does not produce `Disproved`**—inability to compute does not mean inequality.

Equality is a pure decision procedure: it **does not bind** type variables, accepts immediately on
success, and leaves no instantiation behind. Decision points (assignment, arguments, return
positions) use unification first; after unification fails, equality may be used instead, but any
partial bindings produced by the unification attempt must first be rolled back. Without rollback, an
attempt judged unequal can leave bindings behind and pollute subsequent inference.

#### 12.2 `Unproven` ≠ `False`: Where It Applies to Type Equality

The three-valued algebra in §4.1 applies to every obligation point, including type equality. This
section applies “`Unproven` ≠ `False`” at that layer.

- When an obligation point returns `Unproven`, the compiler **must** report a compile error and must
  not accept the code. The diagnostic must suggest supplementary evidence: in the refinement domain,
  write a proof function or reference a proof library entry (§4.3); in the equality domain, provide
  a normalizable form; changing the signature / adding a bridging axiom follows the three
  cross-signature paths in §4.1.
- `Unproven` and `Disproved` must be distinguishable: `Disproved` carries a counterexample (a
  concrete assignment or two unequal sides), while `Unproven` carries the unsolved proposition and
  its reason. Rendering `Unproven` as “does not hold” is an incorrect report.
- `Unproven` **must not** be downgraded to an internal compiler error (E8001). E8001 indicates only
  a consistency failure in the compiler itself; budget exhaustion and capability boundaries are
  boundaries of the compiler’s reasoning ability and belong to user-facing diagnostics (RFC-013
  “Message Quality Specification” §5).
- `Unproven` **must not** be silently accepted. When a decision point ends in failure, the user’s
  diagnostic may come only from an existing failure path; no second diagnostic is added, and
  inability to decide never causes acceptance.

#### 12.3 Diagnostic Shape

An `Unproven` diagnostic must carry three elements; it is incomplete without any one of them:

- **Unsolved proposition**: renderable proposition text (refinement constraint, the two sides of an
  equality, or a termination measure);
- **Reason**: capability boundary (outside the kernel’s inference rules), exhausted budget, or an
  unbound symbolic name—one of these;
- **Location**: source location. If a decision point truly has no location, use the default location
  and document the reason in an implementation comment.

Budget details are presented as a **one-line summary** (for example, “Budget: 10,000 steps, 10,000
steps used”). Full step counts, internal solver traces, and failure shapes go to the verbose channel
or logs, not the default output.

This section formally relaxes §4.1’s “`Unproven` → compile error + unsolved proposition +
budget-consumption report”: the substance is unchanged—the user must still distinguish “cannot
compute” from “does not hold”; only the presentation granularity of the “budget-consumption report”
is relaxed. The reason is that full step counts offer users no actionable value (users cannot use
them to modify the program), and they drift with implementation details; after limiting this to a
one-line summary, diagnostic stability and readability improve, while distinguishability is
guaranteed by the “reason” field.

The `Unproven` “suggestion for supplementary evidence” belongs in the **reason** field of the
diagnostic: a capability boundary explains what lies outside the current `signature.rules`; an
exhausted budget gets a one-line summary; an unbound symbolic name identifies the name for which
evidence must be supplied. See RFC-013’s draft code-table section (E4023 / E2031) for the division
of responsibility between general `Unproven` and refinement-specific codes.

### 13. Erasure Model: Proofs/Certificates Remain at Compile Time and Are Erased at Runtime

Four kinds of “erasure” must be distinguished, because they apply to different objects:

| Object                                                               | Compile Time                                                                                                            | Runtime                                                                                                  | Basis                 |
| -------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | --------------------- |
| `ProofTerm` / `Certificate` (proofs validated by `Kernel::check`)    | Retained: `Proved(checked)` enters the compile-time cache for incremental reuse and checking Σ construction obligations | Completely erased: no runtime code and no data slot                                                      | §4.1, §4.2            |
| `q=0` compile-time value parameters / `n: N` pins / Σ witness fields | Compile-time values/erased readings exist; Σ witnesses exist as evidence obligations (§14)                              | No slot is occupied, and `CreateStruct` contains only data fields; value-level `b.w` is rejected (E1114) | 011c §5.6, I4/I6, §14 |
| `TypeLevel` type-level terms / indices                               | Exist as type/index information                                                                                         | Completely erased; do not enter the runtime layout                                                       | 011c §5.7             |
| Bool checks inserted by dispatch in Runtime mode                     | Value-layer checks that form neither witnesses nor certificates                                                         | Retained: executed at the value layer                                                                    | §11                   |

**Proofs/certificates are compile-time objects.** After `check` succeeds, `Proved(checked)` lives
only at compile time: it pins the fact that “this obligation has been validated under
`signature.hash`,” and the cache key contains `signature_hash + proposition + proof`, so changing
the signature invalidates it (§4.1). The runtime neither needs nor may carry proofs—type-level
proofs have been erased, and `q=0` slots, `n: N` pins, TypeLevel terms, and Σ witnesses likewise
occupy no runtime layout (quantifier reading I4 “erasure completeness,” I6 “witness erasure ≠
runtime check”).

**Runtime checks are unrelated to proofs.** When §11 dispatches to Runtime mode, it inserts a
value-layer Bool check that checks runtime values; this check is value-layer behavior and does not
enter certificates. Retaining it does not violate “proof erasure at runtime”; the two act on
different objects and do not substitute for one another: witness erasure, proof erasure, and check
retention.

**Consistency with the unified term world**: propositions, proofs/certificates, `q=0` terms,
TypeLevel terms, and Σ witnesses are all compile-time terms in the same system; erasure is uniformly
defined by the single rule “compile-time terms do not enter the runtime layout,” with no separate
rules. See §14 for how Σ record fields become evidence obligations, how constructors produce proofs,
and how `b.w` is used at the type level. `Proved(checked)` is cached by
`signature_hash + proposition + proof`, and changing the signature invalidates it.

### 14. Dependent Record Σ: Evidence Fields, Construction, and Type-Level Use

A Σ dependent record is a **record type** in the unified term world: later fields may refer to the
names of earlier fields. The records in this section are one source of obligations for the §4 proof
kernel—the constructor must supply a proof/certificate validated by
`Kernel::check(Γ, proof, proposition, signature)` for every evidence field; proofs are retained at
compile time and erased at runtime according to §13.

This section gives the complete semantics: position rules (§14.1), construction and layout (§14.2),
generics (§14.3), cross-module export (§14.4), type-level use (§14.5), and immutability and
diagnostics (§14.6). Generics, cross-module use, and type-level use all receive their semantics
directly in this section and are not deferred to later documents.

#### 14.1 Field Position Rules: The `space` Template Criterion

Suppose the fields of record declaration `R` are, in source order, `f₀, f₁, …, fₙ₋₁`, and the type
of field `fᵢ` is `Tᵢ`. The decision has three steps: **first determine `space` (Data / Proof /
TypeLevel), then determine argument position (preceding / self / forward), and finally determine
field category**, without cross-field inference or guessing from field names:

**First step (the `space` template criterion—the sole criterion).** Normalize `Tᵢ` and take the
instantiated value of the `SortDecl.space` template (§4.1):

- `space = Proof` (`Tᵢ` reduces to a proposition / refinement type / `Assert` / `Terminates` / proof
  family result) ⇒ enter evidence classification;
- `space = Data` (`Tᵢ` is `Int`, `Array`, `Vec`, an ordinary record, or a **data type-family
  application**) ⇒ a **data field**, regardless of how many preceding fields it refers to;
- `space = TypeLevel` (type-level record/term, index) ⇒ a **compile-time field**, used at the type
  level and erased at runtime; it does not enter the evidence position rules;
- If `space` cannot be resolved ⇒ report an error at declaration time; the kernel and field
  classification read only the resolved three-valued result.

The `n` in `Array(Int, n)` refers to a preceding data field and changes the “data slot length”; it
does not generate proof. Classifying it as a witness would erase the buffer from the runtime
layout—the exact misclassification this section is intended to eliminate. `space` is computed from
the templates in `signature.sorts` / library manifests, and `Kernel::check` and field classification
read the same registration; `And(P,Q)`, `ExistsI`, and `Acc` follow the singleton-elimination
criterion in 011c §5.7.

**Second step (position criterion).** This applies only when `space = Proof` and `Tᵢ = P(a₀,…,aₖ)`,
and is divided into three cases according to the positions indicated by the arguments:

- If all arguments are **strictly preceding data fields** `fₕ (h < i)`, **compile-time constants**,
  **compile-time value parameters** (RFC-011 §4.1 / SPEC §4.3 q=0 parameters such as `Rows` and
  `Cols` in `Matrix`), or **type parameters**, ⇒ the third step classifies it as evidence. After
  instantiation, compile-time value parameters take concrete constant values and are counted as
  compile-time constants (verbatim consistent with SPEC §8.3.1); uninstantiated open terms are left
  for `Unproven` at the construction point (§14.3);
- If the arguments are **exactly `fᵢ` itself** (a self-referential refinement such as `v: Pos(v)`) ⇒
  the third step classifies it as a **data field (admission)**: the field is the variable carrying
  the value, and the `Refined` constraint checks only its own value rather than proving facts
  elsewhere;
- **Forward references** to later fields `fₕ (h > i)`, **references to another evidence field**, or
  **using `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed:
  `P(fᵢ, fₕ)`; pure self-reference `P(fᵢ)` is the admission case above) ⇒ reject at declaration
  time. A `P` whose kind is a data family is another category, determined at
  declaration/instantiation by §14.3.

**Third step (category criterion).** `space=Data` ⇒ data field; `space=Proof` + preceding arguments
(including compile-time value parameters / compile-time constants / type parameters) ⇒ evidence;
`space=Proof` + self-reference ⇒ data field (admission); `space=TypeLevel` ⇒ compile-time field
(type-level, erased).

| #   | Shape                                                                                                                                                                                                                                        | Decision                                                     | Quantity               | Runtime layout                                                                                                                    |
| --- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | ---------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` and all arguments are strictly preceding data fields / compile-time constants / compile-time value parameters / type parameters (positive example `w: Pos(v)`)                                                                 | **evidence / witness field**                                 | `Some(Quantity::Zero)` | No slot; excluded from `CreateStruct`; `base` is absent from the runtime layout                                                   |
| 2   | `space=Data`: ordinary value types (`n: Int`), data type-family applications (positive example `data: Array(Int, n)`), ordinary records                                                                                                      | **Data field**                                               | `None`                 | Occupies a data slot and is included in `CreateStruct`                                                                            |
| 3   | `space=Proof` but the arguments are exactly `fᵢ` itself (self-referential refinement `v: Pos(v)`)                                                                                                                                            | **Data field (admission)**                                   | `None`                 | Occupies a data slot; the `Refined` constraint is checked at the construction point under the existing obligations in §3.1 / §3.3 |
| 4   | `space=Proof` but **forward reference** to a later field `fₕ (h > i)`, **reference to another evidence field**, or **using `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed; pure self-reference is row 3) | **Illegal**: reject at declaration time; no silent downgrade | —                      | No field is produced                                                                                                              |
| 5   | `space=TypeLevel` (type-level record/term, index)                                                                                                                                                                                            | **Compile-time field (type-level)**                          | `Some(Quantity::Zero)` | No slot; excluded from `CreateStruct`; does not enter the evidence position rules                                                 |

The five rows do not overlap: row 2 means all ordinary value types / data families are data fields;
row 3 means a proposition family with **pure** self-reference is an admission data field; row 4
means a proposition family with an illegal position is always rejected at declaration time; row 5
means type-level/index fields are compile-time fields. **SelfMixed falls under row 4**: `P(fᵢ)` with
pure self-reference is the admission data field in row 3, while `P(fᵢ, fₕ)` mixes the field itself
with other fields as evidence arguments and is therefore rejected at declaration time; the two are
distinguished by whether the free-name set is exactly `{fᵢ}`. **There is no path in which a forward
reference is treated as a data field**—a forward reference neither occupies a data slot nor enters
`runtime_field_index`.

**A witness may depend only on strictly preceding data fields.** The arguments of an evidence field
`fᵢ: P(fₕ,…)` must not reference another evidence field, must not forward-reference a later field,
and must not use `fᵢ` itself as an evidence argument (pure self-reference is the admission case in
row 3, while mixing self with other fields is the SelfMixed declaration-time rejection in row 4);
the kind criterion for `P` is given by §14.3. This combination of “`space` template + strict
precedence + data fields only” ensures that when the construction point reaches `fᵢ`, all arguments
already have compile-time values, the proposition is closed, and it can be handed to `check`.

**Positive example (evidence) and negative example (data family):**

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }        // space=Proof

Box: Type = {                            // 正例：w 是 evidence
    v: Int,          // f0 数据字段
    w: Pos(v),       // f1 evidence：P=Pos 是 Proof, 实参 v 是严格前序数据字段 => q=0
    z: Int,          // f2 数据字段；运行期索引 = 1 (跳过 w)
}

Buf: Type = {                            // 反例：data 仍是数据字段
    n: Int,                 // f0 数据字段
    data: Array(Int, n),    // f1 数据字段：Array 是 Data 族, n 只决定长度, 不生成证明
                            // 运行期索引 = 1, 占槽、进 CreateStruct
}

Admission: Type = {                      // 自引用精化：数据字段, 不是 evidence
    v: Pos(v),              // Proof 族但实参是自身 => admission (表第 3 行)
}

// 编译期值参数作 evidence 实参 (RFC-011 §4.1 / SPEC §4.3、§8.3.1)
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    _assert_rows: Assert(Rows > 0),   // Rows 是编译期值参数 (q=0) => evidence
    data: Array(Array(T, Cols), Rows), // Array 是 Data 族 => 数据字段
}
```

`Rows` and `Cols` in `Matrix` are compile-time value parameters (taking concrete values after
instantiation), and `Assert(Rows > 0)` has `space=Proof` with a compile-time value parameter as its
argument, so `_assert_rows` is an evidence field; `data` refers to the same compile-time value
parameters, but `Array` has `space=Data` and therefore remains a data field. The criterion in B.2
for “compile-time value parameter” is thus clear: inspect whether it is referenced in a type
position (RFC-011 §4.1’s strength declaration), rather than guessing from the field name.

**`base` does not enter the runtime layout**: `w` in `w: Pos(v)` is the proof of `Pos(v)` and does
not carry an `Int` value. Its `Refined.base` (`Int`) is merely type information for kernel
equality/normalization and must never receive a runtime slot. `StructType.fields` uses
`Vec<StructFieldInfo>{ name, ty, quantity, is_mut, has_default }` as a separate representation:
`quantity == Some(Quantity::Zero)` denotes a witness, and `None` denotes a data field; here `None`
means “data field,” not “unresolved.”

**Evidence fields must not have default values (source-level rule).** An evidence field has no
runtime value to supply, and the construction view in §14.2 has no argument position for it;
therefore, the `field: Type = expression` form must not appear on an evidence field, and
`StructFieldInfo.has_default` is always `false` for a witness. Giving an evidence field a default
value (`w: Pos(v) = expr`) is rejected at declaration time (DefaultOnEvidence); it is not silently
treated as a data field with a default and does not enter constructor default filling. The
default-value rules for data fields (optional at construction / required when there is no default)
apply only to data fields; SPEC §3.1.1 and §8.3.1 use this rule as their basis.

At the representation layer, `ast::StructField.quantity`, `mono::StructFieldInfo.quantity`, and
`ir::TypeDeclField.quantity` all have the same type; `mono::quantity_is_witness` /
`StructFieldInfo::is_witness` / `is_witness_bearing` are the sole decision mechanisms;
`mono::runtime_field_index` is the **sole mapping point** from declaration order to runtime data
order (returning `None` for a witness). Before classification, the `space` query reads
`signature.sorts` / `LibraryRef.manifest`, not a second classification table.

#### 14.2 Constructors: Data-Only at the Source Level, with Evidence Synthesized Automatically at Compile Time

**There is only one source-level construction shape: `Box(v, z)` (data arguments, in declaration
order).** Evidence fields **do not occupy any constructor argument position**—there is neither a way
to “pass a witness as a value” nor an “evidence argument position”; `Box`’s arity counts only the
data fields `v` / `z`, not `w`. **Evidence does not come from constructor arguments; it comes from
proof obligations generated automatically at the construction point.** This yields three distinct
views:

| View                                                                              | Shape       | Arity                                                                         | Who produces the evidence                                                                                                                                                  |
| --------------------------------------------------------------------------------- | ----------- | ----------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source-level / compile-time construction view                                     | `Box(3, 5)` | **compile-time arity = runtime arity = number of data fields (2 here: v, z)** | The construction point automatically generates a `FieldObligation`; the producer delivers a candidate `Certificate` → `Kernel::check`                                      |
| Runtime construction view (`translator::synthesize_constructor` / `CreateStruct`) | `Box(3, 5)` | runtime arity = 2                                                             | None: `CreateStruct.operands` contains only the data-field local slots `v=3, z=5` (z’s runtime index = 1, skipping w), and `local_count` counts data fields; there is no w |

The automatic-synthesis path substitutes the compile-time values of strictly preceding data fields
into `P` to obtain a closed proposition; the producer (§8: direct kernel rules / `Γ` evidence /
proof library / SMT search) delivers a candidate proof/certificate, and
`Kernel::check(Γ, proof, proposition, signature)` validates it; `Proved(checked)` is retained at
compile time and erased at runtime according to §13.

**Default values serve data fields only.** Under the source-level rule in §14.1, evidence fields
must not have defaults: `bind_args_to_params` derives `optional` solely from the `has_default` of
**data fields**; witness fields enter neither `param_names` nor `optional`; default-value filling in
`translator::synthesize_constructor` and missing-field slicing in `ir_gen` follow the non-witness
field order and never generate a default expression or zero register for an evidence field. When
`Box(3, 5)` omits a data field, filling follows that data field’s default or zero value; omitting an
evidence field is not meaningful because it has no argument position that could be omitted.

**Explicit evidence is not a constructor argument; it is an independent declaration.** When the
automatic producer cannot deliver a valid certificate (`Unproven`), the programmer supplies explicit
evidence as described in §4.3—writing an **independent proof function** (whose return type equals
the proposition to be proved) or registering a named proof in a `proof library`, referenced as
`EvidenceRef::ExplicitProof` / `LibraryProof` by the `FieldObligation`; the construction expression
is not rewritten, no `Box(..., proof)` shape is introduced, and no default value is written for an
evidence field (§14.1’s DefaultOnEvidence is rejected at declaration time). **Passing one extra
evidence argument at the source level** (`Box(3, 5, evidence)`) is **not allowed**: under the six
argument-binding rules, the extra argument cannot be assigned to any data-parameter slot, producing
an E1010 / E1014-family argument error rather than being silently ignored.

A `FieldObligation` must represent both “no certificate has been produced yet” and “a validated
certificate exists,” so the original `evidence: EvidenceRef` (which could refer only to explicit
evidence and could not hold a producer-synthesized `Certificate`) is split into two slots:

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

The valid combinations of the two slots are: `(Some(ev), None)` = explicit evidence awaiting replay;
`(None, Some(cr))` = automatically synthesized and already validated; `(None, None)` = awaiting
producer search; `(Some, Some)` is illegal (one obligation must not consume two proofs). After
`check` succeeds, `certificate_ref` is written, while `evidence_ref` is retained as provenance.

A `FieldObligation` is generated in the refined walk in `checker/refinement.rs`; field binding
reuses `bind_args_to_params` (the six argument-binding rules), and classification reuses the sole
unit `judge_refined_obligation`. **No value is fabricated when proof fails**: supply explicit
evidence under §4.3 or return `Unproven` (E2031 / general E4023); there is no such thing as an
incorrectly written “witness value.”

A self-referential refinement field (`v: Pos(v)`) is a data field: its `Refined` constraint is
decided at the construction point under the existing call-site obligations (§3.1 / §3.3), is not an
evidence field, does not generate a `FieldObligation`, and does not change `runtime_field_index`.

#### 14.3 Generic Records: Proof-Family Parameter `P` (kind `T -> Proposition`)

The type is a “parameterized record + **proof-family parameter**.” The kind of `P` has the same
source as §14.1’s `space` template criterion: **the result sort must be `space=Proof`**, meaning
that `P` is a proof/type family (a family of propositions); the kind of a data family (data type
family) does not satisfy this. `T -> Proposition` is kind notation (`Proposition` is an alias for
the `SortSpace::Proof` sort in §4.1), and **it does not appear in the source-level type-name
position**: the following `yaoxiang` block uses the shape `P: (T: Type) -> Type` accepted by the
current parser; kind constraints are checked at declaration and instantiation and are not written
into parseable code blocks.

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

// 源级形态：P 是类型级函数参数；kind 约束 (结果 space=Proof) 在正文说明
Cell: (T: Type, P: (T: Type) -> Type) -> Type = {
    v: T,            // 数据字段
    w: P(v),         // evidence：P 是 Proof 族, 实参 v 是严格前序数据字段
}
```

- **Kind criterion** (body notation, not source-level syntax): in `P: T -> Proposition`,
  `Proposition` is an alias for the `SortSpace::Proof` sort (§4.1), equivalent to the application
  result of `P` having `space=Proof`. `Array: (T: Type, N: Int) -> Type` has `space=Data`, so
  passing it to `Cell` is a **kind mismatch rejected at declaration time** (the parameter
  declaration’s kind is `T -> Proposition`, so binding a data family is a type error, not a case
  where “`w` degenerates into a data field”; row 2 of §14.1 governs only fields that **directly
  name** a data type family). The multi-argument form `(T, U) -> Proposition` is analogous; all
  arguments, in declaration order, must fall on strictly preceding data fields.
- `P` and `T: Type` are both compile-time parameter positions (q=0, RFC-011 §4.1). When
  `Cell(Int, Pos)` is instantiated, `P` is bound to the concrete predicate `Pos` (`space=Proof`),
  `w`’s proposition becomes `Pos(v)`, and the position rules are verbatim identical to §14.1;
  `Cell(Int, Array)` is rejected at declaration/instantiation time for the kind mismatch.
- `P` is not a value parameter and occupies no runtime slot. When `P` is unbound (the generic is not
  instantiated), `w`’s result sort remains `Proof` (its kind is declared), but the proposition is an
  open term, and the **construction point returns `Unproven`** (not a declaration-time rejection),
  without silent acceptance or degradation into a data field. After instantiation, classification
  runs again under §14.1.
- Evidence classification for a generic record runs again under §14.1 **after instantiation**:
  `StructType`’s `quantity` remains `Some(Zero)` after `P` is substituted by `substitute`; the
  Struct arms of `mono::substitute` and `types::solver` propagate the field `quantity` and do not
  create a second classification mechanism.
- Export of the generic `Cell` carries `P`’s kind (the `T -> Proposition` notation) and the
  field-obligation template (§14.4) in `TypeDefPayload`; the correspondence between source-level
  `(T) -> Type` and kind notation is supplied by the declaration/instantiation criterion.

#### 14.4 Cross-Module Export: `TypeDefPayload` Carries Propositions/Evidence Slots

When a record containing evidence fields is used across modules, its propositions and evidence slots
must be exported with the type definition, so the importer does not “re-guess them by field name.”
The carrier is `frontend::module::TypeDefPayload`:

```text
TypeDefPayload {
    // …既有字段…
    type_params      : [TypeParam { name, kind }]        // 含 P: T -> Proposition（§14.3）
    field_obligations: [FieldObligation]                 // 见 §14.2；无 witness 的记录为 []
    evidence_slots   : [EvidenceSlot {
        field          : FieldId,
        quantity       : Quantity,                       // 恒为 Zero
        proposition    : Proposition,                    // 可含 FieldPath 前序引用
        evidence_ref   : Option<EvidenceRef>,            // 显式证据来源；自动合成时为 None
        certificate_ref: Option<CertificateRef>,         // 已验证证书引用；未验证时为 None
        signature_hash : ContentHash,                    // 随 §4.1 签名失效
    }]
    libraries        : [LibraryRef]                      // 命题/证据引用到的库，跨模块随导出携带
}
```

- Export surface: when `checker.rs` constructs `TypeDefPayload`, it fills one `EvidenceSlot` for
  every field whose `quantity == Some(Zero)`; `field_obligations` and `evidence_slots` have the same
  source and are not written separately.
- Import surface: after receiving an `EvidenceSlot`, the importer validates it using **its own
  current `LogicSignature`**—if `signature_hash` does not match, it follows the three
  cross-signature paths in §4.1 (translation term / bridging axiom / re-proving) and must not
  directly reuse the exporter’s `Proved`; any library referenced in `libraries` must appear in the
  importer’s `libraries` list, otherwise the result is `Unproven` with a prompt to register the
  library or write a bridge.
- Construction points in multiple files/modules reuse the same `judge_refined_obligation`;
  cross-module use does not introduce a second decision entry point (RFC-039’s prohibition on silent
  channels).

#### 14.5 Type-Level `b.w`: `ConstExpr::FieldPath` + Evidence Term

A witness field may **only be used at the type level** (`b.w` is user-writable type-level syntax, as
discussed at the end of this section); value-level reads are always rejected:

- **Term representation**: `ConstExpr::FieldPath { base: Box<ConstExpr>, field: FieldId }` is a
  field-path term in the unified term world. `b.w` in a type position resolves to
  `FieldPath(NamedVar("b"), "w")`; it denotes the **evidence term** (proof term) corresponding to
  `EvidenceSlot.evidence_ref`.
- **Evidence term**: `EvidenceTerm(FieldPath, EvidenceRef, signature_hash)` is one source of
  `Certificate`’s `EvidenceRef` (§4.2), corresponding to the explicit evidence or validated
  certificate in the two slots `FieldObligation.evidence_ref` / `certificate_ref` (§14.2). When
  `b.w` is used in another proposition (such as `Q(b.w)`), the producer uses `EvidenceTerm` as a
  candidate-certificate premise, and `Kernel::check` replays it under the signature; it is not
  reused if `signature_hash` differs.
- **Type-level uses**: `FieldPath` may appear in predicate arguments, type-constructor argument
  positions, evidence-term premises of another proposition, and
  `TypeDefPayload.evidence_slots[i].proposition` (indexed by slot). Note that a `FieldPath` pointing
  to a witness is a **proof-term premise** and falls outside data-field arguments—the constraint in
  §14.1 that “evidence-field arguments consume only strictly preceding data fields” governs the data
  arguments of `P`; it does not prohibit using a preceding evidence field’s proof term as a premise
  of a new proposition (the latter is handed to `check` for replay through `EvidenceTerm`). `b.w`
  does not produce a runtime value and does not occupy a data slot.
- **Value-level rejection**: when `b.w` appears in a value expression (the `Struct` arm of
  `FieldAccess` and the `TypeRef→Struct` arm), report **E1114** (`witness_field_not_readable`).
  `FieldPath` is not a value term, and neither the `Evaluator` nor IR generation materializes a
  value for it.

The exhaustive `match` on `ConstExpr` (including `const_eval::substitute`, `free_names`, `Display`,
`translate::` families, `proof_execution`, `fold_proof_call_arg`, etc.) must handle `FieldPath`; an
item-language evaluator that does not support it returns `Unproven` when it encounters `FieldPath`,
rather than silently treating it as `NamedVar`.

```text
// 设计示意：b.w 在类型位置解析为 FieldPath + evidence term
// 类型级使用：把 b.w 当证据前提
useWitness: (b: Box) -> Type = { Proved(b.w) }   // b.w 解析为 FieldPath + evidence term
// 值级 b.w => E1114
```

#### 14.6 Immutability, Erasure, and Diagnostic Codes

- **5A is wholly immutable**: a record containing any evidence field is wholly immutable—its data
  fields must not be declared `mut`, assigned, borrowed with `&mut`, or used as the receiver of a
  write method (including automatic `WriteBorrow`). Otherwise, a witness proposition might become
  invalid after a field is rewritten, and there is currently no runtime check / revalidation;
  violations report **E1115** (`witness_record_immutable`). Finer-grained linearity/uniqueness
  design is deferred to a separate proposal.
- **Erasure**: an evidence field’s `quantity=Zero` ⇒ it occupies no runtime slot; `CreateStruct` /
  `GetField` / `SetField` / `resolve_field_index` recognize only the data order from
  `runtime_field_index`; a `Proved(checked)` certificate is retained at compile time and erased at
  runtime according to §13; Runtime-mode Bool checks are unrelated to witnesses.
- **Diagnostic-code responsibilities** (each code handles one aspect; no borrowing codes and no
  silent handling):

| Code      | Trigger                                                                                                                                | Meaning                                                                      |
| --------- | -------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| **E4018** | An evidence proposition at a construction point is disproved (a counterexample confirmed by `check` / a direct kernel decision)        | Refinement-predicate violation, with counterexample                          |
| **E2031** | An evidence proposition at a construction point is `Unproven` (refinement channel, with the three slots `assigned`/`var`/`constraint`) | The refinement constraint cannot be proved; suggest explicit evidence (§4.3) |
| **E1114** | Value-level read of witness field `b.w`                                                                                                | Witness fields cannot be read at the value level                             |
| **E1115** | `mut` / field assignment / `&mut` / write receiver on a witness-bearing record                                                         | The record is wholly immutable                                               |
| **E4023** | General `Unproven` outside the refinement channel (for example, an unsupported `FieldPath` evaluator)                                  | General proof failure, with proposition/reason/location (§12.3)              |

`ProofFunctionRequired` still uses E4020; the division of responsibility between general `Unproven`
and E2031 remains unchanged (§12.3, RFC-013). The **declaration-time rejection list** (aligned item
by item with row 4 of §14.1 and the kind criterion in §14.3, four categories in total) is:

| #   | Rejected shape                                                                                         | Description                                                                                                     |
| --- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------- |
| 1   | `space=Proof` but **forward reference** to a later field `fₕ (h > i)`                                  | Illegal position                                                                                                |
| 2   | **Reference to another evidence field** as an argument                                                 | Illegal position                                                                                                |
| 3   | **Use `fᵢ` itself as an evidence argument while mixing it with other fields** (SelfMixed: `P(fᵢ, fₕ)`) | Illegal position; pure self-reference `P(fᵢ)` is the admission data field in row 3 of §14.1 and is not rejected |
| 4   | The **kind of `P` is a data family** (§14.3)                                                           | Kind mismatch; a type error at declaration/instantiation                                                        |

**In addition, giving an evidence field a default value** (`w: Pos(v) = expr`, DefaultOnEvidence,
§14.1 source-level rule / §14.2 construction rule) is also rejected at declaration time—it has no
runtime value to supply and is not silently treated as a data field. Items (1)–(3) above are the
illegal-position forms in row 4 of §14.1 (item 3 is SelfMixed), and item (4) is the kind mismatch in
§14.3; together they form the four declaration-time rejection categories. Default values are an
independent field-declaration check and are not merged with the four categories.

All of these forms are rejected directly at declaration and do not proceed to construction or
silently degrade into data fields. Data type-family applications with `space=Data` (including
`Array(Int, n)`) and pure self-referential refinements with `space=Proof` (`v: Pos(v)`, admission)
are valid data fields. **An uninstantiated generic is not a declaration-time rejection**: under
§14.3, when `P` is unbound, `w`’s result sort remains `Proof` and the proposition is an open term,
so the **construction point** returns `Unproven` (E2031 / E4023), without silent acceptance or
degradation into a data field. Assignment of declaration-time diagnostic codes (adding new
declaration-time codes or reusing E1001/E1114/E1092) is deferred to implementation round D2 for
adjudication; this section defines only the rejection list and semantics and does not reserve code
numbers.

## Detailed Design

### Syntax Changes

| Before (RFC-022)                                    | After (this RFC)                                                                                                                                                            |
| --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `//! requires: NonEmpty(n) = n > 0`                 | Compile-time predicate as the parameter type `(b: Positive(b))`                                                                                                             |
| `//! ensures: ExistsMax(result, arr)`               | Return type uses a return-value parameter `-> (result: IsMax(T, arr, result))`                                                                                              |
| `/*! invariant: ... !*/`                            | Compile-time predicate type annotations on variables—Floyd–Hoare invariants                                                                                                 |
| `//! decreases: n`                                  | The measure is written in the refinement-type position (`Terminates`); the compiler explores automatically first and requires an explicit measure only if exploration fails |
| Specifications are comments                         | Specifications are part of the type system                                                                                                                                  |
| No records evidence beyond `/*! invariant: ... !*/` | Dependent records Σ: evidence fields (quantity Zero / q=0) are distinguished from data-family fields by the `space` template; see §14                                       |

### Syntax

**Compile-time predicates introduce no new keywords.** `{}` is the proof space and is exactly
consistent with the existing type-definition syntax. A compile-time predicate is simply a function
that returns `Type`—`name: (params) -> Type = { assertions }`. It is used through a function
call—`Positive(b)`, `IsMax(T, arr, result)`.

```bnf
# 编译期谓词 = 返回 Type 的函数，{} 内为编译器验证的断言
# 使用现有函数/类型语法，无需新增 BNF 规则
predicate ::= identifier ':' params '->' 'Type' '=' '{' assertions '}'
```

**Predicate arguments must have compile-time constant forms**—literals, variables (bound by name),
type applications (recursively extracted), or **compile-time referable function references**
(function names). If an argument cannot be converted to a constant expression, report **E1092**; if
the number of arguments does not match the predicate declaration’s parameter count, report
**E1093**. Arguments are bound positionally to the parameter list, and predicate arity is determined
by the declaration—`Positive(x)` has one argument, `IsMax(T, arr, result)` has three, and
`Terminates(m)` and `Terminates(FnType, m)` have one and two arguments—refinement constraints are
**never silently discarded** (previously, an argument that could not be converted could make the
constraint disappear silently, allowing an invalid binding to pass).

**New syntactic concept: return-value parameter**—in `-> (name: Type)`, `name` is a return-value
parameter.

A return-value parameter is one of the syntactic concepts YaoXiang introduces on top of its existing
function syntax (record evidence fields reuse existing field syntax; see §14). Its semantics are:

- The value of `name` is supplied by a `return` statement.
- `name` exists only in the type signature and is referenced by postcondition predicates (such as
  `-> (result: IsMax(T, arr, result))`).
- `name` does not enter the function body’s scope and does not appear at the call site.
- Return-value parameters are **optional**—without a postcondition, the signature is exactly like an
  ordinary function (`-> Int`), with no additional burden.

The reason for introducing it is that a postcondition needs to refer to “the value the function is
about to return.” Without a return-value parameter, the compiler could only make the predicate refer
to the return value through a special rule (such as an implicit variable `$result` or `__retval__`).
A return-value parameter makes this reference explicit—it is just a parameter, except that its value
is supplied by `return` rather than by the caller.

**Proof functions** are not a new concept—they are simply YaoXiang functions whose return type is
the proposition being asserted. When the compiler returns `Unproven`, the programmer supplies a
proof function, and the type checker validates it in exactly the same way as validating the return
type of any function. No new syntax, keywords, or rules are needed.

> **The boundary between the two.** In the correctness domain (predicate `Unproven`), proof is
> supplied **in the body**: write a function whose return type is the proposition to be proved. In
> the termination domain (§6.9), the measure is supplied **in the type position**: write
> `Terminates(measure)` as the type of a binding or function signature. The former means “write a
> proof for a proposition that cannot be proved,” while the latter means “explicitly declare a
> measure that exploration cannot find”—the mechanism is the same (a refinement-type application),
> but the location differs. The termination domain does **not** require writing a `_proof` function.

### Type-System Impact

- **Type universe**: compile-time predicates reside at the Type₂ level—functions accepting values
  and returning `Type`, at the same level as type constructors
- **Interaction with generics**: compile-time predicates may have generic parameters, such as
  `NonEmpty: (T: Type) -> (arr: Array(T)) -> Type`
- **Interaction with ownership**: expressions in compile-time predicates obey ownership rules and
  may only be read, not written
- **Type inference**: compile-time predicate parameters participate in HM type inference
- **Dependent records Σ**: record fields are divided into data fields and evidence fields
  (`Quantity::Zero`) by §14’s `space` template + position rules; proof family parameter
  `P: T -> Proposition` and `TypeDefPayload.evidence_slots` provide the complete semantics for
  generics and cross-module use

### Runtime Representation

Compile-time predicates are handled at runtime **according to the dispatch result**:

- **CompileTime mode** (all free variables known at compile time): after
  `Kernel::check(Γ, proof, proposition, signature)` validates the proof, `Proved(checked)` is
  retained at compile time and completely erased at runtime. In
  `Positive: (x: Int) -> Type = { x > 0 }`, the runtime representation of the parameter
  `b: Positive(5)` is simply `Int`; the refinement condition `{ 5 > 0 }` has passed, and the
  proof/certificate does not enter the runtime layout. Σ evidence fields behave the same way under
  §14: `base` does not enter the layout, `CreateStruct` is data-only, and value-level `b.w` reports
  E1114.
- **Runtime mode** (some free variables come from runtime): retain a runtime check—execute a Bool
  check at the value layer and inject the refinement fact into the flow-sensitive assumption set Γ.
  See §11’s dispatch pipeline and §13’s erasure model.

Placing a compile-time predicate in a type position (such as `f(x: Positive(x))`) does not create a
wrapper type or allocate additional memory. If `x` comes from runtime input, however, a runtime Bool
check **is** inserted.

**Interaction constraint with `ref`**: compile-time predicates may refer only to immutable borrows
or values whose ownership has been transferred. A compile-time predicate that refers to a mutable
borrow cannot be guaranteed by the compiler to remain valid at runtime—the compiler cannot prove
that the validation result remains valid after the borrow ends—so such uses are rejected at compile
time.

### Compiler Changes

1. **Parser**: compile-time predicates and proof functions use standard function syntax and require
   no additional parsing rules
2. **Proof kernel**: `Kernel::check(Γ, proof, proposition, signature)` and `CheckVerdict`; replay
   the proof’s steps (core proof term or `Certificate`) according to `signature.rules`, verify that
   `GammaVar` matches an entry in Γ, and provide the sole exit for `Proved`
3. **Logic signatures and libraries**: `LogicSignature` (sorts / rules / axioms /
   `libraries: [LibraryRef]` / hash), with every `LibraryRef` carrying `kind/id/manifest/hash`; the
   signature hash covers all libraries; signatures are replaceable, and cross-signature use requires
   explicit translation or a bridging axiom
4. **Certificate producers** (untrusted): direct kernel rules, Γ equality facts, erased `q`
   readings, proof functions, SMT-LIB 2.6 translation (Z3 by default, CVC5 as an alternative),
   tactics, and proof search; all deliver only candidate proof terms / `Certificate`, and `unsat`
   does not directly produce `Proved` (§8)
5. **Verification-condition generation**: WP/SP calculi, loop invariants, and §14
   record-construction `FieldObligation`s (field position rules / `bind_args_to_params` /
   `judge_refined_obligation`) produce propositions and candidate proofs/certificates without
   deciding them itself
6. **Error reporting**: counterexamples (confirmed by `check`) + unsolved proposition + reason +
   suggestion for supplementary evidence + associated source location (§12.3)

### Backward Compatibility

- ✅ Code that does not use compile-time predicates remains completely unchanged
- ✅ Compile-time predicates have zero runtime overhead in CompileTime mode; Runtime mode retains
  only the necessary Bool checks
- ⚠️ RFC-022’s `//!` syntax is no longer supported—but 022 was never implemented, so there is no
  migration burden
- ⚠️ Record types gain §14’s evidence-field position rules: programs in which “a field name happens
  to be a predicate application and is silently treated as a data field” now receive compile-time
  witness classification (value-level read E1114, witness-bearing record immutable E1115). This is
  an externally visible behavior change and is registered as a semantic-correction category D/E
  change
- ⚠️ The kernel entry point becomes `Kernel::check(Γ, proof, proposition, signature)`: old
  three-argument call sites use a one-version compatibility layer; `Certificate.context` retires,
  and assumptions come only from Γ
- ⚠️ `space` expands to `Data/Proof/TypeLevel` + templates: programs using the former binary
  `SortSpace` for family registration must be reclassified; unknown space reports an error
- ⚠️ The call-side evidence obligation for `q=0` retires, while the `n: N` pin remains; the q view
  migrates according to 011c §5.6
- ✅ Existing accepted program behavior remains unchanged; category-D changes are registered
  individually, and baselines are regenerated and manually reviewed in the same commit

## Trade-offs

### Advantages

- **Complete realization of the Curry–Howard correspondence**: types are propositions, programs are
  proofs, `name: Proposition = Proof`; propositions and certificates inhabit the unified term world
- **Uniformity**: compile-time predicates and ordinary functions use exactly the same syntax, with
  no conceptual split
- **Transparent producers**: programmers need not know that SMT exists; the mental model is “supply
  explicit evidence → the kernel validates it under the signature”; backends are replaceable
- **Incremental adoption**: start with one compile-time predicate and gradually expand coverage
- **Minimal runtime overhead**: proofs/certificates and `q=0`/`n:N`/TypeLevel terms are retained at
  compile time and erased at runtime; Runtime mode retains only the necessary Bool checks

### Disadvantages

- **Compile time**: certificate producer search and kernel replay both increase compilation time,
  but producer budgets (§8.4) and certificate-step limits keep this under control
- **Limits of automatic proof**: when a producer cannot deliver a valid certificate, the kernel
  returns `Unproven` and suggests supplementary evidence. This is an inevitable consequence of the
  halting problem. The kernel honestly distinguishes “cannot compute” from “does not hold”
- **Learning curve**: writing effective compile-time predicates and proof functions and choosing
  logic signatures requires understanding the Curry–Howard correspondence and the basic intuition of
  “relative to a signature”
- **Implementation complexity**: unifying the compile-time proof pipeline requires careful design

### Risk Mitigation

- Hard limits on producer budgets (10,000 search steps / 100 ms / instantiation depth 3) and on
  certificate replay steps; exceeding a budget returns `Unproven` (§8.4)
- Dependent-type pre-reduction: deterministic value computation is handled first by direct kernel
  rules, and producers handle only the nondeterministic portion
- `Unproven` is not a dead end: supply explicit evidence (proof functions, proof library entries, a
  changed signature / bridging axiom, §4.3); in the termination domain, supply a measure in the type
  position (§6.9)—all are validated by `Kernel::check`
- Incremental validation: `Proved(checked)` is cached by
  `signature_hash + proposition + certificate`, and only modules whose signature changed or whose
  certificate became invalid are recomputed
- Clear error messages + counterexamples confirmed by `check` + unsolved proposition + reason +
  suggestion for supplementary evidence + a one-line budget summary (§12.3)

## Alternatives

| Alternative                                                        | Why It Was Not Chosen                                                                                                                                                                                                                              |
| ------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| RFC-022: `//!` comment-based specifications                        | Splits specifications from types, violating the Curry–Howard correspondence                                                                                                                                                                        |
| Separate specification files (such as CVL)                         | Separates specifications from code and increases maintenance cost                                                                                                                                                                                  |
| Runtime assertions only                                            | Cannot statically guarantee correctness                                                                                                                                                                                                            |
| External proof assistants (such as Coq)                            | Disconnect from the compiler and require a separate proof language and trust boundary. YaoXiang’s choice: proofs are YaoXiang code, and certificates are validated by `Kernel::check` under a replaceable signature, with no hard-coded trust root |
| **This proposal: compile-time predicates as first-class citizens** | ✅                                                                                                                                                                                                                                                 |

## Implementation Strategy

### Phase Division

| Phase       | Contents                                                                                                                                                                                                                                                            |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Phase 1** | `Kernel::check(Γ, proof, proposition, signature)` + `LogicSignature` + `ProofTerm`/`Certificate` + `CheckVerdict`; three-valued `space` and templates; direct kernel rules (structural equality, βδι-reduction, defeq)                                              |
| **Phase 2** | Manifests and hashes for axiom libraries / proof libraries; conversion of proof functions to core proof terms; a proof-producing adapter expands `unsat` into `ProofStep`s for registered rules; conservative fallback in Phase 1 makes SMT output a `ProducerHint` |
| **Phase 3** | Loop-invariant VC generation + termination checking (§6, §6.9) + dependent-record Σ field position rules, construction obligations, and type-level `FieldPath` use (§14) all use the same `check`                                                                   |
| **Phase 4** | Certificate caching by `signature_hash` + incremental validation + cross-module evidence slots in `TypeDefPayload` + cross-signature translation/bridging axioms + IDE support (§14.4)                                                                              |

### Dependencies

- RFC-010: Unified Type Syntax—compile-time predicates are based on `name: type = value`
- RFC-011: Generic Type System—compile-time predicates may have generic parameters
- RFC-009: Ownership Model—compile-time predicate expressions obey ownership rules
- RFC-011c: Complete Π/Σ Core—proof terms, three-valued `space`, erasure, and the kernel (draft)
- RFC-027a: Termination Measure—`Terminates` and explicit measures (draft/accepted)
- RFC-027c: L2 Relation Specification—State/Hoare/relation validation (draft)

## Open Questions

- [x] **Z3 availability for the wasm32 target**: Z3 is unavailable under wasm (all SMT code is
      excluded by `cfg(not(target_arch = "wasm32"))`). Scope and fallback direction: -
      `ownership.rs`’s `smt_cut` always returns `false` → back-edge traversal → **conservative
      rejection** (sound direction, merely less precision) - Termination-check Strategy 1 and
      predicate level 2b/3 are skipped entirely

  Differences between wasm and native:

  | Path                                           | native   | wasm       | Fallback Direction              |
  | ---------------------------------------------- | -------- | ---------- | ------------------------------- |
  | Explicit termination-measure decision          | Decided  | `Unjudged` | No E4022 report (fewer reports) |
  | Well-foundedness decision                      | Decided  | `Unjudged` | No E4022 report (fewer reports) |
  | SMT entailment level for refinement predicates | Executed | Skipped    | Falls back to `Unproven`        |

  All are **conservative** directions (fewer producer paths ⇒ fewer candidate certificates ⇒
  `Unproven`; `Kernel::check` itself is unchanged), and soundness is unaffected. Under the
  terminology of §8.6, the table above is interpreted in terms of “producer availability.” If
  identical precision is desired, see issue #376 for the options and costs (the conclusion is to
  prioritize a JS-side Z3 instance rather than linking Z3 into the main wasm build— the latter would
  require changing the emcc build system and increasing the artifact from 3 MB to ~20 MB).

- [x] **SMT solver choice**: Z3 by default (MIT license, the broadest verification support). CVC5 as
      an SMT-LIB-compatible alternative, switchable through a compiler flag. SMT-LIB 2.6 is the
      producer’s translation target—it serves only as a candidate-certificate input format, and the
      trust boundary lies in the signature and kernel; the sole exit for `Proved` remains
      `Kernel::check` (§8). No custom generic solver interface is implemented, and `unsat` is never
      treated as a decision result.
- [x] **Specific solver-budget figures**: producer search steps 10,000 / time 100ms / quantifier
      instantiation depth 3, plus a separate certificate replay-step limit (§8.4). These are fixed
      inside the compiler, with no knob. If actual use cases demonstrate that they are insufficient
      (and this is not merely “the user wrote it incorrectly”), they will be adjusted.
- [x] **Quantifier support scope**: the language does not restrict quantifier order. Compile-time
      predicates accept Type parameters—and Type includes function types—so higher-order quantifiers
      are a natural consequence of the type system and need no special syntax. The producer can
      handle first-order quantifiers (forall/exists, including interleaved nesting, limited by
      budget depth 3) and deliver candidate certificates; when it cannot deliver a valid certificate
      for a higher-order quantifier, the kernel returns `Unproven` and suggests explicit
      evidence—write a YaoXiang proof function whose return type equals the proposition (§4.3), and
      have `Kernel::check` validate it under the current signature. No external export, AI, or
      interactive proof mode is needed. Everything is YaoXiang code, and everything is verified by
      the proof kernel.
- [x] **Counterexample formatting**: source variable names are used directly as SMT variable names
      (with module prefixes to avoid collisions). The producer’s `sat + model` is a candidate
      counterexample and must be confirmed by `Kernel::check` before the proposition is rendered as
      false. Output format: variable name = concrete value + source location + predicate-definition
      location. No complex mapping layer is implemented.
- [x] ~~**Interaction between compile-time predicates and the `ref` smart pointer?**~~ → Decision:
      compile-time predicates may refer only to immutable borrows or values whose ownership has been
      transferred. Values under mutable borrow may not appear in compile-time predicates.
- [x] **Extending the `forall` predicate-violation-count measure to non-adjacent operations?** → Do
      not extend the template sequence. Non-structural recursion (gcd-like non-direct decrease,
      mutual recursion, merge partitioning) requires the programmer to supply an explicit measure in
      the type position (§6.9); the hard-safety philosophy remains unchanged (an incorrect measure
      is still rejected by a counterexample confirmed by `check`, so a human can fail to prove
      something but cannot prove something false).
- [x] **Combinatorial explosion in linear-rank-function enumeration**: the candidate-enumeration
      limit is three bounded variables. For ≤3, enumerate all linear combinations and deliver a
      candidate certificate for each to `Kernel::check`. For >3, attempt only single-variable
      measures (`v_i`, `u_i - v_i`); on failure, report a compile error prompting the programmer
      that “the loop has more than three bounded variables, so the automatic producer cannot
      synthesize a multivariable measure; please supply explicit evidence.” This is intended to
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
