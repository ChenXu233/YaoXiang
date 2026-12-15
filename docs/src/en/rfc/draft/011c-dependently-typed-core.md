---
title: 'RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)'
status: 'draft'
author: 'Chenxu'
created: '2026-12-06'
updated: '2026-12-12'
issue: '#603'
group: 'rfc-011'
impl_status: 'partial'
---

# RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)

> **Parent RFC**: [RFC-011: Generic Type System Design](../accepted/011-generic-type-system.md)
>
> **Dependencies**: [RFC-010: Unified Type Syntax](../accepted/010-unified-type-syntax.md),
> [RFC-027: Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md),
> [RFC-039: Compiler Architecture](../accepted/039-compiler-architecture.md).
>
> **Peer review in the same batch**: Sub-RFC-027c (relation specifications; draft already written:
> `rfc/draft/027c-relation-specs.md`). Their division of labor is: 011c defines the core type theory
> for the language and proof terms, while 027c defines program logic and relation semantics.
>
> **Status**: Draft. This document defines the core rules and trust boundary; consistency, strong
> normalization, and kernel correctness are deferred to subsequent formalization and audits.
> Implementation proceeds along the A/B/C tracks in the design outline.

## 1. Summary

This document extends YaoXiang's type core from “HM inference + compile-time value dependency” to
**complete Π/Σ**: dependent functions, dependent records (Σ), inductive families, universes,
definitional equality, proof terms, elaboration, termination/positivity checking, and erasure.

The extension retains the existing keywords and specification surface. The three existing
specification rules (`Name: Type = { ... }` for named types/type families; proofs are functions
returning proposition types; precondition = parameter types, postcondition = return type) remain
unchanged; what changes is their **interpretation**:

- The type of an ordinary function parameter may depend on a runtime value
  (`(n: Nat) -> Vec(T, n)`), provided the value is known at runtime;
- Later record fields may depend on earlier fields; Σ is this form of record and retains the record
  syntax;
- Function fields in variant declarations may return **any instance of the family**; these are
  inductive families and retain the variant syntax;
- Propositions remain types, and proofs remain terms; the kernel changes from a “step replayer” into
  a dependent type checker;
- `q ∈ {0, 1, ω}` is downgraded to an **erasure/ownership reading**; compile-time evidence
  obligations are replaced by the kernel's proof obligations.

The **trust structure** is similar to Lean 4: a small kernel checks core terms; elaboration,
coverage checking, termination heuristics, and SMT/tactics are producers outside the TCB; `Proved`
has exactly one exit path: the kernel's `check`. This document fixes that structure; maturity
alignment is deferred to subsequent work.

## 2. Motivation

### 2.1 Three limitations of the current system

**Limitation one: Types may depend only on values known at compile time.** RFC-011 §4.1 treats a
“reference in type position” as a strength declaration and infers `q=0` (a compile-time value,
erased at runtime), after which call sites perform four-source evidence checking. This design makes
`Array(T, N)` and `Matrix(T, Rows, Cols)` available, but blocks “types depend on runtime values”:
when `y` in `f(y)` is a runtime value, the old rules must either reject it (the ruling in issue
#529; see RFC-011 §4.1 and RFC-027 §3.4), or require the author to turn `y` into a compile-time
constant.

**Limitation two: Σ is only a restricted form of “record + evidence field.”** RFC-027 §14 already
permits record fields to reference preceding fields and uses the `space=Proof` criterion to erase
evidence fields. However, the `P` in `w: P(v)` is restricted to registered proof families, and field
types are not yet arbitrary dependent types; the **data** portion of Σ (`snd: B(fst)`, where `B` is
a runtime-indexed type family) is not yet a first-class type.

**Limitation three: Proofs are certificate steps or Bool executions and have not become proof
terms.** The `Certificate` in RFC-027 §4 is a transitional form: an external producer supplies steps
and the kernel replays them. Its expressive range is limited to first-order derivations;
dependent-type proofs such as “for every `n`, `append` preserves the length of `Vec(T, n)`” remain
outside that range. Bool proof functions are merely interpreter executions during migration, and
their trust assumptions have not yet been encoded in the type system.

### 2.2 Why complete Π/Σ is necessary

The verification layer aims to **accept code written by AI/LLMs and humans**, with the criterion
being **that proofs can be checked independently**. This requires:

1. **Value-dependent quantifiers**: 027c's relation specifications need to express
   `forall n: Nat, Vec(T, n) -> ...` and `forall s: State, {P(s)} c {Q(s)}`. These quantifiers
   exceed the expressive range of type families that only admit compile-time constants.
2. **Proof terms**: propositions = types and proofs = terms, with the kernel checking proofs under
   the same rules by which it checks `add(a, b): Int`. Certificates remain reserved for external
   lemma/axiom libraries.
3. **Inductive families**: `Vec`, `Eq`, `Fin`, `List`, and `Le` are everyday vocabulary in
   specifications and proofs. Enums/records are proper subsets of them; “length,” “index,” and
   “induction hypothesis” remain outside the current expressive range.
4. **Erasure discipline**: proofs, types, and indices are erased from the runtime layout; otherwise
   “verification” would change program behavior and make acceptance results untrustworthy.
5. **A unified term world**: types, propositions, proofs, programs, and resources share one term
   language; otherwise every new verification feature requires a second language (the discipline
   established in RFC-027 §4).

### 2.3 Relationship to prior rulings

- **The ruling in issue #529** (see RFC-011 §4.1 and RFC-027 §3.4): the ruling concluded that “types
  do not depend on runtime values.” This document overturns that conclusion. The verification layer
  requires complete Π/Σ, and ordinary bindings and type families must be able to depend on runtime
  values. Issue #529 reserved Π/Σ as an end state; this document follows that path. The compile-time
  singleton semantics of `n: N` is retained (§4.7).
- **Issue #529** presented the three routes to dependent types (singletons/existential
  packaging/complete Π/Σ). This document takes the third route; §7 explains the boundaries of the
  first two.
- **Issues #535 / #536**: the `defeq` kernel and restricted implementation of Σ records have landed.
  This document generalizes them to the complete form.
- **RFC-011**: 011 retains the **surface** and examples of generics/value dependency; 011c carries
  the core. The q=0 call-site evidence in 011 §4.1 is replaced by proof obligations in 011c (§5.6),
  requiring one revision to RFC-011.
- **RFC-027**: 027 retains the three-valued `CheckVerdict`, `LogicSignature`, and producer trust
  model; 011c extends the kernel's checking target from `Certificate` steps to proof terms, while
  certificates remain usable for external lemmas/axiom libraries (§5.8).

### 2.4 Non-goals

- The specification keyword set remains unchanged (`theorem`/`requires`/`ensures`/`Prop`/`by` and
  others remain absent);
- The verification layer and programs use the same terms and file suffixes; the translation pipeline
  to Coq/Lean is deferred;
- Program logic and relation semantics are carried by 027c;
- Numerical theory, arithmetic decision procedures, units, and physical libraries: the core provides
  only `Nat`/`Int` and the reductions of `add`/`mul` for indexing; widening, overflow, arithmetic
  lemmas, and domain-library proofs enter `LibraryRef`/P7;
- A tactic language, SMT proof producers, and the IDE belong to a later implementation round;
- Formal verification of the kernel and maturity alignment with Lean 4 are deferred.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                                          |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Expressivity    | Can express `Vec`, `Eq`, `Fin`, `Le`, `Sigma`, and `Exists`, and prove that `append` preserves length and that `head` requires non-emptiness                       |
| Trustworthiness | The kernel is small, pure, and auditable; `Proved` has exactly one kernel exit path; `unsat`/tactics are outside the TCB                                           |
| Checkability    | Proofs are core terms checked by the kernel; criteria use only core terms                                                                                          |
| Compatibility   | Existing valid programs not caught by inductive-family reclassification retain their behavior; the old q=0 subset is a special case; `n: N` semantics are retained |
| Diagnosability  | Errors provide “the general rule + a minimal counterexample + a fix”; the shape is defined in §5.12                                                                |
| Evolvability    | Core rules are separated from elaboration; rule changes go through an RFC; heuristics remain in elaboration                                                        |

### 3.2 Rule budget

**This document leaves the set of syntax rules unchanged.** The syntax surface does two things, plus
adds two elaboration/kernel rules:

1. **Generalize one existing declaration rule**: a variant field's return type is generalized from
   “must be `Self`” to “any instance of the family”; this is the inductive family in §4.4. `Self` is
   a special case.
