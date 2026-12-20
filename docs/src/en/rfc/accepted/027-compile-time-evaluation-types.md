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

## Summary

This RFC proposes introducing **compile-time predicates** into YaoXiang as first-class citizens and
unifying all compile-time static verification into a single **proof pipeline**. A compile-time
predicate is not an add-on specification comment—it is simply a function. A function returning
`Type` can be used in a type position; the compiler calls it at compile time and checks the result.
Types are propositions, and compile-time evaluation is proof.

**Core argument**: the sole job of type checking at compile time is to construct and validate proof
terms. Type equalities, token conflicts, dependent type reduction, compile-time predicate
evaluation, and Hoare-logic implication are all different type checks within the same compile-time
proof pipeline. They share one pipeline and one proof kernel, `Kernel::check`. Proof terms and
propositions live in the same **unified term universe** (RFC-039). A **logic signature**,
`LogicSignature`, gives propositions their meaning. Proof terms are represented by core proof terms,
while external lemma and axiom libraries are encoded as **certificates**, `Certificate`. Relative to
a signature, both forms are validated only by the kernel according to the signature's rules. SMT
solvers, tactics, and proof search are **untrusted certificate producers**: they only find
certificates; `unsat` is not `Proved`. When the kernel returns `Unproven`, the programmer writes a
YaoXiang proof function as explicit evidence. It is a proof term, and the kernel validates it in
exactly the same way it validates any function return type. Everything is YaoXiang code, and
everything is verified by the proof kernel.

## Motivation

### Why Should RFC-022 Be Deprecated?

RFC-022 designed specifications as `//!` comments:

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

> "There are no `//!` comments. There is no separate specification language. Everything is inside
> the type system."

### Current Problems

- RFC-022's `//!` comments are external syntax independent of the type system.
- Specification types and ordinary types form two separate systems, causing conceptual redundancy.
- The split between validating in Debug builds and ignoring validation in Release builds undermines
  uniformity.
- SMT solvers are traditionally viewed as external tools or as a matter of "trusting Z3's `unsat`."
  YaoXiang instead treats them as untrusted certificate producers: they produce candidate
  certificates, which the proof kernel validates.
- Type checking, borrow checking, compile-time predicate checking, and macro expansion follow
  different paths.

### The Correct Mental Model

Type checking can be abstracted as a function:

```
Kernel::check(Γ, proof, proposition, signature) → Proved | Disproved(Model) | Unproven
```

All compile-time checks—simple type matching, borrow-conflict detection, and compile-time predicate
validation—are subtasks of this function. They share one proof pipeline and differ only in
proof-term complexity and construction strategy.

Every obligation carries the currently effective `LogicSignature`. When the kernel returns
`Unproven`, the programmer supplies explicit evidence: a proof function whose return type equals the
proposition to be proved serves as a certificate. The kernel validates it with the same
signature—this is the same operation as ordinary type checking. Signatures are replaceable:
replacing a signature replaces a set of inference rules, but neither the kernel nor the three-valued
result changes (§4.1).

## Proposal

### 1. `{}` Is the Proof Space: Types Are Assertions, Verification Is Type Checking

YaoXiang's `{}` is the compile-time proof space. Everything inside it is an assertion. The proof
kernel guarantees, according to the current `LogicSignature`, that every item has a verifiable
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
#          Parameter at the signature       Only assertions inside {}
#          The compiler validates x > 0 when it calls it at compile time

List: (T: Type) -> Type = { data: Array(T) }
#      ^^^^^^^^              ^^^^^^^^^^^^^^^
#      Parameters at the signature        The compiler validates type_of(T) == Type and type_of(data) == Array(T)
```

The pattern is always the same: `name: (params) -> Type = { assertions }`. The compiler does not
distinguish between "type assertions" and "value assertions"—both are evaluation targets in the
proof pipeline.

**A separate loop invariant is unnecessary. A type annotation on a variable is the Floyd–Hoare
invariant.**

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation refers to i—it tells the compiler that s's type depends on i
    mut i: UpTo(arr.len) = 0     # On initialization i=0; validate: 0 <= 0 <= arr.len → True
    while i < arr.len {
        s += arr[i]  # The invariant does not hold at this moment: s == sum(arr[0..i+1])
        i += 1       # Restored at the back edge: s == sum(arr[0..i]) holds again for the new i
    }
    return s  # s: SumUpTo(arr, arr.len) = sum(arr[0..arr.len])
}
```

The compiler generates one verification condition for every exit from the loop body—at the loop
head, the invariant and loop condition imply that after executing the loop body to that exit, the
invariant holds again. A producer produces a candidate certificate for this inductive step, and once
`Kernel::check` validates it, all iterations are covered automatically. There is no need for
`: decreases`, `: Invariant`, or a hand-written inductive proof—the inductive step is covered by
this single verification condition for the entire iteration, rather than being apportioned among
individual assignments in the loop body (§6).

### 2. Preconditions/Postconditions: Compile-Time Predicates on Parameter and Return Types

RFC-022's `//! requires`/`//! ensures` are abandoned. Compile-time predicates become type
annotations on parameters or return types.

**On the parameter side, this is a function call.** A compile-time predicate is a function returning
`Type`, and its use on the parameter side is a call to it—exactly like `factorial(5)`. The
return-value side introduces a new concept: the result parameter.

```yaoxiang
# Precondition: explicitly call the compile-time predicate in the parameter type
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b
#                       ^^^^^^^^^^  b is the current parameter name and is passed to Positive
#                       The compiler extracts the actual value at the call site, substitutes it for b, and validates Positive(actual)
#                       Example: divide(10, 2) → validate Positive(2) = { 2 > 0 } → True
#                       Example: divide(10, 0) → validate Positive(0) = { 0 > 0 } → False → compilation error

# Postcondition: result parameter + compile-time predicate
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = {
    forall j in 0..arr.len: result >= arr[j]
}

NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
#                                            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
#                                            result is the result parameter; its value is supplied by return
#                                            The compiler substitutes the returned value at the return point and validates the postcondition
    ...
}
```

The postcondition at a `return` requires evidence: a candidate value maintained in a loop must carry
an invariant annotation so that the compiler has an inductive hypothesis available. See the complete
`max` loop with its invariant in §6.

**Key rules**:

- **Parameter side**: `b: Positive(b)`—`b` is the current parameter name and is passed to
  `Positive`. This uses ordinary function-call syntax, with no implicit behavior.
- **Return side**: `-> (result: IsMax(T, arr, result))`—`result` is a result parameter whose value
  is supplied by a `return` statement. `result` exists only in the type signature and is referenced
  only by the predicate. It does not enter the function-body scope and does not appear at the call
  site.
- **The result parameter is optional**: when there is no postcondition, omit it, making the
  signature identical to that of an ordinary function (`-> Int`).
- **Uniformity**: parameter names and result parameters are the same
  concept—`parameter name: predicate call(actual)`—and differ only in whether the value is supplied
  by the caller or by `return`.

### 3. Path-Condition Propagation: Compile-Time Validation of Runtime Values

When a compile-time predicate is used in a binding position, its parameters are explicitly supplied
by the programmer. When a runtime value enters a refinement-type parameter, the producer collects
path conditions and produces a candidate certificate, which `Kernel::check` validates against the
current `LogicSignature`. The programmer need not implicitly pass proof; explicit evidence is a
first-class form of supplemental evidence (§4.3).

#### 3.1 Explicit Function Calls

When a compile-time predicate is used in a binding position, its parameters are explicitly supplied
by the programmer—this is simply a function call, with no implicit behavior.

`Positive: (x: Int) -> Type = { x > 0 }` is a compile-time predicate constructor. When it appears in
a binding position (a parameter declaration, variable declaration, or return type), the programmer
explicitly supplies an already-bound variable name:

```yaoxiang
b: Positive(b)
// b has already been declared as the current parameter; Positive(b) is a function call
// After normalization: b: { b > 0 }
```

The compiler need not fill in parameters implicitly—`b: Positive(b)` is a function call just like
`f(5)`. The parameter name `b` is bound, and its type annotation `Positive(b)` refers to `b` itself.
This is the standard dependent-type pattern, not an implicit expansion rule.

**Unification with RFC-010's `self`**: RFC-010 establishes that `self` is not a keyword, merely a
conventional parameter name ("writing `p`, `this`, or `x` has exactly the same effect").
`b: Positive(b)` uses the same mechanism—a parameter name can be referenced in a type annotation.
`self` appears in the position `self: Point`, while `b` appears in the position `b: Positive(b)`;
both type annotations refer to the parameter itself. The only difference is the complexity of the
type annotation—the mechanism is exactly the same. Once a name is bound, its type may depend on that
name.

Return types likewise use explicit function calls:

```yaoxiang
Sorted: (arr: Array(T)) -> Type = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }

sort: (arr: Array(T)) -> (result: Sorted(result)) = { ... }
//                        ^^^^^^^^^^^^^^^^^^^^^^^
//                        result is the result parameter; Sorted(result) is a function call
//                        The compiler substitutes the returned value for result at the return point and validates Sorted(returned value)
```

The same applies to local variable declarations:

```yaoxiang
let x: Positive(x) = 5
// x is bound to 5; Positive(5) → { 5 > 0 } → True → accepted

// let y: Positive(y) = 0
// y is bound to 0; Positive(0) → { 0 > 0 } → False → compilation error
```

#### 3.2 Path-Condition Collection

When a runtime value appears in a conditional branch, the compiler automatically collects path
conditions to form the **assumption set** for the current scope. These assumptions participate in
validation as background knowledge for compile-time Bool evaluation.

```yaoxiang
if y > 0 {
    // The compiler automatically obtains the assumption { y > 0 } in this branch
    let result = divide(x, y)
    // Verification condition: (y > 0) ⇒ (y > 0)
    // The proof pipeline determines that the implication holds → Proved
} else {
// Assumption in this branch: { !(y > 0) }
// To call divide(x, y), the verification condition is !(y > 0) ⇒ y > 0
    // The proof pipeline determines that it does not hold → Disproved
}
```

This is not a special pattern hard-coded into the compiler—it is the natural behavior of the
compile-time proof pipeline. Every type-checking call site sends the following to the pipeline:

```
{背景假设} ⇒ {验证目标}
```

The proof pipeline determines implication. `Proved` means acceptance, `Disproved` means a
compilation error with a counterexample, and `Unproven` means a compilation error with an unresolved
proposition. Background assumptions come from the path conditions at the current program point.

#### 3.3 Assumption Stack

While analyzing control flow, the compiler maintains an assumption set for each basic block:

- **if-guard**: `if y > 0` pushes `y > 0` into the true branch and pushes `!(y > 0)` into the false
  branch (if an `else` is present).
- **match pattern**: `if let Some(v) = opt` pushes `opt == Some(v)` into the branch.
- **Logical conjunction**: `if x > 0 and y < 10` pushes `x > 0` and `y < 10` into the branch.
- **Function precondition**: when calling `divide(a, b)`, the evidence that `b` satisfies `Positive`
  must come either from the current assumptions or from a refinement-type annotation on the actual
  argument itself (if `b` is annotated as `Positive`, its type carries `b > 0`).
- **Assignment**: when `let z = y` is executed, the refinement conditions already present on `y` are
  propagated to `z`.

All assumptions are materialized during elaboration into `Proof` variables in `Γ`, which are passed
to `Kernel::check` together with the entry `Γ`. Only when a producer needs SMT does it translate the
same `Γ` into SMT-LIB background assertions. Certificates do not carry assumptions.