2. **Remove one restriction**: type positions may contain only compile-time values (the ruling in
   issue #529). After removal, ordinary bindings may depend on runtime values; the compile-time
   singleton semantics of `n: N` is retained.
3. **Add an implicit-quantification rule for index variables**: free variables not bound in a
   constructor field type are implicitly universally quantified as index variables, and are inferred
   uniformly from indices when the constructor is applied (§4.4, §5.6).
4. **Add a space template rule**: the purpose reading of a family application is instantiated from
   the template registered in the declaration; the `space` readings expand to
   `Data`/`Proof`/`TypeLevel` (§5.1).

The rule-budget gate is answered point by point:

| Question                                                                                | Answer                                                                                                                                                                                                                                                                                       |
| --------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added, and which old rule was removed?                                   | Two rules were added (implicit quantification of index variables and space templates); the syntax rule set remains unchanged; the restriction that “type positions permit only compile-time values” was removed; q=0 call-site evidence obligations are replaced by kernel proof obligations |
| Is this a local desugaring of existing rules?                                           | Yes: Σ = dependent records; inductive families = a generalization of the variant rule; Π = the dependent interpretation of existing function types; the term language remains unique                                                                                                         |
| Can it express three cross-domain examples?                                             | Yes: §4.8 gives shopping carts (business), `Vec/append` (data structures), and projectiles (physics); the four examples in §2.8 of the design outline are written in the current syntax and serve only as background                                                                         |
| What is the prediction cost for new users and AI systems?                               | The basic specification surface is retained (3 rules + 2 conventions); advanced rules (inductive families, universes, q) are isolated, so users writing business specifications need not memorize them                                                                                       |
| Can each error be explained in one sentence with the general rule and a counterexample? | Yes: §5.12 gives the shape of every error category                                                                                                                                                                                                                                           |

**Known costs**:

- Core type theory is a research-grade engineering effort: elaboration, defeq, universes, inductive
  families, erasure, performance, and error messages are long-term work;
- The kernel grows: dependent type checker + defeq + universes/positivity/erasure + axiom library;
- Existing HM/`MonoType`/monomorphization must migrate; coexistence of two semantics is the largest
  risk (§8.3);
- “Complete” and “mature” are different: Lean 4's kernel has undergone years of auditing and formal
  research; this document aligns only the trust structure.

## 4. Proposal

### 4.1 A single term world

The core has only one term language. Types, propositions, proofs, and programs are all terms; `Type`
is the universe of terms; `space` is a term's **purpose reading** (Data/Proof/TypeLevel), and there
is only one universe system, `Type_i`.

```text
Term ::= x | c | Type | Π (x : Term) . Term | λ x . Term | Term Term
       | record-type | record-value | Term.field
       | family-type | constructor | match
       | literal
```

Judgment forms:

```text
Γ ⊢ t : T            项 t 的类型是 T
Γ ⊢ T : Type_i       T 是第 i 层宇宙的类型
Γ ⊢ T : σ            T 的用途读数是 σ（Data | Proof | TypeLevel）
Γ ⊢ t ≡ u : T        t 与 u 在 T 上定义相等
Γ ⊢ D ok             归纳族 D 的声明合法（正性/宇宙/构造子）
```

`Γ` is the **type context**: variable bindings + propositional assumptions. An assumption is a
variable of Proof type; Γ has only one binding channel (a revision to RFC-027 §4.2, §5.8).

### 4.2 Π: dependent functions

The existing function type `(x: A) -> B` is already in the syntax; this document changes only its
interpretation:

- When `B` does not reference `x`, it is an ordinary function type;
- When `B` references `x`, `x` may also be a runtime value; `B(x)` is a dependent type;
- Type parameters `(T: Type)` remain implicit and erased; ordinary value parameters are explicit;
  explicit type arguments remain valid (`f(Int)(x)` is an explicit Π application, i.e. the explicit
  filling in RFC-011 §1.4);
- The result type of an application `f(a)` is `B(a)`; `a` may be a runtime term;
- β/η are definitional equality rules (§5.4).

```yaoxiang
# 现有写法：返回类型未依赖参数
add: (a: Int, b: Int) -> Int = a + b

# 新解释：返回类型依赖参数
replicate: (T: Type, n: Nat, x: T) -> Vec(T, n) = ...
```

`n` is a runtime parameter; the type of `replicate(3, x)` is `Vec(T, 3)`. The old system would
require `n` to be a compile-time constant because it occurs in type position; 011c removes that
requirement.

### 4.3 Σ: dependent records

Σ is the dependent form of a record and retains the record syntax:

```yaoxiang
Sigma: (A: Type, B: (A) -> Type) -> Type = {
    fst: A,
    snd: B(fst),
}
```

- Later fields may reference earlier fields; this generalizes the existing rule in RFC-027 §14: the
  type of `snd` is `B(fst)`, and `fst` may also be a runtime field;
- Construction: `Sigma(A, B)(a, b)`; projections: `p.fst`, `p.snd`;
- Pairing retains the record construction syntax; the `Σ` keyword remains absent;
- Tuples `(T, U)` remain unchanged;
- If `B(a)` is in Proof space, `snd` is a proof field and is erased according to §5.7; if `B(a)` is
  Data, `snd` is a runtime field.

`Sigma` is Data (it carries a witness); logical existence uses the prelude's `Exists` (Proof, with
the witness erased):

```yaoxiang
Exists: (T: Type, P: (T) -> Type) -> Type = {
    pack: (w: T, p: P(w)) -> Self,
}
```

The two have the same payload shape (witness + proof) but different purpose readings: a `Sigma`
value can be projected as data; an `Exists` value is used only for proofs, and the witness may be
eliminated only within Proof space (the elimination restrictions in §5.7). In v1, the only path for
users to express existential propositions is the prelude's `Exists`; user-defined Proof records
carrying witnesses must be registered (Q3).

### 4.4 Inductive families: a generalization of the variant rule

The existing variant rule (RFC-010) requires every field of the type body to have function type and,
after substitution, a return type of `Self`. 011c generalizes it as follows:

> **Every field of the type body has function type; every field's return type is an application of
> the current family at some index expression. If this holds, every field is promoted to a
> constructor; otherwise, the entire declaration is a record.**

`Self` is a special case of “an application of the family at its head parameters.” There is only one
new elaboration rule:

> **Free variables not bound in a constructor field type are implicitly universally quantified as
> index variables; when the constructor is applied, they are inferred uniformly from the indices.**

This rule is part of the variant rule; the GADT form retains the existing syntax, while
`forall`/`where`/`data` remain absent.

```yaoxiang
# 自然数：无索引，constructor 返回 Self
Nat: Type = {
    zero: () -> Self,
    succ: (pred: Nat) -> Self,
}

# 长度索引向量：构造子返回家族的不同实例
Vec: (T: Type, n: Nat) -> Type = {
    nil: () -> Vec(T, 0),
    cons: (head: T, tail: Vec(T, k)) -> Vec(T, Nat.succ(k)),
}

# 有界自然数：Fin(0) 无构造子，Fin(succ(k)) 有两个
Fin: (n: Nat) -> Type = {
    fzero: () -> Fin(Nat.succ(k)),
    fsucc: (Fin(k)) -> Fin(Nat.succ(k)),
}

# 等式：refl 在 (a, a) 上
Eq: (T: Type, a: T, b: T) -> Type = {
    refl: () -> Eq(T, a, a),
}

# 小于等于：le_n 在 (a, a)，le_s 在 (a, succ(k))
Le: (a: Nat, b: Nat) -> Type = {
    le_n: () -> Le(a, a),
    le_s: (Le(a, k)) -> Le(a, Nat.succ(k)),
}
```

`k` is a free index variable in `Vec.cons`, `Fin.fzero`, and `Le.le_s`; when a constructor is
applied, it is inferred uniformly from the expected type/argument types. In
`Vec(Int, 3).cons(head, tail)`, `k=2` is inferred from `tail: Vec(Int, 2)` and the result index
`Nat.succ(k)=3`.

**Scope of index unification** (§5.3): first-order and constructor-form. `Nat.succ(k)`, `0`,
variables, and **reductions** of `add`/`mul` may participate; `k + 1` is written as `Nat.succ(k)` to
preserve constructor form. This ensures that unification is decidable and errors are explainable.

### 4.5 Universes

`Type` remains the only visible universe name:

- Internally, there is `Type_0 : Type_1 : Type_2 : ...`, and universes are cumulative
  (`Type_i ⊆ Type_j`, `i ≤ j`);
- Source-level `Type` expands to a fresh level variable (universe metavariable); `Type: Type` is
  rejected at the same level;
- Source code writes only `Type`; levels are inferred/generalized by elaboration;
- The levels of Π/Σ/inductive families are upper bounds of the levels of their parameters and
  fields; universes are predicative;
- When level constraints cannot be solved, report “universe inconsistency” + a minimal
  counterexample; `Type: Type` is rejected at the same level.

```yaoxiang
Point: Type = { x: Float, y: Float }   # Point : Type_0
List: (T: Type) -> Type = { ... }      # List : Type_0 -> Type_0
```

### 4.6 Propositions and proof terms

- A proposition = a type; a proof = a term of that type. This mental model already exists in
  RFC-027; 011c implements it in the kernel.
- The following connectives are provided by the prelude, while the keyword set remains unchanged:

```yaoxiang
# Void/Never 分别是 True/False 的载体（RFC-011「Never 与 Void」小节）
And: (P: Type, Q: Type) -> Type = { pair: (P, Q) -> Self }
Or: (P: Type, Q: Type) -> Type = { inl: (P) -> Self, inr: (Q) -> Self }
Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }
```

`And`/`Or`/`Exists`/`ExistsI` are prelude types; user-defined Proof inductive families are
registered within the v1 scope defined by Q3.

- The purpose readings of `And`/`Or`/`Exists` are instantiated from the **space templates**
  registered in their declarations (§5.1): `And`/`Or` are registered as the “join of the argument
  spaces”; when both `P` and `Q` are Proof, they are Proof; when either is Data, `And` is a data
  product and `Or` is a data sum; `Exists` is registered as Proof (the witness field is erased).
- **Two forms of existential proposition (division of labor)**:

  ```yaoxiang
  # 隐藏见证：只用于证明；rec 只能消去到 Proof
  Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }

  # 见证在索引位：构造子字段只有 p : P(w)（P(w) 为 Proof）⇒ 单例消去判据放行 ⇒ rec 可大消去到 Type
  ExistsI: (T: Type, P: (T) -> Type, w: T) -> Type = { mk: (p: P(w)) -> Self }
  ```

  - `Exists`: the witness is hidden in a field and erased; the index cannot recover the witness, so
    `rec` may eliminate only to `Proof` (the singleton elimination criterion in §5.7); this is
    suitable when only a proof is needed and a type is never extracted.
  - `ExistsI`: the witness is moved into index position; when `P(w)` is Proof, all fields of `mk`
    are in Proof space, the family satisfies the singleton elimination criterion, and `rec` may
    perform large elimination into `Type`; this is suitable when a type must be computed from an
    existential proposition (type-level existence, existence of lengths/dimensions).
  - Cost: the witness must be written into the type and signature, and must be explicit in
    specifications; in exchange, proof irrelevance and large elimination coexist.

- `Eq` is an inductive family in Proof space; `refl` is its only constructor; `J` is supplied by the
  recursor (§5.3).
- `Assert`/`IsTrue` retain the semantics in RFC-011 §4.3: `true → Void`, `false → Never`; they
  occupy Proof space; when a Bool condition is unknown at runtime, use the dispatch mechanism in
  RFC-027 §11 (compile-time decision/runtime check/proof obligation).
- `Void`/`Never` are degenerate types: `Never` has no constructors and permits elimination into any
  space (the principle of explosion); `Void` has exactly one constructor with no fields and likewise
  permits elimination into any space. Both satisfy the elimination restrictions in §5.7. The subtype
  reading `Never <: T` from RFC-011 is handled in the core by this elimination rule and is
  synchronized on the SPEC side.
- **Propositions and data share `Type_i` (already ruled)**: there is only one universe system, and
  `space` is a purpose reading; erasure and elimination restrictions rely on `space`
  (Proof/TypeLevel) and the discipline in §5.7. The `Prop` wording in design outline A-08, §10.2a,
  §10.2b, and §13.1 is changed to `space` in the same commit.

### 4.7 Specification surface: the three rules remain unchanged

The specification surface still consists of only three rules + two conventions (design outline
§5.1a):

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` declares a named type/type family;
2. A proof is a function returning a proposition type;
3. Precondition = parameter types; postcondition = return type.

The specification surface's keyword set is identical to 011/010/027
(`theorem`/`requires`/`ensures`/`invariant`/`by`/`Prop` are all absent). The compile-time singleton
semantics of `n: N` are retained: when `N` is a compile-time value, `n: N` remains a singleton type
(the pinning in RFC-011 §4.1); when `N` is a runtime value, write an ordinary dependent type
(`(n: Nat) -> ...`) or `n: Nat` plus an equality proposition, while singleton types remain
compile-time-only. This boundary is a v1 compatibility commitment; runtime singletons remain the
open question Q4.

```yaoxiang
Money: Type = { amount: Int, currency: Currency }
TotalOptEquiv: (cart: Cart) -> Type = { ... }
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }

# 前置 = 参数类型；后置 = 返回类型
g: (x: Positive(x)) -> Int = ...
f: (x: Int) -> (r: NonNegative(r)) = ...
```

### 4.8 Three cross-domain examples

**Business (shopping-cart total)**: `TotalOptEquiv` is a proposition type and `total_opt_equiv` is a
proof function. The relation between the implementation and the reference implementation is defined
by 027c; 011c only guarantees that the type can be expressed and the proof term can be checked.

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    total_eq: Eq(total(cart), total_ref(cart)),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = ...
```

**Data structures (`Vec/append`)**: types are specifications—the return type of `append` carries
`add(n, m)`; length preservation is borne by a proof term (structural induction on `n`, using the
recursor's induction hypothesis), and the kernel checks that proof term.

```yaoxiang
append: (T: Type, n: Nat, m: Nat) ->
    ((xs: Vec(T, n), ys: Vec(T, m)) -> Vec(T, add(n, m))) = ...
```

`add`/`mul` are provided by the prelude (`add: (Nat, Nat) -> Nat`, structurally recursive and
transparent), and their reductions participate in index unification (§5.3).

**Physics (projectile horizontal momentum)**: the state record carries refinement fields; the
postcondition of `step` is a momentum-conservation proposition. The numeric/units library belongs to
P7; 011c provides only dependent types and proof terms.

```yaoxiang
Projectile: Type = {
    x: Float, y: Float,
    vx: Float, vy: Float,
}
HorizontalMomentumConserved: (s0: Projectile, s1: Projectile) -> Type = {
    momentum_eq: Eq(s0.vx, s1.vx),   # 质量归一化为 1；一般情形写 Eq(mul(m, s0.vx), mul(m, s1.vx))
}
StepResult: (s: Projectile) -> Type = {
    next: Projectile,
    h: HorizontalMomentumConserved(s, next),
}
step: (s: Projectile) -> StepResult(s) = ...
```

All three examples use only the three specification rules; their keyword set is identical to
011/010/027.

### 4.9 Compatibility with the existing syntax

| Existing form                                                                                                                             | After 011c                                                                                                                                                                      |
| ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Point: Type = { x: Float, y: Float }`                                                                                                    | Retained (record)                                                                                                                                                               |
| `Option: (T: Type) -> Type = { some: (T) -> Self, none: () -> Self }`                                                                     | Retained (variant; returning Self is a special case)                                                                                                                            |
| `Array(T, N)`, `Matrix(T, Rows, Cols)`                                                                                                    | Retained (compile-time value dependency is a special case)                                                                                                                      |
| `factorial: (N: Int) -> (k: N) -> Int`                                                                                                    | Retained (`n: N` is a compile-time singleton; q=0)                                                                                                                              |
| `f: (N: Int) -> (n: N) -> Int = (n) => n + N`                                                                                             | In v1, `N` must still be known at compile time (`n: N` is a singleton); runtime dependency is written as `(n: Nat) -> ...` (Q4)                                                 |
| `replicate: (T: Type, n: Nat, x: T) -> Vec(T, n)`                                                                                         | New capability: `n` is used at runtime and occurs in type position, q=1/ω (class-D relaxation)                                                                                  |
| `Vec: (T: Type, n: Nat) -> Type = { ... }`                                                                                                | New capability: constructors return different indices; the old syntax is retained                                                                                               |
| `map2(Int, Int)(numbers, f)`, `List(Int)()`                                                                                               | Retained (explicit type arguments = explicit Π applications, RFC-011 §1.4)                                                                                                      |
| Existing declarations where “a field's return type contains an unbound free variable” or “returns a family application other than `Self`” | Classification may change from record/rejection to inductive family/acceptance; matches are registered as class D and their baselines are regenerated in the same commit (§8.3) |

### 4.10 Destinations of existing type features: GATs, conditional types, type families, and Σ

The current specification (`reference/language-spec/type-system.md`) already specifies GATs (§6.2),
conditional types (§8.1), type families (§8.2), and dependent-record Σ (§8.3). This section maps
each of the four to its core representation in 011c and gives its implementation/acceptance
destination; none remains in the state of “present in the specification but with no home in the
core.”

| Feature               | Core representation in 011c                                                                                                                                                                                | Existing implementation evidence                                                                                                                                                                                         | Destination and acceptance                                                                                                                                                                                                                                                 |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Type family           | A definition or inductive family returning `Type` (§4.4): `Name: (params) -> Type = body` is a definition whose body is a type expression; recursion is constrained by the kernel's termination check      | `DependentTypeEnv`/`TypeFamily` cover the restricted subset used by `Assert`/evidence; core A-02/A-07 provide general definitions and inductive families                                                                 | B: retain the existing subset; complete type-level matching/normalization is accepted in the P4 specification slice; no new keywords                                                                                                                                       |
| Conditional type `If` | A type family over `Bool`: `If(C, T, E) = Bool.rec (\lambda_. Type) T E C`; `Bool` is Data and permits large elimination into `Type`                                                                       | The source form in specification §8.1 is `match C { true => T, false => E }`; the current parser/elaborator does not evaluate `match` in type position                                                                   | B: define `If` as a derived type family (a prelude definition, not a built-in type); elaboration of source-level `match` in type position is accepted in P4; until then, specification examples are read in the target form                                                |
| GAT                   | **Type-level fields** of a dependent-record Σ: a record field has space `TypeLevel`, and later fields may reference it (§4.3); a parameterized associated type is one whose field type is `\Pi ... . Type` | Existing interface associated types use the interface type parameters from RFC-011a/b (implemented); parameterized GATs have no surface implementation, and the record model currently classifies only Data/Proof fields | B: extend the record model with TypeLevel fields and references from later fields; accept P4 using the `Container` example. Portions that cannot be subsumed (field projection/instantiation rules) are explicitly deferred and are not written back into the body of 011c |
| Σ                     | The core record `RecordType` (§4.3): later fields may depend on earlier fields; Proof fields are erased according to §5.7                                                                                  | `record_model`/`EvidenceSlot`/`FieldPath` already cover non-generic/generic evidence fields and the type-level `b.w` reading; complete dependent data fields and TypeLevel fields have not landed                        | B/P2: retain existing evidence semantics; construction/projection of complete Σ fields proceed through P2 (kernel wiring) and P3 (path state); the example slice is in P4                                                                                                  |

**Conclusion**:

1. All four features have core representations and require no new keywords: type
   families/conditional types are definitions returning `Type`, GATs are TypeLevel fields of Σ, and
   Σ is a record;
2. The gap between implementation status and specification status is explicitly registered as phased
   work (B/P2/P3/P4); no feature remains in the state of “promised by the specification but with no
   destination in the implementation”;
3. Before their corresponding phases land, the examples in specification §6.2/§8.1/§8.2 are read in
   their **target form** and do not constitute an implementation promise; 011c introduces no
   spec-only features.

## 5. Detailed Design

### 5.1 Core terms, contexts, and judgments

**Terms** (after desugaring):

```text
Term ::= x | c | Type_i
       | Π (x : A) . B | λ (x : A) . t | t u
       | Record (f : A) ... | record (f = t) ... | t.f
       | Ind D (i ...) | ctor D.c (t ...) | match ...
       | lit
```

**Context**:

```text
Γ ::= · | Γ, x : T
```

A propositional assumption is a variable of Proof type; Γ has only one kind of binding (variable
binding), and assumptions are the subset with Proof types. This removes the channel through which
RFC-027 §4.2's `ProofStep.context` could fabricate assumptions: a proof term may reference only
variables in Γ, and an `Assumption` is a variable reference.

**Two readings of Γ**: Γ in 027 §3.3/§12 is the “set of path-condition assumptions at the current
program point”; Γ in 011c is the “type-checking context.” At every program point, elaboration
materializes the former as Proof variable bindings (`h : P`) in the latter, while the kernel accepts
only variable references from Γ (§5.8).

**Judgments**:

| Judgment         | Meaning                                          |
| ---------------- | ------------------------------------------------ |
| `Γ ⊢ t : T`      | The type of t is T                               |
| `Γ ⊢ T : Type_i` | T is located in universe i                       |
| `Γ ⊢ T : σ`      | The purpose reading of T is Data/Proof/TypeLevel |
| `Γ ⊢ t ≡ u : T`  | Definitional equality                            |
| `Γ ⊢ D ok`       | The inductive-family declaration is valid        |

**`space` judgments** (purpose readings, three kinds):

- `Data`: runtime data (`Nat`, `Int`, `Float`, `Array`, `Vec`, `Sigma`, ordinary runtime records);
- `Proof`: proofs/proposition values (`Never`, `Void`, `Assert`, `Eq`, `Le`, `Exists`, `ExistsI`,
  `Acc`, and `And`/`Or` whose arguments are all Proof); subject to proof irrelevance (§5.4);
- `TypeLevel`: types and type constructors (`Type` itself, functions such as `Vec` that return
  `Type`, type-level records/items); erased in their entirety; proof irrelevance applies only to
  `Proof`;
- The `space` of `Π (x:A).B` is the `space` of `B` (when `B = Type`, it is `TypeLevel`);
- The `space` of a family application `F(args)` is the result of instantiating the **space
  template** registered in F's declaration by the arguments. There are two kinds of template:
  **constant** (`Vec` is registered as Data, `Eq` as Proof) and **parameterized** (`And`/`Or` are
  registered as the “join of the argument spaces”: `Proof ⊔ Proof = Proof`,
  `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and Data wins if any
  argument is Data). `F` itself is `TypeLevel`. `space` describes the purpose of the
  **inhabitants**: the inhabitants of `Vec` are types (TypeLevel), the inhabitants of `Vec(T,n)` are
  data (Data), and the inhabitants of `Eq(T,a,b)` are proofs (Proof);