#### 3.4 A Compilation Error Occurs Without Static Evidence

If the programmer directly writes:

```yaoxiang
divide_user_input: (x: Int, y: Int) -> Int = divide(x, y)
```

There is no `y > 0` assumption at the current program point, and the actual argument `y` has no
`Positive` type annotation. The verification condition is:

```
{} ⇒ { y > 0 }
```

The pipeline returns `Disproved` (the implication does not hold) → compilation error:

> Unable to prove that argument `b` satisfies `Positive` in the `divide` call. `y` comes from the
> function input and has no proven bound. Consider guarding the call with an if branch:
> `if y > 0 { divide(x, y) }`.

YaoXiang requires static evidence whenever a runtime value enters a refinement-type parameter. This
is the core of its hard-safety philosophy: code for which `Kernel::check` cannot validate a
certificate under the current signature must not compile.

**Obligation generation must be exhaustive.** The verification condition in the preceding example
arises from the fact that an actual argument enters a refinement parameter; it is independent of the
syntactic position of the call. `return divide(x, y)`, `divide(x, y) + 1`, and a `divide(x, y)`
nested in a condition or another call's actual argument all generate the same obligation. If an
obligation has more than one free variable consisting of runtime values, or has a shape beyond the
verification-condition generator's scope, the conclusion is `Unproven`—a compilation error with an
unresolved proposition (§12.3). The verification-condition generator has no escape hatch for
deferring an obligation: a shape it cannot handle must produce an error rather than be skipped.

#### 3.5 Relationship to the Unified Pipeline

Path-condition propagation is not an additional mechanism. It is a direct extension of the
compile-time proof pipeline into control-flow analysis:

| Stage                             | Responsibility                                                                                                                                              |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Path-condition collection         | During compiler control-flow analysis, annotate each basic block with an assumption set                                                                     |
| Verification-condition generation | When encountering a type constraint that requires validation, merge path conditions with actual-argument type information                                   |
| Proof-pipeline decision           | A certificate producer produces a candidate proof/certificate → `Kernel::check(Γ, proof, proposition, signature)` → three-valued result                     |
| Result                            | `Proved` → accepted; `Disproved` → compilation error + counterexample; `Unproven` → compilation error + unresolved proposition + supplemental-evidence hint |

There are no new components and no special rules. Path conditions are the local assumption set `Γ`
of a `LogicSignature`. They share the same pipeline and budget system as type equalities and borrow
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

`check` is a **pure function**: given the same `Γ`, proof, proposition, and signature, it always
returns the same result. It does not read solver state, the clock, or file paths. It does exactly
one thing—replay each inference step of `proof` according to the `rules` of `signature`, checking
the rule instance, premises, Γ membership relationships, and substitutions for legality, and
verifying that the final conclusion is exactly `proposition`. The kernel does not search, guess, or
complete proofs. A missing step, an incorrectly applied rule, or a mismatched conclusion must not
produce `Proved`.

- **Γ is the real type context**: variable bindings + `Proof` type assumptions. Path conditions are
  materialized into `Proof` variables in `Γ` during elaboration; assumptions come only from here.
- **Proof has two forms**: internal proofs use a core proof term (011c); `Certificate` encodes the
  steps of an external lemma or axiom library. Both forms use the same entry point and the same
  kernel; no second checker is introduced.
- **`Certificate` does not carry a `context` field**: certificates do not provide assumptions;
  `Assumption` refers only to variables in `Γ`.
- **The signature provides rules and libraries**: sorts/rules/axioms/libraries/hash all reside in
  `signature`; `check` recognizes only rules and axioms registered in the signature.

This is the same picture as RFC-039's **unified term universe**: type positions and value positions
share one set of compile-time terms. The proposition `Proposition`, the proof terms `ProofTerm` /
`Certificate`, and the signature's sorts/rules/axioms are all part of this unified term universe;
there is no separate proof language. Equality checking (§12.1) is a pure decision procedure, q=0
erasure readings follow 011c §5.6 (`n: N` pins the retained value, while the call-side evidence
obligation for ordinary bindings retires), and Σ witnesses (§13) are construction-point obligations.
All three converge on the same `check` rather than opening separate trust channels.

The three values of `CheckVerdict<Checked>` are consistent with §4.1: `Proved(checked)` carries a
proof/certificate validated by the kernel, `Disproved(model)` carries a counterexample confirmed by
the kernel, and `Unproven` carries an unresolved proposition and a reason. Only `Proved(checked)`
allows an obligation to pass; `checked` is the proof/certificate that may be cached and reused
incrementally at compile time.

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

#### 4.1 `CheckVerdict`: Three-Valued Algebra and Logic Signature

`check` returns three outcomes—an inevitable consequence of the halting problem and a natural
division of proof theory:

```text
CheckVerdict<C> = Proved(checked: C) | Disproved(model: Model) | Unproven(reason, subject)
```

- **`Proved(checked)`** → halts; the proof has been validated step by step against `signature`, and
  the conclusion equals `proposition`. The obligation passes; `checked` is the proof/certificate
  that may be cached at compile time (§13).
- **`Disproved(model)`** → halts; a counterexample `model` exists. Compilation error +
  counterexample + source location.
- **`Unproven(reason, subject)`** → within the current signature, evidence, and resource limits, the
  producer did not provide a verifiable proof/certificate. Compilation error + unresolved
  proposition + reason + **supplemental-evidence hint** (the diagnostic shape in §12.3).

**Public and implementation results**: the public type is `CheckVerdict<Checked>`, where `Checked`
is a `ProofTerm` or `Certificate` validated by the kernel. On the implementation side,
`ProofResult = Result<C, ProofFailure>` is a payload adaptation of the same result. `ProofFailure`
uniformly carries the failure side (Disproved, Unproven, and so on), so the diagnostic layer
recognizes only one failure algebra.