- The `space` of a record: any Data field ⇒ Data; no Data field but a TypeLevel field ⇒ TypeLevel;
  all fields Proof ⇒ Proof; Proof records with data witnesses, such as `Exists`, are registered by
  the prelude/proof library (registration takes precedence over the structural default, §5.11);
- The `space` of an inductive family: determined by its declaration registration (prelude/proof
  library); Data by default; Proof registration must pass the kernel's elimination check (the
  singleton elimination criterion in §5.7);
- When `space` is unknown (type variables, uninstantiated generic parameters), elaboration uses an
  `Unknown` placeholder; all space variables must be solved by the end of elaboration, and an
  unresolved one produces an “unable to determine space” error. The kernel accepts only the three
  readings Data/Proof/TypeLevel; `Unknown` never enters the kernel;
- `space` is a reading used by the kernel/erasure pass; source-level type positions contain only
  types. On the implementation side, it is currently the binary `SortSpace = {Data, Proof}`
  (`src/frontend/core/types/eval/dependent_types.rs`); the three-value model and template
  registration point migrate during the implementation round as described in §5.10, with
  `TypeFamilyExport` remaining the sole registration point.

### 5.2 Π/Σ rules

**Π formation/introduction/elimination**:

```text
Γ ⊢ A : Type_i    Γ, x:A ⊢ B : Type_j
──────────────────────────────────────
Γ ⊢ Π(x:A).B : Type_max(i,j)

Γ, x:A ⊢ t : B
────────────────────────
Γ ⊢ λ(x:A).t : Π(x:A).B

Γ ⊢ f : Π(x:A).B    Γ ⊢ a : A
──────────────────────────────
Γ ⊢ f a : B[a/x]
```

β: `(λ(x:A).t) a ≡ t[a/x]`; η: `f ≡ λ(x:A). f x` (`x` does not occur freely in `f`). Type parameters
are implicit Πs inserted by elaboration; explicit type arguments are explicit Π applications
(RFC-011 §1.4).

**Universe cumulativity and conversion**:

```text
Γ ⊢ T : Type_i    i ≤ j
──────────────────────────
Γ ⊢ T : Type_j

Γ ⊢ t : A    Γ ⊢ A ≡ B : Type_k
──────────────────────────────────
Γ ⊢ t : B
```

Cumulativity (§4.5) is the sole source of the rule `Type_i ⊆ Type_j`; the levels of
Π/records/inductive families are the upper bound of their parameter and field levels (`Type_max`).

**Records/Σ**:

```text
Γ ⊢ A_0 : Type_i    Γ, f_0:A_0 ⊢ A_1 : Type_j    ...
──────────────────────────────────────────────────
Γ ⊢ { f_0: A_0, f_1: A_1, ... } : Type_max(...)
```

- Field types form a **telescope**: `A_k` may reference `f_0..f_{k-1}`;
- Constructor arguments follow the order of data fields; proof fields and type-level fields are
  absent from source-level constructor arguments (the rule in RFC-027 §14.2 is retained);
- Projection `p.f_k : A_k[p.f_0..p.f_{k-1}]`;
- η (record): optional; v1 implements η only for single-field records/Σ, while η for multi-field
  records is deferred (§5.4);
- Records may be Data, Proof, or TypeLevel; all fields of a Proof record are erased, and elimination
  targets are restricted to Proof/TypeLevel; TypeLevel records are erased entirely; proof
  irrelevance applies only to Proof.

**Σ elimination restrictions**: `Sigma` is Data and may be projected; `Exists` is Proof, and its
witness may be eliminated only within Proof space (it may be bound, but projecting it as data is
rejected). Both have the same payload shape with different purpose readings, distinguished by the
space template registered in their declarations.

### 5.3 Inductive families

**Declaration**:

```text
D : (p_0 : P_0) -> ... -> (p_n : P_n) -> Type
D = { c_0 : (a_0_0 : A_0_0) -> ... -> D(indices_0),
      c_1 : ... }
```

- All head parameters `p_i` are treated as **indices** (a uniform index is what is usually called a
  parameter); authors need not distinguish parameters from indices; the cost is that the motive must
  abstract over all head parameters (see “Recursor” below). The recursor instantiates uniform
  parameters as parameters (see the uniform-parameter entry under “Recursor”);
- Every field `c_j` is a constructor: its return type is an application of `D` at some index
  expression; the index expression may reference head parameters, free variables of the constructor,
  and constructor arguments;
- Free variables in a constructor field that are not bound (such as `k`) are implicitly universally
  quantified; when the constructor is applied, they are inferred uniformly from the indices;
- A non-constructor field (one whose return type is not an application of `D`) ⇒ the entire
  declaration is a record (all-or-nothing, retaining the RFC-010 classification);
- Constructor names are type-qualified (`Vec(Int,3).cons`), retaining the type-qualified form from
  RFC-010;
- Proof fields and type-level fields of constructors are absent from source-level constructor
  arguments, consistent with records (§5.2).

**Validity** (`Γ ⊢ D ok`):

1. **Universe**: the level of every field type is ≤ the level of D; the level of D is the upper
   bound of the head-parameter/constructor-argument levels;
2. **Strict positivity**: `D` must not occur in a **negative position** in a constructor argument
   type. The v1 acceptance surface is: `D` occurs directly as a constructor argument type
   (`D(...)`), or occurs in a strictly positive container (the codomain of a Π, or a strictly
   positive field of a record/inductive family); `D` must not occur in its own index expressions;
   nested/higher-order occurrences are deferred (conservatively rejected, at the cost of
   completeness);
3. **Constructor return**: the return type must be an application of `D`; free variables in an index
   expression must be head parameters, constructor arguments, or free index variables of the
   constructor (`k` in `Fin.fzero` belongs to the latter);
4. **Distinguishability**: constructors are distinguished by name/index; index unification is
   limited to first-order constructor form (`0`, `Nat.succ(k)`, variables, and reducible
   `add`/`mul`).

**Recursor**: every inductive family generates `D.rec`. Let constructor
`c_j : (a_0 : A_0) -> ... -> (a_m : A_m) -> D(idx_j)`, where `R_j = { k | A_k = D(args_k) }` is the
index set of recursive fields:

```text
D.rec : (motive : (i_0 : I_0) -> ... -> (i_n : I_n) -> D(i_0..i_n) -> Type)
      -> (case_c0 : (a_0 : A_0) -> ... -> (a_m : A_m)
                    -> (ih_k : motive(args_k) a_k)_{k ∈ R_0}
                    -> motive(idx_0[a/x]) (c_0 a_0..a_m))
      -> ...
      -> (d : D(i_0..i_n)) -> motive(i_0..i_n) d
```

- **Case arguments = constructor arguments + one induction hypothesis per recursive field**
  (`ih_k`); proofs such as `append` preserving length rely on `ih_k` to perform induction on `n`,
  without which induction on `n` is impossible;
- **Uniform-parameter instantiation**: if every constructor's p-th result index is exactly its p-th
  binding, then head parameter p is uniquely determined by the index of the eliminated term; the
  recursor first instantiates these bindings from that index, then abstracts over the remaining
  indices and the eliminated value. Without this step, the `nil` branch of `Vec.append` would have
  to use `ys : Vec(T,m)` as `Vec(T′,m)`, and the proof of the dependent parameter would fail in the
  kernel;
- **ι**:
  `D.rec motive case_0.. (c_j a_0..a_m) ≡ case_j a_0..a_m (D.rec motive case_0.. a_k)_{k ∈ R_j}`—the
  induction-hypothesis positions are filled by recursive calls;
- **Result level of the motive**: `Type_k` is arbitrary (predicative MLTT permits large elimination
  from small inductive families); the level of `D` is the upper bound of the levels of its head
  parameters and constructor arguments (§4.5); unsolvable level constraints produce a “universe
  inconsistency”;
- **Elimination target**: when `D` is Data, the motive result may have any space; when `D` is Proof
  or TypeLevel, the motive result is restricted to Proof or TypeLevel; when `D` is Proof, **large
  elimination (motive result `Type`) is permitted only for families satisfying the singleton
  elimination criterion** (§5.7);
- `Never` (zero constructors) and `Void` (one constructor with no fields) both satisfy the singleton
  elimination criterion and permit elimination into any space;
- Coverage checking is performed by elaboration; the kernel checks only the types of recursor terms.
  The coverage checker is outside the TCB: if it misses a case, the generated recursor term lacks an
  argument or has the wrong type, and the kernel rejects it (§5.11).

**Pattern matching**: source-level `match` is compiled by elaboration into a recursor; index
refinement (`n = Nat.succ(k)`) is produced by unification; impossible cases (such as `cons` for
`Vec(T,0)`) are generated through index disjointness/`Never` elimination, so source code needs no
`absurd`/`impossible` keyword.

**Examples of inductive families** (type-checking points):

- `Vec(T,3).cons(h, t)`: the result index `Nat.succ(k)=3` ⇒ `k=2`; `t: Vec(T,2)`; the constructor
  arguments are `head:T, tail:Vec(T,2)`; it passes.
- `Vec(T,0).cons(h, t)`: `Nat.succ(k)=0` has no solution ⇒ the constructor is unavailable; report
  “index inconsistency” + the two indices.
- `head(v: Vec(T, Nat.succ(n)))`: the index `0` of `nil` is disjoint from `Nat.succ(n)` ⇒
  impossible; `cons` is available; the motive generates only a cons case.
- `refl` for `Eq`: `Eq(T,a,a)`; it can be constructed for `Eq(T,a,b)` only when `b=a`; the motive of
  `J` reduces to `motive(a, refl)` in the refl case.
- The `rec` eliminators for `Exists`/`Or`/`Le` may eliminate only to Proof: when the motive result
  is `Type`, the kernel rejects them under the singleton elimination criterion (the witness of
  `Exists` is a field, while `Or`/`Le` have two constructors, §5.7);
- When P/Q are Proof, the fields of `And(P,Q)` are all in Proof space, its sole constructor is
  `pair`, and the singleton elimination criterion admits it; when P/Q are Data, `And` is a Data
  family and the criterion does not apply.

### 5.4 Definitional equality

```text
t ≡ u  ::=  α | β | δ | ι | η | proof-irrelevance
```

- **β**: λ application;
- **δ**: unfolds **total/transparent** definitions; partial/opaque definitions remain opaque (§5.5);
- **ι**: computation of a recursor on a constructor;
- **η**: function extensionality; optional for Σ/single-field records; η for multi-field records is
  deferred;