**Unproven ≠ False.** The kernel saying "this cannot be computed" is not equivalent to the
proposition being false. It merely means that, under the current `signature` and current evidence
set, there is no certificate that passes validation. This is honesty, not a defect.

The **logic signature**, `LogicSignature`, determines "what counts as a valid inference step." It is
replaceable data:

```text
LogicSignature {
    sorts        : Map<SortName, SortDecl>          // Categories of terms and propositions
    rules        : Map<RuleId, InferenceRule>       // Inference rules that the kernel can replay
    axioms       : Map<AxiomId, Proposition>        // Axioms accepted by this signature
    libraries    : [LibraryRef]                     // All axiom/proof libraries; see below
    hash         : ContentHash                     // Covers all entries in sorts/rules/axioms + libraries
}
LibraryRef {
    kind         : LibraryKind                     // Axiom | Proof
    id           : LibraryId                       // Namespace for entry IDs within the library
    manifest     : Manifest                        // Entry IDs + proposition/rule shapes + provenance
    hash         : ContentHash                     // Content hash of the manifest's canonical bytes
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

Each `SortDecl` in `sorts` has a `space` template, which is the **sole criterion for determining
whether an application of a type family is a proposition, data, or a type-level term**.
`space = Proof` means that inhabitants of the sort are proof terms (the results of propositions,
refinement types, or proof families); `Data` means that inhabitants are runtime data (`Int`,
`Array`, `Vec`, ordinary records); and `TypeLevel` means compile-time type-level terms that are
erased at runtime. `Pos` (refinement predicates such as `{ v > 0 }`), `Assert`, and `Terminates`,
along with `proof`/`type family` functions returning `space=Proof` types, have `space=Proof`. Data
type families such as `Array: (T: Type, N: Int) -> Type` have `space=Data`. The space of a record/Π
is computed by `Join` over the field/return types, and a type-family application is instantiated
from its template. `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and joining
`Data` with any template yields `Data`. The `space` is registered by a library manifest or predicate
declaration; it is never guessed from field names, actual-argument shapes, or syntax that "looks
like a predicate." The evidence classification in §14.1 reads only this field. `And(P,Q)` has space
`Proof` when P/Q have space `Proof`; `ExistsI` and `Acc` follow the singleton-elimination criterion
in 011c §5.7. If `space` cannot be resolved, elaboration reports an error, and the kernel accepts
only the resolved three values.

`libraries` is a **list**: one signature may simultaneously use multiple axiom libraries and
multiple proof libraries—for example, the built-in `linarith` axiom library + a user's `zfc-core`
axiom library + the `std-proofs` proof library + a project-private proof library. Each library
carries its own `kind`, `id`, `manifest`, and `hash`. Every entry in `axioms` belongs to a
`kind=Axiom` library in `libraries` according to its `LibraryId`, and proof-library entries belong
to a `kind=Proof` library according to their `LibraryId`. `signature.hash` covers
`sorts/rules/axioms` **and every entry in `libraries`**, not merely one of them. Adding or removing
any library or changing any byte of any manifest changes the signature and invalidates the cache
key, certificates, and all incremental reuse. Proof-term mode and `Certificate` mode share the same
signature-hash domain; a signature change invalidates the caches and certificates of both modes.

- `sorts`, `rules`, and `axioms` are the signature proper. Every entry in `axioms` must belong to an
  entry registered in the manifest of a `kind=Axiom` library in `libraries`; a certificate that
  references an axiom not registered by any library is rejected by `check`.
- Every `LibraryRef` in `libraries` has its own manifest and content hash. The manifest lists entry
  IDs, proposition/rule shapes, and provenance; `hash` is computed over the manifest's canonical
  bytes; and `kind` distinguishes axiom libraries from proof libraries. The signature `hash` covers
  `sorts/rules/axioms` and **all** `LibraryRef` entries, not two separate sets.
- Built-in libraries, such as `Int` linear arithmetic, `Array` length, and `Assert` bridging, are
  ordinary `LibraryRef` entries in `libraries` that happen to be distributed with the compiler. They
  sit alongside user and project libraries and are **not hard-coded trust roots in the kernel**.
  Trust comes from the fact that "this signature and its `libraries` list were adopted for this
  compilation," not from the name of a library or solver.

Signatures are replaceable, and replacement is data replacement rather than replacement of the
kernel:

| Signature                                          | sorts / rules values                                                   | Typical use                                           |
| -------------------------------------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------- |
| Classical arithmetic fragment                      | Linear-arithmetic sorts + no quantifier rules                          | `x > 0`, `0 <= idx < arr.len`                         |
| Classical first-order logic (with excluded middle) | Classical sequent rules + excluded-middle axiom                        | Classical implication, proof by contradiction         |
| Constructive logic                                 | Constructive rules, no excluded middle, no double-negation elimination | Extracting witnesses, avoiding nonconstructive proofs |
| ZFC fragment                                       | Set-theory sorts + registered choice/extensionality and other axioms   | Propositions requiring set-theoretic vocabulary       |

`Proved` is always **signature-relative**: the same proposition may be `Proved` under a classical
signature but `Unproven` under a constructive signature. A certificate carries `signature_hash`;
`check` first verifies that the hash matches and then replays the certificate. A mismatched hash
immediately yields `Unproven`, with no attempt at "roughly compatible" reuse.

**Cross-signature reasoning must be explicit.** Let `A`/`B` be two signatures, `P` a proposition in
`A`, and `certA` a certificate validated under `A`. To use the conclusion in `B`, there are exactly
three legal paths, each of which must leave a checkable trace:

1. **Translation term**: provide `translate: A.Proposition → B.Proposition` and a certificate for it
   validated under `B`; obtain `Q = translate(P)`, then prove `Q` under `B`.
2. **Bridging axiom**: register an explicit bridging axiom in a `kind=Axiom` library in
   `B.libraries` (for example, "the relevant rule of `A` has a corresponding interpretation on the
   relevant sort in `B`"). The certificate references `(LibraryId, AxiomId)`, and `B.hash` changes
   with the registration.
3. **Reproof**: construct a new certificate directly for `P` under `B`.

Implicit transfer of the form "`Proved` under `A` ⇒ `Proved` under `B`" is categorically forbidden,
as is reusing `certA` under a different signature hash. Cross-module export for Σ (§13) and the
cross-module form of q erasure readings follow the same three paths.

A hard budget limit is the engineering answer to the halting problem (the numerical values are in
§8.4). There is no knob—providing one amounts to asking the user "Do you think your program will
halt?", and neither the user nor the compiler knows. Exhausting the budget yields
`Unproven(reason=BudgetExceeded)`, not `Disproved`.

#### 4.2 `ProofTerm` / `Certificate`: Signature-Relative Proof Terms

A **certificate** encodes the proof steps of an external lemma or axiom library and has meaning only
relative to a `LogicSignature`. Internal proofs use core proof terms directly (011c). Both forms
enter the same kernel:

```text
Certificate {
    signature_hash : ContentHash            // Must equal signature.hash
    proposition    : Proposition           // Conclusion, a term in the unified term universe
    steps          : [ProofStep]           // Inference sequence according to signature.rules
    evidence_refs  : [EvidenceRef]         // References to explicit evidence
}
ProofStep {
    rule       : RuleId                   // Must match signature.rules
    premises   : [StepId | AxiomId | GammaVar | EvidenceId]
    conclusion : Proposition
    subst      : Substitution            // Term substitution, a term in the unified term universe
}
EvidenceRef = ExplicitProof(ProofTerm)     // Proof function / user-written explicit evidence; AstNodeId is for diagnostics only
            | LibraryAxiom(LibraryId, AxiomId)
            | LibraryProof(LibraryId, ProofId)
            | ProducerHint(bytes)          // Hint from SMT/tactics/proof search; not trusted directly
```

For each `ProofStep`, `check` performs four mechanical actions: ① `rule` exists in
`signature.rules`; ② `premises` refer to earlier steps, registered axioms, Γ variables, or explicit
evidence and are individually resolvable; `GammaVar` must match an entry Γ variable, and the
certificate does not supply assumptions; ③ `subst` is applied to the rule pattern and the result is
identical to `conclusion` (equality is decided purely according to §12.1); ④ the final step's
`conclusion` is identical to the conclusion of `proof`. If any of these does not hold, the result is
`Unproven`, with the failing step identified. A producer's `unsat` does not bypass any of these four
checks.

`ProducerHint` is only a hint. A producer may attach one to a candidate certificate—for example, an
SMT-LIB script, model, or tactic trace—but the kernel neither executes it nor treats it as a rule.
The hint serves only to explain "how to complete the candidate into checkable `steps`." If
completion fails, the result remains `Unproven`.

#### 4.3 After Unproven: Supply Explicit Evidence (Proof Functions Are First-Class)

When the kernel returns `Unproven`, the diagnostic must suggest **supplementing the evidence** and
distinguish "cannot be computed" from "does not hold" (see the diagnostic shape in §12.3). Legal
forms of supplemental evidence are treated as first-class citizens—they are proof terms in the
unified term universe:

- **Proof function**: a YaoXiang function whose return type equals the proposition to be proved.
  Elaboration converts it into a core proof term; `EvidenceRef::ExplicitProof(ProofTerm)` carries
  that term, and `AstNodeId` is used only for diagnostics. The kernel validates it using exactly the
  same mechanism it uses to validate `add(a, b): Int`. During the migration period, a Bool execution
  form is permitted, provided the signature registers the trust assumption and migration list; new
  code must return a proof term for the proposition.
- **axiom library entry**: an axiom registered in the signature, `EvidenceRef::LibraryAxiom`.
- **proof library entry**: a named proof that may be reused, unit-tested, and carry a manifest hash,
  `EvidenceRef::LibraryProof`.
- **Existing kernel certificate**: a certificate already validated as `Proved(checked)` under the
  same `signature_hash`, reused directly or as a premise.
- **Change signature / add axiom / write translation term**: follow the three cross-signature paths
  in §4.1, explicitly register the relevant information, and run `check` again.

```text
命题    = 类型（统一项世界里的 Proposition）
证明    = 程序（该类型的一个值，即 core proof term / Certificate 的 steps）
验证    = Kernel::check(Γ, proof, proposition, signature)
信任    = 该签名被本次编译采用 + 证明逐步可重放；不来自求解器
```

If an SMT/tactics/proof search candidate certificate cannot be completed into `steps`, the result
falls back to `Unproven`. The programmer supplies explicit evidence or directs the producer to use
another search path. No AI is needed, no export to Coq is needed, and no new concepts are needed.

```yaoxiang
# Proposition: a refinement property the compiler cannot prove automatically
FirstIsMin: (T: Ord, arr: Sorted(T)) -> Type = {
    forall i in 0..arr.len: arr[0] <= arr[i]
}

# Explicit evidence: the programmer writes a function whose return type is the proposition above
# The kernel validates it—exactly as it validates add(a,b): Int
first_is_min: (T: Ord, arr: Sorted(T)) -> FirstIsMin(T, arr) = {
    ...
}
```

**A property that cannot be proved automatically at compile time → the programmer supplies explicit
evidence (a first-class proof term) → the kernel validates it according to the signature.** The
entire process is a smooth gradient—the producer finds easy certificates for you, leaving the
difficult reasoning to you.

#### 4.4 Layered Dependencies Within the Pipeline

The producers above share the same `Kernel::check` interface, but there is an orchestration order.
Type equalities are prerequisites for all subsequent analyses; ownership/token checks depend on type
information; and refinement-predicate validation depends on the results of the first two layers. The
compiler orchestrates by layer, and an expression whose lower layer fails does not proceed to an
upper layer, avoiding wasted search budget on programs with type errors. **Every layer's conclusion
must still be validated by `check`; the layer order merely determines which candidate certificate is
requested from the producer first.**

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

### 5. Unification of the Three Function Layers

| Layer                  | Execution time | Input      | Output | Example                                        |
| ---------------------- | -------------- | ---------- | ------ | ---------------------------------------------- |
| Value-level function   | Runtime        | Value      | Value  | `add: (a: Int, b: Int) -> Int = a + b`         |
| Type constructor       | Compile time   | Type/value | `Type` | `List: (T: Type) -> Type = { data: Array(T) }` |
| Compile-time predicate | Compile time   | Value      | `Type` | `Positive: (x: Int) -> Type = { x > 0 }`       |

All use the same `name: type = value` syntax. Compile-time predicates and type constructors use the
same compile-time proof pipeline—`{}` is the proof space.

### 6. Loops: Floyd–Hoare Verification-Condition Generation

Loops do not need separate `: Invariant(...)` or `: decreases(...)` annotations. Compile-time
predicate type annotations on variables define Floyd–Hoare-style assertions. The compiler generates
verification conditions from the type annotations, and the proof pipeline decides them.

The core mechanism: a loop invariant `Inv` is the conjunction of the refinement constraints at the
loop head that are **affected by the loop body**. Let `W` be the set of variables assigned in the
loop body. `Inv` includes the refinement constraint of every variable that is still in scope at the
loop head and whose own free variables either belong to `W` or intersect `W`; constraints on all
other variables are unaffected by the loop and remain usable as usual. The compiler generates one
verification condition for each exit from the loop body:

| Exit                                                         | Verification condition                              | Meaning                                                       |
| ------------------------------------------------------------ | --------------------------------------------------- | ------------------------------------------------------------- |
| Back edge (loop body ends normally or `continue`)            | `Inv ∧ cond ⇒ wp(path reaching the back edge, Inv)` | Inductive step: the invariant holds again after one iteration |
| `break` (refined variables remain observable after the loop) | `Inv ∧ cond ⇒ wp(path reaching break, Inv)`         | The invariant holds on early exit                             |

`wp(s, Q)` is the weakest precondition of statement `s`. The assumption set after normal loop
termination is `Inv ∧ ¬cond`; a `return` exits the function, and the obligation at the return site
is decided using the local assumption set at the `return` program point.

**`Inv` is not an assumption inside the loop body.** An invariant may temporarily fail between two
assignments—this is what makes multi-variable invariants verifiable. After `s += arr[i]` but before
`i += 1`, `s == sum(arr[0..i])` does not hold for the old `i`. At each program point inside the loop
body, the assumption set contains only path conditions established during the current iteration,
assignment facts, and constraints unaffected by the loop. Obligations for call arguments, return
values, and similar obligations inside the loop body are decided using this local assumption set.

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # The annotation refers to i; on initialization i=0; validate: 0 == sum(arr[0..0]) → True
    mut i: UpTo(arr.len) = 0     # Validate: 0 <= 0 <= arr.len → True
    while i < arr.len {
        # The loop body assigns s and i; Inv = { s == sum(arr[0..i]), 0 <= i <= arr.len }.
        # Back-edge verification condition (one condition for the entire body):
        #   Inv ∧ i < arr.len ⇒ s + arr[i] == sum(arr[0..i+1]) ∧ 0 <= i + 1 <= arr.len
        #   s + arr[i] == sum(arr[0..i]) + arr[i] == sum(arr[0..i+1])   Derived from Inv
        #   0 <= i + 1 <= arr.len                                        Derived from Inv and i < arr.len
        # Compiler + SMT: linear arithmetic, milliseconds → Proved
        s += arr[i]
        i += 1
    }
    return s  # At this point s: SumUpTo(arr, arr.len), that is, s == sum(arr[0..arr.len])
}
```

The loop invariant is the type annotation on the variable—the programmer writes the type, and the
compiler checks the inductive step. The compiler need not "discover" the invariant or "perform
induction automatically"; it generates one verification condition for each exit and hands it to the
proof pipeline.

**The invariant must be validated for the entire loop body.** Validating assignments one at a time
is unsuitable for multi-variable invariants: it would reject the correct multi-variable update
above. After `s += arr[i]`, `s == sum(arr[0..i])` should not hold for the old `i` anyway. To accept
the correct multi-variable update, the compiler must not revalidate each assignment individually;
but without doing so, another criterion is needed to determine whether the invariant is genuinely
preserved. Otherwise, the following loop body that breaks the invariant would also pass:

```yaoxiang
Inv: (i: Int, s: Int) -> Type = { s == i }