- **proof irrelevance** (already ruled, Q2): if `Γ ⊢ T : Proof`, any two terms of that type are
  definitionally equal; `TypeLevel` is excluded (`Nat` and `Bool` remain distinguishable as type
  values). This is the basis for erasure and interchangeability of record proof fields; the guard
  condition is the `space` reading;
- **Proof irrelevance paired with large elimination**: proof irrelevance makes inhabitants of Proof
  types indistinguishable; large elimination from a Proof family (motive result `Type`) additionally
  requires the **singleton elimination criterion** (§5.7). Under proof irrelevance, `Or` is
  semantically single-valued; it has two constructors, and the criterion rejects large elimination.
  The witness of `Exists` is a field and cannot be recovered from an index, so the criterion rejects
  it. When P/Q are Proof, all fields of `And(P,Q)` are Proof and the criterion admits it. Without
  this restriction, two `pack` definitions for `Exists(Nat, P)` being definitionally equal would
  imply `Bool ≡ Nat`;
- **K** (uniqueness/reflection elimination for `Eq`) follows the registered-axiom route (Q11).

**Normalization**:

- The kernel uses NBE/WHNF + lazy δ; fuel is only a defensive mechanism;
- Strong normalization of transparent fragments is expected to follow the standard MLTT/CoC results,
  provided this document's rule set (proof irrelevance + singleton elimination criterion +
  cumulative universes + inductive-family ι) remains coherent; this property is deferred to
  subsequent formalization and audits;
- Exhausting fuel causes type checking to fail/`Unproven`;
- Partial definitions remain opaque; their equalities may be used only through axioms/contracts
  (§5.5).

### 5.5 Termination and partiality

**The core accepts only structural recursion**:

- The recursor `D.rec` is the only recursive construct; it descends over constructors;
- `fix` appears only on the program side and is opaque to the kernel; the core syntax for
  proofs/types contains only recursors;
- The termination checker therefore remains outside the TCB: if elaboration passes non-structural
  recursion off as a recursor, the generated term has the wrong type (the case signature does not
  match the motive instance), and the kernel rejects it. Elaboration's termination heuristics
  determine only **which source programs are accepted**; the kernel's reliability is guaranteed by
  “accept only recursors + kernel positivity checking” (§5.11).

**Source-level total functions**:

- Structural recursion, descending `match`, and explicit measures (RFC-027a) are attempted by
  elaboration and compiled into recursors;
- Successful compilation ⇒ total/transparent and expandable by the kernel;
- Failed compilation ⇒ the definition is partial/opaque; the kernel keeps it opaque, and
  specifications may use it only through contracts/axioms;
- This is a **conservative** acceptance criterion: rejecting valid total functions is a completeness
  problem.

**Partiality**:

- General recursion remains on the program side; the core for proofs/types accepts only structural
  recursion;
- Equations of `partial` definitions remain opaque; to use one in a proof, it must be registered as
  an axiom/contract (trust surface, §5.11);
- **Opaque constants are axioms**: partial/opaque definitions are unproved axioms to the kernel and,
  when entering `signature`, must register an id, proposition, and hash and use the same audit path
  as user axioms; an unregistered opaque constant cannot be referenced in a proof term, and the
  kernel reports “unregistered constant”;
- The semantics/resources of runtime `fix` are the responsibility of RFC-039's execution layer.

**Mutual recursion/well-founded recursion**: v1 supports only structural recursion + single-family
recursors; mutually recursive SCCs, `Acc`-based well-founded recursion, and measure composition are
deferred (Q7).

### 5.6 Elaboration

**Bidirectional checking**: `check(Γ, t, T)` / `infer(Γ, t)`; metavariables, unification, and the
occurs check; type parameters are inserted implicitly, explicit type arguments are explicit Π
applications, and ordinary value parameters are explicit.

**Universes**:

- `Type` expands to a fresh level metavariable; level constraints (`i ≤ j`) are collected, solved,
  and generalized;
- If unsolvable ⇒ “universe inconsistency” + the minimal cycle; `Type: Type` is rejected at the same
  level;
- Level syntax remains implicit (Q1); when needed, use internal attributes/library annotations,
  while source code remains clean.

**Index unification**:

- First-order and constructor-form; `Nat.succ`/`0`/variables/reducible `add`/`mul`;
- Unification is restricted to constructor form; `k + 1` is written as `Nat.succ(k)`;
- If undecidable or ambiguous ⇒ report “unable to infer index” + expected/actual + a suggestion to
  write explicit constructor form;
- Index-unification failure becomes a type error (the E1002 family); `Unproven` is used only for
  failed proof obligations.

**The core representation of integers is undecided** (Q13). The current prototype represents natural
numbers in unary (`Nat.succ` constructors; see `src/middle/dep_core/`), and the cost of reduction
and defeq grows linearly with the value, so it cannot represent indices in the `Int64` range.
Restricting index unification to first-order constructor form avoids depending on an arithmetic
decision procedure. The core representation of integer literals, `Int(w)` indices, and their
operations (binary natural numbers / kernel literals + arbitrary-precision implementation / machine
integers + bit vectors) requires a separate ruling, and an arithmetic decision procedure does not
enter the core (the D2 boundary in §9.8 of the verification-core design outline).

**Implicit parameters**:

- Type parameters (kind `Type`) are implicit;
- A constructor's free index variables are implicit;
- Ordinary function value parameters are explicit by default; the old q=0 “call-site evidence” is
  replaced by the kernel's proof obligations (the q revision in this section);
- On inference failure, report “unable to infer implicit parameter” + candidates + an explicit form;

**Revision to q** (relative to RFC-011 §4.1):

- q is an **erasure/ownership reading**: `q=0` means the binding is erased from the runtime layout;
  `q=1/ω` means it is retained (Move/Dup are defined in RFC-009);
- q is determined by use analysis/the erasure pass; the condition for `q=0` is that both runtime
  computation and layout do not need the value; otherwise `q=1/ω` is used;
- The old strength declaration “reference in type position ⇒ q=0” is **retired**; a type-position
  reference indicates only that the type depends on the value;
- The old “four-source call-site evidence” obligation for q=0 **type checking** is retired;
  `Assert`/proposition proof obligations are handled by the kernel/027 dispatch mechanism;
- The singleton/pinning rule for `n: N` is independent of q: it remains a singleton type and is
  still checked under RFC-011 §4.1; the scope retired in this section is limited to the rule under
  which “an ordinary value parameter is forced to q=0 by a type-position reference + four-source
  evidence”;
- **Registration point and cross-module propagation**: q's registration point moves from the
  strength declaration inside the signature (currently `ast::Param.quantity`) to the
  erasure/use-analysis result. Exported function signatures must carry the q of every parameter;
  otherwise the argument view at call sites cannot be derived from the implementation's head-binding
  view (RFC-011 §4.1);
- **Pending ruling (Q14)**: q is determined by use analysis, while exported signatures must carry
  q—if an implementation changes from “uses a parameter only in type position” to “uses it at
  runtime,” the exported signature and runtime layout change, and callers must be recompiled. The
  alternative is to declare q in the signature and use use analysis only for verification (reporting
  an error on a mismatch); the trade-off is discussed in Q14;
- **Derived views and diagnostic codes**: the “call-site argument view / implementation-head binding
  view” and the counting rules for E1011 and E1112 in RFC-011 §4.1 now take the erased q as input;
- **RFC-009 wiring**: the statement “q=0 is driven by the strength declaration in RFC-011 §4.1” is
  revised in the same commit (§8.2, §10.3);
- Existing accepted programs remain valid: they already used q=0 values only in type positions or
  had compile-time evidence; the new rules turn “type-position reference plus runtime use” from an
  error into a legal case (class-D relaxation).

**Boundary of `n: N`**:

- When `N` is a compile-time value, `n: N` remains a singleton type (pinned); the value may exist at
  runtime and may be erased/constant-folded;
- When `N` is a runtime value, v1 keeps `n: N` restricted to compile time: report an error and
  suggest `(n: Nat)` + an equality proposition; runtime singletons are Q4;
- This boundary preserves the compatibility surface of the issue #529 ruling, while ordinary
  dependent types remain available.

**Errors**: §5.12.

### 5.7 Erasure and runtime representation

**Erased objects**:

| Object                                    | Compile time           | Runtime                                                             |
| ----------------------------------------- | ---------------------- | ------------------------------------------------------------------- |
| Types/universes/indices                   | Checking/normalization | Erased                                                              |
| Proof terms (`space=Proof`)               | Kernel checking        | Completely erased                                                   |
| Type-level terms (`space=TypeLevel`)      | Checking/normalization | Completely erased (proof irrelevance applies only to Proof)         |
| Proof fields (records/constructors)       | Proposition/evidence   | Erased; source-level constructor arguments contain only data fields |
| `q=0` bindings                            | Type/evidence          | Erased                                                              |
| Data fields/data constructors             | Type/layout            | Retained                                                            |
| Dependent data fields (Σ's `snd: B(fst)`) | Type dependency        | The witness/data is retained as needed                              |

**Discipline**:

- **Elimination matrix**: `Data` may eliminate into any space (data may be used in proofs);
  `TypeLevel` may eliminate into `TypeLevel` or `Proof`; `Proof` may eliminate into `Proof`, while
  large elimination into `TypeLevel` is constrained by the singleton elimination criterion below;
  elimination from `Proof`/`TypeLevel` must not generate `Data` (except `Never` and `Void`);
- **Singleton elimination criterion (large elimination from Proof families)**: when `D` occupies
  Proof space, a recursor whose motive result is `Type` may be used only if **D has at most one
  constructor, and every non-Proof field can be recovered from an index (elimination introduces no
  new information)**. Satisfied by: `Eq` (the sole constructor `refl` has no fields), `Void`,
  `Never`, `Acc` (the constructor field is a function returning `Acc`, and `x` is an index), `And`
  when P/Q are Proof (the sole constructor `pair` has only Proof fields), and `ExistsI` (the witness
  is in index position and the constructor field `p` is in Proof space). Not satisfied by: `Exists`
  (the witness is a field and cannot be recovered from an index), `Or` (two constructors), and `Le`
  (two constructors); they may eliminate only to `Proof`;
- **Why this must be tightened**: proof irrelevance makes any two `pack` definitions for
  `Exists(Nat, P)` definitionally equal. If large elimination into `Type` were also allowed,
  `F (pack 0 _) ≡ F (pack 1 _)` would imply `Bool ≡ Nat` (§5.4). Downgrading proof irrelevance to a
  propositional axiom does not close the hole either: `cong F` gives `Eq(Type, Bool, Nat)`, and
  `Bool = Nat` is refutable in MLTT (take the inverse `e⁻¹ : Nat -> Bool`; the three elements
  `0`/`succ 0`/`succ (succ 0)` fall into two values, the pigeonhole principle yields `i ≠ j` while
  `e⁻¹ i = e⁻¹ j`, and injectivity of `e` then yields `i = j`). Lean 4 and Coq similarly permit
  large elimination from `Prop` only under a singleton-elimination condition;
- **Precise form of the criterion and `Acc`**: the criterion is “elimination introduces no new
  information.” The standard `Acc` constructor is `acc : (∀ y, r y x -> Acc r y) -> Acc r x`; `x` is
  an index and the constructor field is a function returning `Acc` (Proof), so elimination
  introduces no new data information. Therefore large elimination by `Acc.rec` is safe (Lean 4 uses
  it to support well-founded recursion). The `w` of `Exists` is a field and cannot be recovered from
  an index, so elimination would extract data from an irrelevant proof. Under proof irrelevance,
  `Or`/`Le` are semantically single-valued, but each has two constructors and therefore fails the
  singleton elimination criterion. The criterion examines constructor shape and index
  recoverability. v1 implements only structural recursion (Q7), but the criterion is written
  precisely to leave room for Q7's well-founded recursion;
- **Record/constructor fields**: proof fields and type-level fields are erased field by field
  according to `space`; proof fields in Data records are absent from the runtime layout (retained
  from RFC-027 §14.6);
- **Singletons/indices**: the runtime representation of `Vec` is a tagged list, with its length
  index erased; if the `n` in `Array(T,n)` is used for layout, q=1/ω, while a value used only in
  type position is erased;
- **Singletons/`n: N`**: v1's compile-time singleton types retain the existing representation (the
  value is a literal/constant);