f: (n: Int) -> Int = {
    mut i: Int = 0
    mut s: Inv(i, s) = 0
    while i < n {
        s = s + 5   # At this point s ≠ i
        i = i + 1   # At the back edge s = i + 5 ≠ i
    }
    return s       # The type claims s == i, but in reality s == 5 * n
}
```

The back-edge verification condition `Inv ∧ i < n ⇒ s + 5 == i + 1` does not hold under `s == i`, so
compilation fails with a counterexample. Overall validation is not equivalent to "anything goes
inside the loop body": if the `sum` loop above is changed to advance `i` first and then add `arr[i]`
to `s`, the back-edge verification condition becomes `s + arr[i+1] == sum(arr[0..i+2])`, which
likewise cannot be derived from `Inv`.

**Comprehensive example: `max`.** The postcondition from §2 requires evidence at `return`, and that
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

The back-edge verification condition is computed once for each of the two paths. On the path where
`candidate = arr[i]` executes, the new `candidate` is greater than the old value, is not less than
every element of `arr[0..i]`, and is not less than `arr[i]`; on the path where it does not execute,
the branch condition gives `arr[i] <= candidate`. On both paths, `0 <= i + 1 <= arr.len` follows
from `Inv` and `i < arr.len`.

#### 6.1 Dependency Tracking: Dependent Types on Mutable Variables

The mechanism above presupposes that the compiler knows that the type annotation `SumUpTo(arr, i)`
on `s` refers to `i`—when `i` changes, the type constraint on `s` changes as well. This requires the
compiler to maintain a **type-dependency graph between variables**.

**Data structure**:

```
TypeDepGraph: Map<VarName, Set<VarName>>
# The key is the depended-on variable; the value is the set of variables whose type annotations refer to it
# Example: { i: {s}, j: {s, t}, ... }
```

**Construction**: while processing `mut v: Pred(... x ...) = init`, the type checker resolves
free-variable references in the arguments of `Pred(...)`. If an argument refers to a mutable
variable `x` currently in scope, the dependency graph records `x → v`. **`v` itself is also
included**: when the free variables of a constraint contain `v` (for example, `b: Positive(b)`),
record the self-loop `v → v`. When a variable of a refinement type is assigned, the newly assigned
value must again satisfy its own type constraint. After `mut b: Positive(b) = 1`, writing `b = v`
(where `v` is a function parameter) produces the verification condition `Positive(v)`. The current
program point contains no evidence for it, so compilation fails as described in §3.4.

**Trigger**: when a depended-on variable `x` is assigned, the compiler:

1. Finds every variable in the dependency graph that depends on `x` (including `x` itself when a
   self-loop exists).
2. Outside a loop: immediately generates a verification condition for each `v` asserting that "the
   current value of `v` satisfies its updated type `Pred(... x_new ...)`" and sends it to the proof
   pipeline. Every outcome other than `Proved` is a compilation error (§3.4).
3. Inside a loop: does not revalidate assignments individually; the exit verification conditions
   described at the beginning of this section cover them uniformly. Here, the dependency graph only
   answers the question "Does this loop need to generate invariant verification conditions?" If a
   variable assigned in the loop body appears among the free variables of any refinement constraint
   (including the variable to which the constraint itself belongs), a verification condition must be
   generated.

**Combined dependencies**: a variable may depend on multiple variables. The type annotation
`{ v: Int; v == x + y }` depends on both `x` and `y`; a change to either triggers revalidation.

**Relationship to the proof pipeline**: dependency tracking is a trigger for VC generation, not an
independent validation mechanism. It answers "When is a VC needed?", while the proof pipeline
answers "Does the VC hold?". Assignment order inside a loop body is decided by the exit verification
conditions (see the two counterexamples at the beginning of this section), not by individual
revalidation.

### 7. Termination Checking and Layered Static Verification

**Layers are enabled on demand (`--verify=l0|l1|l2`)**:

| Level          | Name                               | Coverage                                                                                                                                                                                                                                                                                                                             | Z3 overhead |
| -------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------- |
| `L0`           | Fast check                         | Ordinary type and ownership structural checks; skips refinement-predicate proofs, termination proofs, and SMT cutoffs for ownership back edges                                                                                                                                                                                       | Zero Z3     |
| `L1` (default) | Lazy refinement + explicit measure | Invokes Z3 on demand only when a module contains refinement constraints, an explicit `Terminates(m)`, or a cross-loop borrow guard (`smt_cut`) requiring precise decision-making; ordinary straight-line code and regular loops incur zero Z3; an unannotated `while` loop with refined variables does not implicitly report `E4021` | On demand   |
| `L2`           | Strict verification mode           | On top of `L1`, enables fully automatic termination proofs for `while` loops whose measure variables carry refinement annotations (strategies 1–4; supports loop-invariant, pure read-only length calls such as `list.len(nums)` / `nums.len()`); reports `E4021` when proof fails                                                   | On demand   |

Two consequences follow:

- **Loops**: a bare `while` does not enter termination checking. At the default `L1` level, only
  loops with an explicit `Terminates(m)` are checked. At `L2`, `while` loops whose measure variables
  carry refinement annotations, such as `i: UpTo(n)`, enter automatic termination proof.
- **Recursion**: functions with an explicit `Terminates(m)` annotation are checked at both `L1` and
  `L2` to verify strict decrease and well-foundedness at every recursive call site; a violation
  reports `E4022`.

At `L2`, automatic termination proof first explores measures automatically; provable cases pass. If
exploration fails and no explicit measure was provided, compilation fails. Automatic exploration
runs only at `L2`: `L1` validates only explicit `Terminates(m)`, and `L0` skips termination proof.
There is **no annotation-syntax backdoor**—measures and termination propositions are written in type
position, introducing no new syntax such as `decreases`. See §6.9 for the forms of measures and
explicit fallback.

#### 6.1 Design Principles

The compiler automatically extracts the information required for termination proofs from two places:

1. **Variable type annotations**: bounds in refinement types, such as `UpTo(n)` providing an upper
   bound of `n` and a lower bound of `0`.
2. **Loop-body operations**: the operations applied to variables during each iteration.

The compiler tries four measure-synthesis strategies in priority order and stops when it finds one.
The four strategies form a **restricted template sequence for measure exploration**. Their input is
refinement constraints (strategies 1–4 all begin with "a variable of bounded type"), rather than
"code evaluated at compile time." They are the automatic and manual sides of the same mechanism as
the explicit measures in §6.9.

**The four strategies only propose candidate measures; there is only one set of acceptance
obligations.** Regardless of the candidate's source, the obligation is always the same: when the
loop condition holds, the measure must be nonnegative, and the measure must strictly decrease on
**every path through the loop body that reaches the back edge** (paths enumerate branches within the
body, and the guard uses the branch condition on that path). When an assignment occurs inside a
conditional branch, only paths passing through that branch receive the decrease from that
assignment; paths that do not pass through it must satisfy the requirement through another basis of
the same measure. No path may be omitted. Therefore, in strategies 3 and 4, "decreases every time"
means that it decreases on every path, not merely that the assignment appeared somewhere in the loop
body:

```yaoxiang
while i > 0 {
    if c { i = i - 1 }   # On a path where c is false, i is unchanged: no measure based only on i decreases
}
```

The example has no provable measure (when `c` is always false, the loop does not terminate), so both
automatic exploration and an explicit measure can only end with "termination cannot be proved."

> **Measure exploration is exploration, not inference.** Exploration enumerates only templates
> (linear rank, violation count, bounded patterns, multiplicative scaling) and does not guarantee
> that a solution exists. General measure inference is undecidable in general (it reduces to the
> halting problem). Cases outside the templates must therefore be handled by a programmer-provided
> explicit measure (§6.9), or compilation fails.

#### 6.2 Strategy 1: Automatic Synthesis of Linear Rank Functions

When a variable has a linear-bound annotation, the producer enumerates candidate linear measures and
produces candidate certificates for the decrease obligations, which `Kernel::check` validates.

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

#### 6.3 Strategy 2: Predicate Violation Count—Automatic Metric Extraction from the Target Type <span style="color:orange">[Experimental Strategy]</span>

> ⚠️ **Current status: experimental strategy; whether to include it will be decided during phase 3
> implementation according to actual feasibility.** This strategy works for adjacent-swap operations
> (bubble sort, insertion sort), but cannot automatically prove non-adjacent operations (quicksort
> partition, heapsort sift-down). See the table below for its coverage boundaries. If validation
> proves infeasible in phase 3, this strategy will be removed or deferred as future work.

The key insight: **the specifications written by the user are the material for compiler inference.**
The compiler needs no built-in definition of "what it means to be sorted"; it reads the definition
of `Sorted` and automatically extracts a measure.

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

| Algorithm      | Operation pattern  | Provable by strategy 2? | Reason                                                 |
| -------------- | ------------------ | :---------------------: | ------------------------------------------------------ |
| Bubble sort    | Adjacent swaps     |           ✅            | `violation_count` strictly decreases on every swap     |
| Insertion sort | Adjacent movement  |           ✅            | Every shift eliminates one violating pair              |
| Selection sort | Non-adjacent swaps |           ❌            | A single swap may increase `violation_count`           |
| Quicksort      | partition          |           ❌            | Non-adjacent swaps do not guarantee monotonic decrease |
| Heapsort       | sift-down          |           ❌            | Tree operations are not monotonic in `violation_count` |

**Complementary strategies**: for quicksort, contraction of the `low < high` interval can be covered
by strategy 1 (linear rank function)—the outer partition recursion halves the interval on each
level. Strategies 1 and 2 provide complementary coverage, and most practical algorithms can be
proved by one or the other. However, generalizing strategy 2 to non-adjacent and tree operations
remains an open problem.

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

#### 6.4 Strategy 3: Bounded Increment/Decrement Pattern

`v += const` (a positive constant), with an upper-bound type annotation on the variable → measure
`upper_bound - v` decreases by `const` each time, with lower bound 0. This is a degenerate case of
strategy 1, which the compiler handles first for speed.

Applicability requirement: the assignment must execute on every path through the loop body that
reaches the back edge (see the acceptance obligation in "6.1 Design Principles"). An assignment such
as `v += const` inside a conditional branch does not qualify for this strategy.

#### 6.5 Strategy 4: Multiplicative Scaling Measure Template

`v *= const` (`const > 1`), with upper- and lower-bound type annotations on the variable. The
compiler has a built-in logarithmic measure template, `ceil(log_const(upper/v))`, which decreases by
1 each time the value is multiplied by `const`.

This strategy likewise requires the multiplication to execute on every path through the loop body
that reaches the back edge.

```yaoxiang
mut i: Positive(i) = 1
while i < n {
    # The compiler automatically derives: measure ceil(log₂(n/i)); multiplying by 2 decreases the measure by 1
    i *= 2
}
```

#### 6.6 Separation of Termination and Correctness

Termination proof and correctness proof are independent:

- **Termination**: the four strategies above automatically prove that a loop exits in finitely many
  steps; when exploration fails, the programmer supplies a measure in type position (§6.9).
- **Correctness**: whether the loop body makes progress toward the target type is checked by the
  compile-time proof pipeline through verification conditions.

If both pass, compilation succeeds. If termination is proved but correctness fails, compilation
fails with a counterexample. If correctness is proved but termination cannot be proved, compilation
fails and identifies the variable or operation that could not be analyzed. If both fail, compilation
reports both failure reasons separately.

#### 6.7 Termination Checking for Recursive Functions

For recursive functions with refinement signatures, the compiler checks argument decrease at every
recursive call site:

```yaoxiang
gcd: (a: NonNegative(a), b: NonNegative(b)) -> Int = {
    if b == 0 { return a }
    return gcd(b, a % b)  // The compiler explores: the well-founded-order measure of (b, a % b) decreases → termination
}
```

Argument decrease is the strongest automatic path (structural recursion). When exploration fails,
the programmer explicitly supplies a measure in type position (§6.9).

#### 6.8 Hard Boundaries

For `i = f(i)`, where `f` is not invertible, is not closed, and preserves no monotonicity, automatic
termination proof is mathematically impossible. Compilation fails:

> This loop cannot be automatically proved to terminate. The loop variable depends on the
> unanalyzable function `f`. Use an iteration pattern that the compiler can analyze, or give this
> loop a name and provide a measure in type position (§6.9).

Failure of static proof is an expected capability boundary. Code that cannot be statically proved
safe must not compile. Even when an explicit measure is provided, one certificate validated by
`Kernel::check` must be supplied for decrease and one for well-foundedness. An incorrect measure is
rejected with a counterexample: a person may fail to prove something, but may not prove something
false.

#### 6.9 Explicit Measure: `Terminates`