- **Code generation**: core → erased IR; constructor tag + data fields; index refinement in `match`
  is completed at compile time, and runtime dispatch is by tag only; proof arguments are erased at
  call sites;
- **Trust boundary**: the erasure pass is a code-generation trust surface; an erasure error
  manifests as incorrect runtime behavior and does not affect the kernel's logical conclusions;
  erasure correctness relies on testing and auditing.

### 5.8 Interface with the RFC-027 kernel, certificates, and SMT

**Kernel entry point**:

```text
Kernel::check(Γ, term, type, signature) -> Result<(), CheckError>
```

- `Γ` is the real type context; assumptions are variables; Γ comes only from the real type context
  (path conditions are materialized by elaboration as Proof variables in Γ, §5.1); an `Assumption`
  is a variable reference;
- `signature` supplies axioms/external lemmas/rules/libraries; axioms and opaque constants must be
  registered, hashed, and auditable (§5.5);
- `check` is a pure function that performs only rule checking; exhausting fuel causes
  failure/`Unproven`;
- Design outline §4.9 initially used `Kernel::check(signature, proof_term, proposition, Γ)`; that
  section states that argument order follows RFC-011c, so this document uses
  `(Γ, term, type, signature)`.

**Relationship to `Certificate`**:

- Internal proofs use proof terms; `Certificate`/`ProofStep` remain for external lemma/axiom
  libraries (SMT adapters and tactic-produced lemmas);
- An external lemma is a `lemma(id)` constant; its proposition is in `signature`; its evidence is
  either a core proof term (checked recursively) or an external certificate (replayed under
  registered rules);
- `Proved` has exactly one exit path: successful `check`; the three-valued `CheckVerdict` remains at
  the orchestration layer (the implementation side currently has the binary
  `ProofResult = Result<(), ProofFailure>`; the risk of coexistence is unified by the RFC-027
  revision and registered in design outline §9.2);
- `unsat` supplies only a candidate; a `sat` model must be converted into a kernel-checkable
  counterexample/certificate before becoming `Disproved` (retained from RFC-027 §8);
- SMT adapters produce proof terms/lemmas/certificates; `unsat` from an unregistered theory must not
  enter `Proved` (retained from RFC-027 §8.3).

**Revisions to existing RFCs** (the clause table below is the sole authoritative crosswalk; §10.3
lists only rules newly added or removed by this document):

| Clause                         | Current state                                                                              | 011c                                                                                                                                                                                                                                            |
| ------------------------------ | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check`             | Three arguments + certificate steps                                                        | Four arguments `(Γ, term, type, signature)`; proof terms are primary, certificates are used for external lemmas; the notation is the same set of arguments as in design outline §4.9                                                            |
| §4.1 `SortSpace`               | Per-family `space` in signatures                                                           | `space` becomes a type judgment + space templates registered in declarations; records/Π structures are computed, and inductive families are instantiated from templates; the value domain expands from two values to three (adding `TypeLevel`) |
| §4.2 `ProofStep.context`       | Certificates carry their own Γ                                                             | Removed; assumptions may come only from the real Γ, and path conditions are materialized by elaboration as Proof variables in Γ                                                                                                                 |
| §4.3 Proof functions           | `ExplicitProof(AstNodeId)`                                                                 | Proof terms; checked directly by the kernel                                                                                                                                                                                                     |
| §13 Erasure                    | Certificate erasure + witness erasure                                                      | The same discipline, extended to type/index/Proof elimination restrictions (including the singleton elimination criterion)                                                                                                                      |
| §14 Σ                          | Restricted Σ over evidence fields                                                          | Complete dependent records; data/proof fields are erased according to space                                                                                                                                                                     |
| RFC-010 Variant classification | Every field returns `Self`                                                                 | Generalized to “returns any instance of the family”; `Self` is a special case                                                                                                                                                                   |
| RFC-010 Inference discipline   | Types are self-contained, no new inference rules, expected positions flow in one direction | Adds first-order index unification; expected types/argument types may infer index variables backward; type-qualified constructors retain self-contained types (§4.4)                                                                            |
| RFC-010 Bare-name constructors | Type-qualified, no bare names                                                              | Retains the type-qualified form                                                                                                                                                                                                                 |
| RFC-011 §4.1 q                 | Type-position reference ⇒ q=0 + four-source call-site evidence                             | q becomes an erasure/ownership reading; evidence obligations move to the kernel; the `n: N` pinning rule is retained                                                                                                                            |
| RFC-011 §4.1 Derived views     | Two views + E1011/E1112 counted by q                                                       | Now take the erased q as input (§5.6)                                                                                                                                                                                                           |
| RFC-011 §1.4 Explicit filling  | Explicit type arguments                                                                    | Retained: explicit type arguments = explicit Π applications                                                                                                                                                                                     |
| RFC-009 § Quantifier wiring    | q=0 is driven by the strength declaration in RFC-011 §4.1                                  | Now driven by erasure/use analysis (§5.6)                                                                                                                                                                                                       |
| RFC-039 Stage contract         | Exhaustive enumeration of 12 stages                                                        | Adds candidate stages `CoreElaboration`/`CoreCheck`; equivalence criteria use the union of C1–C6 from 03                                                                                                                                        |
| Ruling in issue #529           | Type positions accept only compile-time values                                             | Overturned (ordinary bindings and type families); compile-time semantics of `n: N` are retained                                                                                                                                                 |

### 5.9 Interface with 027c program logic

011c provides only the **meta-logic**: Π/Σ/inductive families/universes/proof terms/erasure. 027c
provides the **program logic**:

- State, heaps, resources, observational equivalence/trace equivalence, Hoare triples, and the
  semantics of `impl ≡ ref`;
- The representation of programs as terms (deep embedding or semantic functions) is defined by 027c;
- 011c guarantees that the types required by 027c can be written: `State` records, `Hoare` type
  families, `forall`/`exists`, equality/induction;
- 027c's proof obligations enter the same kernel; there is only one proof checker, the kernel.

**Boundary**: the concrete types of `State`/`Hoare`/`Program` are defined by 027c; 011c only
guarantees that they can be represented using Π/Σ/inductive families. The 027c draft is at
`rfc/draft/027c-relation-specs.md` (delivered as P0-02 in the design outline); this document's
value-dependent quantifier capability is accepted against 027c's semantic objects.

### 5.10 Migration from HM/`MonoType`/monomorphization

**Target architecture**: one core, one semantics.

- Add a core layer: `Term`/`Type`/`Context`/`Kernel`/`Elab`; place it between the frontend and IR
  according to RFC-039's four layers;
- Source → core: elaboration; core → IR: erasure/monomorphization/lowering;
- Existing HM/`MonoType` is an **elaboration strategy and degraded representation**, with core as
  the sole semantics; there is a single criterion (when HM accepts but core rejects, report
  according to core);
- `DepFn` is a dormant seed; the core's `Π` is the authoritative representation; `MonoType::DepFn`
  is only an erased, degraded signature;
- `Refined` becomes a refinement layer (predicate + proof fields); `Struct` is extended into
  dependent records; `Enum` is extended into inductive families;
- Monomorphization: type parameters/indices are erased; q=0 is specialized; data layout follows the
  erased types; core semantics are retained;
- **Migration period**: declarations that have not been core-ified take the legacy path and are
  explicitly marked; a given set of declarations follows only one path; verification-related
  declarations must be core-ified; the goal is to remove the legacy path after every declaration has
  been core-ified. The steps for connecting core to production are A-11 through A-13 in §10.0 of the
  verification-core design outline;
- **Core and runtime code share a source**: core serves as the language for both verification and
  execution; a “second verification-only language” would cause accepted code and runtime code to
  diverge;
- **Equivalence criteria**: introduction of the core layer uses the union of C1–C6 from
  [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md)—for existing accepted programs
  not caught by inductive-family reclassification, their normalized IR snapshots and corpus diffs
  have zero drift; matches are registered as class D and their baselines regenerated in the same
  commit, and the core → IR erasure path is included in the scope of the C4 (IR shape) and C2
  (orchestration) criteria.

### 5.11 Trust base (TCB)

**Trust structure**:

| Layer                         | Contents                                                                                                          | Rationale for trust                                             | Failure consequence                                                      |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------ |
| TCB-0 Kernel                  | Type checking, defeq, universes, positivity, space, elimination restrictions                                      | Small, pure, auditable; rule tests/mutation tests               | A false proof is accepted (logical unreliability)                        |
| TCB-1 Signatures/Axioms       | Prelude, `Eq`/`Le`/`Acc`, classical axioms, SMT lemmas, external certificate rules                                | Explicitly registered, hashed, audited; fewer axioms are better | A false axiom makes the logic unreliable                                 |
| TCB-2 Elaborator              | Source → core translation (including implicit parameters, index unification, coverage and termination heuristics) | Audited/tested; the kernel checks the core terms it produces    | The source-level meaning is mistranslated (undetectable by the kernel)   |
| TCB-3 Erasure/code generation | Core → IR/machine code                                                                                            | Tested/audited; affects runtime behavior only                   | Incorrect runtime behavior; `Proved` still exits only through the kernel |

Producers (SMT/tactics/proof search) are outside the TCB: they submit candidates only; a certificate
affects `Proved` only after passing through the kernel.

**Honest declaration**:

- The numbering uses TCB-0..TCB-3; producers are outside the TCB, and the numbering is unrelated to
  RFC-039's four layers L1–L4 (compiler-stage classification);
- Kernel consistency, strong normalization, and correctness are deferred to subsequent formalization
  and audits. This document follows standard MLTT/CoC rules and additionally introduces the
  combination of “proof irrelevance + singleton elimination criterion”;
- The kernel's `space` registrations, prelude axioms, and positivity/universe checks are trust
  surfaces: the correctness of registration and rule implementation determines reliability;
- The elaborator is a trust surface for **source-level meaning**: the kernel guarantees that “the
  produced core term has that core type”; the correspondence between core terms and authors' source
  programs is the elaborator's audited responsibility. This is a trust assumption similar to Lean;
- Erasure/code generation is a trust surface for runtime correctness; logical reliability and
  compilation correctness are separate;
- The scope of “similar to Lean 4” is the trust structure: a small kernel, proof terms, and
  automation outside the kernel. Certificates are a representation added by this repository for
  untrusted producers such as SMT; Lean has no direct equivalent—its automation directly produces
  proof terms, and the kernel does not replay certificates. Maturity, performance, and ecosystem
  development are deferred;

**Measures to reduce the trust surface**:

- Test each kernel rule; adversarial tests (false proofs, universe paradoxes, negative induction,
  nontermination proofs, forged certificates, `unsat` without certificates, large elimination from
  Proof families such as `Exists`/`Or`/`Le` → `Type`);
- Mutation testing: deleting one check must make the corresponding test fail;
- Register/hash/audit axioms; separate the prelude from user libraries;
- Separate the elaborator from the kernel; the kernel can independently run hand-written core terms;
- Review the rule budget after each phase (X-06 in §10.0 of the design outline).

### 5.12 Diagnostics

Every error category provides “the violated general rule + a minimal counterexample + a fix.” The
categories are:

| Category                            | Shape                                   | Example                                                       |
| ----------------------------------- | --------------------------------------- | ------------------------------------------------------------- |
| Type mismatch                       | Expected/actual + location              | `Expected Vec(Int, 2), found Vec(Int, 1)`                     |
| Index inconsistency                 | Two indices + unification failure point | `Nat.succ(k) = 0 has no solution`                             |
| Unable to infer implicit parameter  | Candidates + explicit form              | `Cannot infer k; write Nat.succ(...)`                         |
| Universe inconsistency              | Level constraints + minimal cycle       | `i ≤ j ≤ i on Type_i`                                         |
| Positivity violation                | Constructor/field + negative position   | `Vec occurs to the left of an arrow`                          |
| Nontermination/opacity preservation | Definition + reason                     | `partial definition cannot be unfolded in a proof`            |
| Proof failure                       | Proposition + reason + missing evidence | `Unproven: ...; provide a proof function`                     |
| Erasure restriction                 | Proof elimination into Data             | `cannot eliminate Eq into Int`                                |
| Large-elimination violation         | Family + constructor count/field spaces | `Exists witness is a field; cannot recover it from the index` |
| Unable to determine space           | Type variable + expected reading        | `cannot determine space of P; instantiate or annotate`        |

Code table: type mismatches reuse E1002, refinement violations reuse E4018, and the general
`Unproven` error reuses E4023. Dedicated codes for index inconsistency, inability to infer an
implicit parameter, universe inconsistency, positivity violations, nontermination/opacity
preservation, large-elimination violations, erasure restrictions, and inability to determine space
will be registered during the implementation round under the code-allocation rules in RFC-013 §Code
Allocation (new codes are allocated according to the actual trigger surface and registered before
use); this document does not reserve code numbers in advance.

## 6. Trade-offs

### 6.1 Advantages

- **Expressivity**: 027c's relation specifications can express value-dependent quantifiers,
  `Vec`/`Eq`/`Fin`/`Le`, and program relations;
- **Trustworthiness**: a small kernel + proof terms + producers outside the TCB; `Proved` has
  exactly one exit path, the kernel's `check`;
- **Unification**: types/propositions/proofs/programs use one term language; keywords and the
  specification syntax set are retained; Σ/inductive families reuse the existing record/variant
  rules;
- **Compatibility**: the old q=0 subset is a special case; `n: N` is retained; existing accepted
  programs not caught by inductive-family reclassification retain their behavior;
- **Evolvability**: elaboration/coverage/termination/SMT are replaceable producers; the core rules
  are stable.

### 6.2 Disadvantages

- **Research-grade engineering**: elaboration, defeq, universes, inductive families, erasure,
  performance, and error messages;
- **A larger kernel**: dependent type checker + universes/positivity/erasure + axiom library; high
  auditing cost;
- **Migration risk**: coexistence of HM/`MonoType`/monomorphization with core produces dual
  semantics during migration; the constraint is “a given set of declarations follows only one path”;
- **Learning cost**: inductive families/index unification/universes are advanced rules; the basic
  specification surface is retained, but library authors must master them;
- **Maturity gap**: formal proofs and Lean's ecosystem/performance remain future work; this document
  completes only the alignment of trust structure;
- **Restricted large elimination**: large elimination from Proof families is admitted only for
  families satisfying the singleton elimination criterion (§5.7); type-level elimination of
  `Exists`/`Or`/`Le` must instead use indices + `Eq` constraints, or the indexed `ExistsI` form
  (§4.6); `And(P,Q)` is admitted when P/Q are Proof.

### 6.3 Risk mitigation

- Separate the kernel from the elaborator; test the kernel independently;
- Start with a small core (Π/Σ/Nat/Eq/`Vec`) + a prototype, then expand;
- Explicitly mark `legacy` during migration; verification declarations must use core;
- Review the rule budget; prioritize error messages;
- Audit axiom/space registrations; use mutation testing; include the singleton elimination criterion
  in kernel rule tests;
- Defer performance work; prioritize correctness.

## 7. Alternatives

| Alternative                     | Approach                                                                        | Boundary                                                                                            |
| ------------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Retain the issue #529 ruling    | Types depend only on compile-time values + shallow verification-layer embedding | Expressive range is limited to compile-time-constant type families; proofs remain certificate steps |
| Singleton types (route 1)       | `n: N` singleton + value-level witness                                          | Expressive range is limited to singleton dependency; `Vec(n)`/inductive families are out of scope   |
| Existential packaging (route 2) | `Vec` packages its length into a value                                          | The length enters the value; type-level length guarantees are lost                                  |
| New top-level RFC-040           | Start a separate core RFC                                                       | Overlaps authoritatively with 011; D9 in the design outline has ruled that 011c is the destination  |
| External proof assistants       | Export to Coq/Lean                                                              | Two languages/toolchains; accepted code and proofs diverge                                          |
| Library encoding only           | Simulate dependent types with records/functions                                 | Lacks inductive-family/universe/erasure discipline; the kernel cannot check proof terms             |

## 8. Implementation Strategy

### 8.1 Phases

| Phase | Contents                                                                                                              | Deliverables                                                         |
| ----- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| A0    | Core terms/judgments/context; kernel prototype for hand-written core terms (Π/Σ/Nat/Eq)                               | Independently runnable kernel + rule tests                           |
| A1    | Inductive families/recursors/positivity/index unification/coverage                                                    | `Vec`/`Fin`/`Le` pass                                                |
| A2    | Elaboration (bidirectional/metavariables/universes/implicit parameters/q revision)                                    | Existing surface subset → core                                       |
| A3    | Erasure/code generation/runtime representation                                                                        | End-to-end `Vec`/`append` (including length-preservation proof term) |
| A4    | Migration from HM/`MonoType`/monomorphization; legacy isolation                                                       | One path per declaration                                             |
| B     | Basic usability (generic constraints/record patterns); destinations of GATs/conditionals/type families/Σ are in §4.10 | B-01..B-05 (design outline §10.0)                                    |
| C     | Verification prototype (obligations/kernel skeleton/three rules/type-leak)                                            | C-01..C-04 (design outline §10.0)                                    |

A0–A4 correspond to A-01..A-10 (P0.5/P0.6) in §10.0 of the design outline: A0 ≈ A-01..A-03, A1 ≈
A-07/A-09, A2 ≈ A-04, A3 ≈ A-08, and A4 ≈ A-05. The identifiers B-01..B-05, C-01..C-04, and X-06
likewise come from §10.0 of the design outline.

### 8.2 Dependencies

- Depends on RFC-010's declaration/variant/pattern syntax; 011c requires an **extensibility
  revision** to RFC-010: `Self` → family instance (`Self` remains a special case); constructor
  applications gain first-order index unification, allowing index variables to be inferred backward
  from expected types/argument types; type-qualified constructors retain self-contained types, and
  the remaining one-way inference-flow rules are revised one by one according to the table in §5.8
  (§4.4);
- Depends on RFC-011's q/value dependency/generics; 011c requires revisions to the q rules and
  derived-view/E1011/E1112 counting rules in RFC-011 §4.1 (§5.6); explicit filling in §1.4 is
  retained;
- Depends on RFC-027's kernel/signature/certificate/`Assert`; 011c requires revision of the `check`
  signature, `space` (two values expanded to three + templates), deletion of `ProofStep.context`,
  and revision of the `CheckVerdict` naming in 027 (§5.8);
- Depends on RFC-039's stages/obligation ledger/cache; adds candidate stages
  `CoreElaboration`/`CoreCheck`, and equivalence criteria use the union of C1–C6 from 03 (§5.10);
- Reviewed in the same batch as 027c: 011c provides the core and 027c provides program logic; the
  027c draft has been written (P0-02 in the design outline), and both drafts are reviewed together;
- With RFC-009/009a: q/ownership/resources are wired into erasure and borrowing layers, while the
  core type rules retain only the q reading; the RFC-009 §Quantifier Wiring statement is revised in
  the same commit (§5.6).

### 8.3 Risks

| Risk                                                              | Impact                                               | Mitigation                                                                                                                                                                          |
| ----------------------------------------------------------------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dual semantics (HM vs core)                                       | Two conclusions for the same program                 | One path per declaration; explicit legacy markers; verification must use core                                                                                                       |
| Elaboration complexity                                            | Error messages/performance/acceptance rate           | Start with a small core; bidirectional + metavariables; test corpus; errors first                                                                                                   |
| Index unification/coverage                                        | False rejection/undecidability                       | First-order constructor form; conservative rejection; kernel backstop                                                                                                               |
| Universe inference                                                | Unsolvability/performance                            | Level metavariables + constraints; conservative generalization; errors include cycles                                                                                               |
| Erasure errors                                                    | Runtime errors                                       | Erasure-pass tests/audits; separation from logical trust                                                                                                                            |
| Compatibility-breaking migration                                  | Existing code behavior changes                       | Existing accepted programs not caught by inductive-family reclassification retain their behavior; matches receive class-D registration and baseline regeneration in the same commit |
| Performance                                                       | Slow compilation                                     | Defer NBE/caching/incremental work; prioritize correctness                                                                                                                          |
| Drift in inductive-family classification of existing declarations | Record/rejection becomes inductive family/acceptance | Scan the entire repository and std before implementation; register each class-D behavior change; regenerate baselines in the same commit                                            |
| Restricted large elimination from Proof families                  | Type-level existence/disjunction requires rewriting  | Singleton elimination criterion; indexed + `Eq`-constrained alternatives enter the prelude                                                                                          |

### 8.4 Acceptance and metrics

- Kernel soundness: zero false accepts under adversarial/mutation testing; every rule has positive
  and negative examples; the adversarial checklist is in §11.1 of the design outline, with this
  document adding the families for large elimination from Proof families and unknown space;
- Type precision: type-leak audit classification failures reach zero or are registered;
- End to end: `Vec/append`, `head`, symmetry/transitivity of `Eq`, and the `Money` specification
  pass kernel checking;
- Gates: `cargo fmt`/`clippy`/tests/docs; baselines in the same commit;
- Metrics: specification line count, automatic proof rate, verification time, and error rate;
  acceptance metrics are defined by this section, and expression complexity is not among them.

## 9. Open Questions

| #   | Question                                     | Options                                                                                                        | Recommendation                                                                                                              | Requires a ruling   |
| --- | -------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------- |
| Q1  | Should universe levels be exposed in syntax? | Implicit/explicit `Type n`                                                                                     | Implicit; retain the keyword set                                                                                            | No (implementation) |
| Q2  | proof irrelevance                            | Kernel rule/axiom/defer                                                                                        | **Ruled**: kernel rule + `space` guard + singleton elimination criterion (§5.4, §5.7)                                       | No (already ruled)  |
| Q3  | User-defined Proof inductive families        | Allow/prelude only                                                                                             | v1 supports only the prelude (`And`/`Or`/`Exists`/`ExistsI` in §4.6 are prelude types); users use records/`Assert`          | Yes (scope)         |
| Q4  | Runtime singleton `n: N`                     | Compile-time restriction/runtime singleton                                                                     | v1 restricts this to compile time; runtime singletons are deferred                                                          | Yes (compatibility) |
| Q5  | q polymorphism                               | Declaration-level q/call-site q                                                                                | v1 uses declaration-level q; polymorphic q is deferred                                                                      | No (implementation) |
| Q6  | Scope of index unification                   | First-order/arithmetic                                                                                         | First-order constructor form                                                                                                | No (implementation) |
| Q7  | Mutual recursion/well-founded recursion      | Structural/`Acc`/measure                                                                                       | v1 supports structural recursion; the singleton elimination criterion already covers `Acc` (§5.7), and the rest is deferred | Yes (scope)         |
| Q8  | Coinduction/quotients/classical logic        | Core/axiom                                                                                                     | Outside core scope; register axioms                                                                                         | Yes (scope)         |
| Q9  | Elaborator trust                             | Audit/LCF certificate                                                                                          | Audit + kernel checking of core terms; LCF deferred                                                                         | Yes (trust surface) |
| Q10 | SMT proof format                             | Alethe/registered rules                                                                                        | Registered rules + adapter; determined by the 027 revision                                                                  | Yes (027 scope)     |
| Q11 | K/reflection for `Eq`                        | Axiom route                                                                                                    | K follows the registered-axiom route; introduce it when needed                                                              | Yes (logic)         |
| Q12 | Code-generation/performance target           | Interpreter/IR/LLVM                                                                                            | Start with IR/interpreter; LLVM later                                                                                       | No (implementation) |
| Q13 | Core integer representation                  | Binary natural numbers / kernel literals + arbitrary-precision implementation / machine integers + bit vectors | Pending ruling (§5.6); an arithmetic decision procedure does not enter the core                                             | Yes (scope)         |
| Q14 | How q is determined                          | Implementation-body use analysis / signature declaration with use-analysis verification                        | Pending ruling (§5.6): the former makes exported signatures and runtime layout depend on the implementation body            | Yes (compatibility) |

## 10. Appendix

### 10.1 Core syntax (summary)

```text
Term ::= x | c | Type_i | Π (x : Term) . Term | λ (x : Term) . Term
       | Term Term | { field : Term, ... } | Term . field
       | D (index, ...) | D.c (Term, ...) | match Term { case ... }
```

```text
Γ ::= · | Γ, x : T
Judgment ::= Γ ⊢ t : T | Γ ⊢ T : Type_i | Γ ⊢ T : σ | Γ ⊢ t ≡ u : T | Γ ⊢ D ok
σ ::= Data | Proof | TypeLevel
```

### 10.2 Terminology

| Term                            | Meaning                                                                                                                                          |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| space                           | The Data/Proof/TypeLevel purpose reading; controls erasure and elimination; templates are instantiated by arguments                              |
| space template                  | The space rule registered for an inductive-family declaration: constant (`Vec`/`Eq`) or parameterized (`And`/`Or`)                               |
| Singleton elimination criterion | At most one constructor, and every non-Proof field can be recovered from an index; the condition admitting large elimination from Proof families |
| Large elimination               | A recursor whose motive result is `Type` (large elimination)                                                                                     |
| Recursor                        | The eliminator `D.rec` of an inductive family; cases carry induction hypotheses for recursive fields; ι reduction                                |
| Index unification               | Solving free index variables from the expected type/argument types when applying a constructor; first-order constructor form                     |
| Constructor free variable       | A variable not bound in a constructor field type (such as `k` in `Vec.cons`); implicitly universally quantified                                  |
| Opaque constant                 | A definition the kernel keeps opaque; equivalent to an axiom and referenceable only after registration                                           |
| TCB-0..TCB-3                    | Trust-base layers: kernel / signatures / elaborator / erasure; producers are outside the TCB                                                     |

The definitions of Π, Σ, inductive families, proof terms, defeq, erasure, and elaboration appear in
§13.1 of the design outline; this document registers only new terminology.

### 10.3 Clause crosswalk with existing RFCs

The crosswalk for the ruling in issue `#529` and the clauses of RFC-010/011/027/039/009 is in the
revision table in §5.8; this appendix lists only rules newly added or removed by this document:

| Category            | Contents                                                                                                                                                    |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| New rules           | Implicit universal quantification of constructor free index variables (§4.4); space templates and three-value readings (§5.1)                               |
| Removed restriction | Type positions accept only compile-time values (the ruling in issue #529, §2.3)                                                                             |
| Superseded clauses  | RFC-010 variant classification, RFC-010 inference discipline, RFC-011 §4.1 q and derived views, RFC-027 §4/§4.1/§4.2, and RFC-009 §Quantifier Wiring (§5.8) |
| Retained clauses    | `n: N` singleton pinning, explicit type arguments, `Assert`/`IsTrue`, and RFC-010 type-qualified constructors (§4.7, §5.6, §5.8)                            |

### 10.4 Example index

- `Vec`/`append`/`head`: §4.4, §4.8, §5.3;
- `Eq`/`refl`/`J`: §4.4, §5.3;
- `Fin`/`Le`: §4.4;
- `Sigma`/`Exists`/`And`/`Or`: §4.3, §4.6;
- `Money`/`TotalOptEquiv`: §4.7, §4.8;
- Projectile momentum: §4.8;
- `n: N`: §4.7, §5.6.

## 11. Lifecycle and Destination

This document is a **draft**. After approval:

- Move it to `rfc/review/`, and update the RFC index and `TRACKING.md` (generated by a script);
- Review it in the same batch as 027c (the 027c draft has already been written); land the
  corresponding revisions to RFC-010/011/027/009 in those documents;
- Use the present tense to state design rules; after implementation is complete, add the
  implementation status and PR;
- The clauses take effect after the RFC is accepted; SPEC is synchronized afterward; this document's
  dependency chain points upward only (RFC → SPEC).

## 12. References

- Lean 4: _Theorem Proving in Lean 4_; Lean 4 kernel (dependent type checker, `Prop`, universes,
  singleton elimination).
- Coq: _Certified Programming with Dependent Types_ (CPDT); `Prop`/`Set`/`Type`, proof irrelevance,
  singleton elimination.
- Agda: _Programming Language Foundations in Agda_; inductive families, GADTs, coverage.
- Idris 2: quantitative type theory (QTT); a reference for q=0/1/ω and erasure.
- A. Chlipala, _Formal Reasoning About Programs_; Hoare/relation semantics (027c background).
- [RFC-010 Unified Type Syntax](../accepted/010-unified-type-syntax.md),
  [RFC-011 Generic Type System](../accepted/011-generic-type-system.md),
  [RFC-027 Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md),
  [RFC-039 Compiler Architecture](../accepted/039-compiler-architecture.md).
- [RFC-009 Ownership Model](../accepted/009-ownership-model.md),
  [RFC-009a Borrowing Proof Pipeline](../accepted/009a-borrow-proof-pipeline.md) (q/ownership
  wiring).
- [RFC-013 Error Code Specification](../accepted/013-error-code-specification.md) (§Code
  Allocation),
  [RFC-027a Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md),
  [RFC-010b Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md).
- [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md) (equivalence criteria C1–C6 and
  semantic-correction routing).
- [Design outline verification.md](../../dev/design/verification.md) (§2.0 Core, §2.8 Domain
  Examples, §4.9 Kernel Form, §5.1a Rule Budget, §9.9 Carrier, §10.0 WBS Identifiers, §11.1
  Adversarial Checklist, §13.1 Terminology).
- issue #529 (three routes to dependent types and the ruling that “type positions accept only
  compile-time values”), #535 (defeq kernel), #536 (Σ records), #603 (this document).
