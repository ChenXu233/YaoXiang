---
title: 'RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)'
status: 'Draft'
author: 'Chenxu'
created: '2026-12-06'
updated: '2026-12-08'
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
> **Same-batch review**: Sub-RFC-027c (relational specifications; draft pending). The division of
> labor is as follows: 011c provides the core type theory for the language and proof terms, while
> 027c provides program logic and relational semantics.
>
> **Status**: Draft. This document defines the core rules and trust boundary; consistency, strong
> normalization, and kernel correctness are deferred to subsequent formalization and auditing.
> Implementation proceeds along tracks A/B/C of the design outline.

## 1. Summary

This RFC extends YaoXiang's type core from “HM inference + compile-time value dependency” to a
**complete Π/Σ**: dependent functions, dependent records (Σ), inductive families, universes,
definitional equality, proof terms, elaboration, termination/positivity checking, and erasure.

The extension preserves the existing keywords and specification surface. The three existing
specification rules—`Name: Type = { ... }` for naming types/type families, proofs are functions
returning proposition types, and preconditions = parameter types while postconditions = return
types—remain unchanged; what changes is their **interpretation**:

- The type of an ordinary function parameter may depend on a runtime value
  (`(n: Nat) -> Vec(T, n)`), provided the value is known at runtime;
- Later fields of a record may depend on earlier fields; Σ is this form of record and retains the
  record syntax;
- Function-typed fields in variant declarations may return **any instance of a family**; this is an
  inductive family and retains the variant syntax;
- Propositions remain types, and proofs remain terms; the kernel changes from a “step replayer” into
  a dependent type checker;
- `q ∈ {0, 1, ω}` is downgraded to an **erasure/ownership reading**; compile-time evidence
  obligations are replaced by the kernel's proof obligations.

The **trust structure** is similar to Lean 4: a small kernel checks core terms, while elaboration,
coverage checking, termination heuristics, and SMT/tactics are producers outside the TCB; the sole
exit for `Proved` is the kernel's `check`. This document codifies that structure; maturity parity is
deferred to subsequent work.

## 2. Motivation

### 2.1 Three limitations of the current system

**Limitation one: types may depend only on compile-time-known values.** RFC-011 §4.1 treats a
“reference in a type position” as a strength declaration, yielding `q=0` (a compile-time value
erased at runtime), followed by a four-source evidence check at the call site. This design makes
`Array(T, N)` and `Matrix(T, Rows, Cols)` available while preventing “types depending on runtime
values”: when `y` in `f(y)` is a runtime value, the old rules can only reject it (the ruling in
issue #529, with provisions in RFC-011 §4.1 and RFC-027 §3.4), or require the author to turn `y`
into a compile-time constant.

**Limitation two: Σ is only a restricted form of “record + evidence field.”** RFC-027 §14 already
allows record fields to refer to preceding fields and uses the `space=Proof` criterion to erase
evidence fields. However, the `P` in `w: P(v)` is limited to registered proof families, so field
types are not yet arbitrary dependent types; the **data** portion of Σ (`snd: B(fst)`, where `B` is
a runtime-indexed type family) is not yet a first-class type.

**Limitation three: proofs are certificate steps or Bool executions, not yet proof terms.** The
`Certificate` in RFC-027 §4 is a transitional form: an external producer hands over steps and the
kernel replays them. Its expressive range is limited to first-order derivations, while
dependent-type proofs such as “for every `n`, `append` on `Vec(T, n)` preserves length” remain
outside that range; Bool-valued proof functions are merely interpreter executions during migration,
and their trust assumptions have not yet been encoded in the type system.

### 2.2 Why a complete Π/Σ is necessary

The verification layer aims to **accept code written by AI/LLMs/humans**, with **independently
checkable proofs** as the criterion. This requires:

1. **Value-dependent quantifiers**: 027c's relational specifications need to express
   `forall n: Nat, Vec(T, n) -> ...` and `forall s: State, {P(s)} c {Q(s)}`. These quantifiers
   exceed the expressive range of type families with only compile-time-constant parameters.
2. **Proof terms**: propositions = types and proofs = terms, with the kernel checking proofs under
   the same rules used to check terms such as `add(a, b): Int`. Certificates remain reserved for
   external lemma/axiom libraries.
3. **Inductive families**: `Vec`, `Eq`, `Fin`, `List`, and `Le` are everyday vocabulary in
   specifications and proofs; enums/records are proper subsets of them, while “length,” “index,” and
   “induction hypothesis” remain outside the current expressive range.
4. **Erasure discipline**: proofs, types, and indices are erased from the runtime layout; otherwise
   “verification” would alter program behavior and compromise the credibility of acceptance results.
5. **A unified term world**: types, propositions, proofs, programs, and resources share one set of
   terms; otherwise every new verification feature requires constructing a second language (the
   discipline in RFC-027 §4).

### 2.3 Relationship to existing rulings

- **The ruling in issue #529** (provisions in RFC-011 §4.1 and RFC-027 §3.4) concluded that “types
  do not depend on runtime values”; this RFC overturns that conclusion. The reason is that the
  verification layer needs a complete Π/Σ, and ordinary bindings and type families must be able to
  depend on runtime values. #529 reserved Π/Σ as an end state, and this RFC follows that path. The
  compile-time singleton semantics of `n: N` are retained (§4.7).
- **#529** laid out three routes for dependent types (singleton/existential packaging/complete Π/Σ);
  this RFC takes the third route, with §7 describing the boundaries of the first two.
- **#535 / #536**: the `defeq` kernel and the restricted implementation of Σ records have landed;
  this RFC extends them to the complete form.
- **RFC-011**: 011 retains the **surface** and examples of generics/value dependency, while 011c
  carries the core. The q=0 call-site evidence in 011 §4.1 is replaced in 011c by proof obligations
  (§5.6), requiring a revision to RFC-011.
- **RFC-027**: 027 retains the three-valued `CheckVerdict`, `LogicSignature`, and the producer trust
  model; 011c extends the object checked by the kernel from `Certificate` steps to proof terms,
  while certificates remain in use for external lemma/axiom libraries (§5.8).

### 2.4 Non-goals

- The specification keyword set remains unchanged (`theorem`/`requires`/`ensures`/`Prop`/`by` and
  the rest are all absent);
- The verification layer and programs use the same terms and file extensions; the translation
  pipeline for exporting to Coq/Lean is subsequent work;
- Program logic and relational semantics are carried by 027c;
- Number theory, arithmetic decision procedures, units, and physical libraries: the core provides
  only `Nat`/`Int` and the reductions of `add`/`mul` for indices; widening, overflow, arithmetic
  lemmas, and domain-library proofs enter `LibraryRef`/P7;
- Tactic languages, SMT proof producers, and IDEs belong to the implementation phase;
- Kernel formal verification and maturity parity with Lean 4 are subsequent work.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal           | Criterion                                                                                                                                                      |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressiveness | Can express `Vec`, `Eq`, `Fin`, `Le`, `Sigma`, and `Exists`, and prove that `append` preserves length and that `head` requires non-emptiness                   |
| Trustworthy    | The kernel is small, pure, and auditable; the sole exit for `Proved` is the kernel; `unsat`/tactics are outside the TCB                                        |
| Checkable      | Proofs are core terms checked by the kernel according to the rules; the criteria use only core terms                                                           |
| Compatible     | Existing valid programs not classified as inductive families retain their behavior; the old q=0 subset is a special case; the semantics of `n: N` are retained |
| Diagnosable    | Errors provide the “general rule + minimal counterexample + remedy”; the shapes are in §5.12                                                                   |
| Evolvable      | Core rules are separated from elaboration; rule changes go through an RFC; heuristics remain in elaboration                                                    |

### 3.2 Rule budget

**The syntax rule set in this document remains unchanged.** The syntax surface does two things, with
two additional elaboration/kernel rules:

1. **Generalize an existing declaration rule**: the return type of a variant field is generalized
   from “must be `Self`” to “may be any instance of the family”; this is the inductive family in
   §4.4. `Self` is a special case.
2. **Remove a restriction**: type positions allow only compile-time values (the ruling in issue
   #529). Once removed, ordinary bindings may depend on runtime values; the compile-time singleton
   semantics of `n: N` are retained.
3. **Add an implicit quantification rule for index variables**: unbound free variables in
   constructor field types are implicitly universally quantified as index variables, and constructor
   applications infer them through unification (§4.4, §5.6).
4. **Add a space template rule**: the usage reading of a family application is instantiated from the
   template registered by its declaration; the `space` reading expands to `Data`/`Proof`/`TypeLevel`
   (§5.1).

The rule-budget gate is answered point by point below:

| Question                                                                   | Answer                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added, and which old rule was removed?                      | Added two rules (implicit quantification of index variables and the space template); the syntax rule set remains unchanged; removed the restriction that type positions accept only compile-time values; q=0 call-site evidence is replaced by kernel proof obligations |
| Is this merely a local desugaring of existing rules?                       | Yes: Σ = dependent record; inductive family = generalization of the variant rule; Π = dependent interpretation of the existing function type; the term language remains unique                                                                                          |
| Can three cross-domain examples be written?                                | Yes: §4.8 provides three—shopping cart (business), `Vec/append` (data structure), and projectile (physics); the four examples in §2.8 of the design outline use the current syntax and serve only as background                                                         |
| What is the prediction cost for new users/AI?                              | The basic specification surface is preserved (three rules + two conventions); advanced rules (inductive families, universes, q) are isolated, so writers of business specifications need not memorize them                                                              |
| Can an error be stated in one sentence as a general rule + counterexample? | Yes: §5.12 provides the shape for each error category                                                                                                                                                                                                                   |

**Known costs**:

- The type theory requires research-grade engineering: elaboration, defeq, universes, inductive
  families, erasure, performance, and diagnostics are long-term work;
- The kernel becomes larger: a dependent type checker + defeq + universes/positivity/erasure + an
  axiom library;
- Existing HM/`MonoType`/monomorphization must migrate; coexistence of two semantics is the largest
  risk (§8.3);
- “Complete” and “mature” are different things: Lean 4's kernel has undergone years of auditing and
  formal research, whereas this RFC aligns only the trust structure.

## 4. Proposal

### 4.1 One term world

The core has only one term language. Types, propositions, proofs, and programs are all terms; `Type`
is the universe of terms, and `space` is a term's **usage reading** (Data/Proof/TypeLevel); there is
only one family of universes, `Type_i`.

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
variable of Proof type; Γ has only one channel for variable bindings (a revision to RFC-027 §4.2,
§5.8).

### 4.2 Π: dependent functions

The existing function type `(x: A) -> B` is already in the syntax; this RFC changes only its
interpretation:

- When `B` does not mention `x`, it is an ordinary function type;
- If `B` mentions `x`, then `x` may be a runtime value; `B(x)` is a dependent type;
- Type parameters `(T: Type)` remain implicit and erased, ordinary value parameters are explicit,
  and explicit type arguments remain legal (`f(Int)(x)` is an explicit Π application, i.e. the
  explicit filling in RFC-011 §1.4);
- The result type of an application `f(a)` is `B(a)`; `a` may be a runtime term;
- β/η are definitional equality rules (§5.4).

```yaoxiang
# Existing form: the return type does not depend on the parameter
add: (a: Int, b: Int) -> Int = a + b

# New interpretation: the return type depends on the parameter
replicate: (T: Type, n: Nat, x: T) -> Vec(T, n) = ...
```

`n` is a runtime parameter, and `replicate(3, x)` has type `Vec(T, 3)`. The old system required `n`
to be a compile-time constant because it appeared in a type position; 011c removes that requirement.

### 4.3 Σ: dependent records

Σ is the dependent form of a record and retains the record syntax:

```yaoxiang
Sigma: (A: Type, B: (A) -> Type) -> Type = {
    fst: A,
    snd: B(fst),
}
```

- Later fields may refer to earlier fields; this generalizes the existing rule in RFC-027 §14: the
  type of `snd` is `B(fst)`, and `fst` may be a runtime field;
- Construction: `Sigma(A, B)(a, b)`; projections: `p.fst`, `p.snd`;
- Pair construction retains the record construction syntax, and the `Σ` keyword remains absent;
- The tuple `(T, U)` remains unchanged;
- If `B(a)` is in Proof space, `snd` is a proof field and is erased according to §5.7; if `B(a)` is
  Data, `snd` is a runtime field.

`Sigma` is Data (it carries a witness); logical existence uses the prelude's `Exists` (Proof, with
the witness erased):

```yaoxiang
Exists: (T: Type, P: (T) -> Type) -> Type = {
    pack: (w: T, p: P(w)) -> Self,
}
```

The two have the same payload shape (witness + proof) but different usage readings: values of
`Sigma` may be projected as data, whereas values of `Exists` are used only for proofs and the
witness may be eliminated only within Proof space (the elimination restriction in §5.7). In v1, the
sole user-facing way to express an existential proposition is the prelude's `Exists`; user-defined
Proof records carrying witnesses must be registered (Q3).

### 4.4 Inductive families: generalization of the variant rule

The existing variant rule (RFC-010) requires that all fields of the type body be function types
whose return types become `Self` after substitution. 011c generalizes this to:

> **All fields of the type body are function types; every field's return type is an application of
> the current family at some index expression. If this holds, all fields are promoted to
> constructors; otherwise, the entire declaration is a record.**

`Self` is a special case of “an application of the family to its header parameters.” There is only
one new elaboration rule:

> **Unbound free variables in constructor field types are implicitly universally quantified as index
> variables; constructor applications infer them through unification.**

This rule is part of the variant rule; the GADT form retains the existing syntax, and
`forall`/`where`/`data` remain absent.

```yaoxiang
# Natural numbers: no index; the constructor returns Self
Nat: Type = {
    zero: () -> Self,
    succ: (pred: Nat) -> Self,
}

# Length-indexed vectors: constructors return different instances of the family
Vec: (T: Type, n: Nat) -> Type = {
    nil: () -> Vec(T, 0),
    cons: (head: T, tail: Vec(T, k)) -> Vec(T, Nat.succ(k)),
}

# Bounded natural numbers: Fin(0) has no constructors; Fin(succ(k)) has two
Fin: (n: Nat) -> Type = {
    fzero: () -> Fin(Nat.succ(k)),
    fsucc: (Fin(k)) -> Fin(Nat.succ(k)),
}

# Equality: refl is at (a, a)
Eq: (T: Type, a: T, b: T) -> Type = {
    refl: () -> Eq(T, a, a),
}

# Less than or equal: le_n is at (a, a), le_s is at (a, succ(k))
Le: (a: Nat, b: Nat) -> Type = {
    le_n: () -> Le(a, a),
    le_s: (Le(a, k)) -> Le(a, Nat.succ(k)),
}
```

`k` is a free index variable in `Vec.cons`, `Fin.fzero`, and `Le.le_s`; constructor applications
unify it from the expected type/argument type. In `Vec(Int, 3).cons(head, tail)`, `k=2` is inferred
from `tail: Vec(Int, 2)` and the result index `Nat.succ(k)=3`.

The **scope of index unification** (§5.3) is first-order and constructor-form. `Nat.succ(k)`, `0`,
variables, and **reductions** of `add`/`mul` may participate; `k + 1` is written as `Nat.succ(k)` to
preserve constructor form. This keeps unification decidable and errors explainable.

### 4.5 Universes

`Type` remains the only visible universe name:

- Internally, there are `Type_0 : Type_1 : Type_2 : ...`, which are cumulative (`Type_i ⊆ Type_j`,
  `i ≤ j`);
- Source-level `Type` unfolds to a fresh level variable (universe metavariable); `Type: Type` is
  rejected at the same level;
- At source level, only `Type` is written; the level is inferred/generalized by elaboration;
- The level of Π/Σ/inductive families is the upper bound of the parameter and field levels; it is
  predicative;
- When level constraints cannot be solved, report “universe inconsistency” + a minimal
  counterexample; `Type: Type` is rejected at the same level.

```yaoxiang
Point: Type = { x: Float, y: Float }   # Point : Type_0
List: (T: Type) -> Type = { ... }      # List : Type_0 -> Type_0
```

### 4.6 Propositions and proof terms

- A proposition = a type; a proof = a term of that type. This is RFC-027's existing mental model,
  which 011c implements in the kernel.
- The following connectives are provided by the prelude, while the keyword set remains unchanged:

```yaoxiang
# Void/Never are carriers for True/False, respectively (RFC-011 "Never and Void" subsection)
And: (P: Type, Q: Type) -> Type = { pair: (P, Q) -> Self }
Or: (P: Type, Q: Type) -> Type = { inl: (P) -> Self, inr: (Q) -> Self }
Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }
```

`And`/`Or`/`Exists`/`ExistsI` are prelude types; user-defined Proof inductive families are
registered within the v1 scope defined by Q3.

- The usage readings of `And`/`Or`/`Exists` are instantiated from the **space template** registered
  by their declarations (§5.1): `And`/`Or` are registered as the “join of the argument spaces”; when
  `P` and `Q` are both Proof, they are Proof; if either is Data, `And` is a data product and `Or` is
  a data sum. `Exists` is registered as Proof (the witness field is erased).
- **Two forms of existential proposition (division of labor)**:

  ```yaoxiang
  # Hidden witness: for proofs only; rec can only eliminate into Proof
  Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }

  # Witness in index position: the constructor field contains only p : P(w) (P(w) is Proof) ⇒ the singleton elimination criterion permits it ⇒ rec may perform large elimination into Type
  ExistsI: (T: Type, P: (T) -> Type, w: T) -> Type = { mk: (p: P(w)) -> Self }
  ```

  - `Exists`: the witness is hidden in a field and erased; the index cannot recover the witness, and
    `rec` may eliminate only into `Proof` (the singleton elimination criterion in §5.7). This is
    suitable when only a proof is needed and a type will never be extracted.
  - `ExistsI`: the witness is moved into an index position; when `P(w)` is Proof, every field of
    `mk` is in Proof space, so the family satisfies the singleton elimination criterion and `rec`
    may perform large elimination into `Type`. This is suitable when a type must be computed from an
    existential proposition, such as type-level existence or existence of a length/dimension.
  - The cost is that the witness must be written into the type and signature, so specifications must
    state it explicitly; in exchange, proof irrelevance and large elimination coexist.

- `Eq` is an inductive family in Proof space; `refl` is its sole constructor; `J` is supplied as a
  recursive eliminator (§5.3).
- `Assert`/`IsTrue` retain the semantics in RFC-011 §4.3: `true → Void`, `false → Never`; they are
  in Proof space. When a Boolean condition is unknown at runtime, RFC-027 §11's dispatch applies
  (compile-time decision/runtime check/proof obligation).
- `Void`/`Never` are degenerate types: `Never` has no constructors and may eliminate into any space
  (ex falso); `Void` has exactly one constructor with no fields and likewise may eliminate into any
  space. Both satisfy the elimination restrictions in §5.7. The subtyping reading `Never <: T`
  (RFC-011) is implemented in the core by that elimination rule, and SPEC is synchronized
  accordingly.
- **Propositions and data share `Type_i` (already ruled)**: there is only one universe, and `space`
  is the usage reading; erasure and elimination restrictions rely on `space` (Proof/TypeLevel) and
  the discipline in §5.7. Formulations of `Prop` in design outline A-08, §10.2a, §10.2b, and §13.1
  are changed to `space` in the same commit.

### 4.7 Specification surface: the three rules remain

The specification surface still consists of only three rules + two conventions (design outline
§5.1a):

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function returning a proposition type;
3. Preconditions = parameter types; postconditions = return types.

The specification surface's keyword set is identical to 011/010/027
(`theorem`/`requires`/`ensures`/`invariant`/`by`/`Prop` are all absent). The compile-time singleton
semantics of `n: N` are retained: when `N` is a compile-time value, `n: N` remains a singleton type
(pinned by RFC-011 §4.1); when `N` is a runtime value, write an ordinary dependent type
(`(n: Nat) -> ...`) or `n: Nat` + an equality proposition, and singleton types remain compile-time
restricted. This boundary is v1's compatibility commitment; runtime singletons are the open question
Q4.

```yaoxiang
Money: Type = { amount: Int, currency: Currency }
TotalOptEquiv: (cart: Cart) -> Type = { ... }
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }

# Preconditions = parameter types; postconditions = return types
g: (x: Positive(x)) -> Int = ...
f: (x: Int) -> (r: NonNegative(r)) = ...
```

### 4.8 Three cross-domain examples

**Business (shopping-cart total)**: `TotalOptEquiv` is a proposition type, and `total_opt_equiv` is
a proof function; the relationship between the implementation and the reference implementation is
defined by 027c, while 011c guarantees only that the type can be expressed and the proof term can be
checked.

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    total_eq: Eq(total(cart), total_ref(cart)),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = ...
```

**Data structure (`Vec/append`)**: types are specifications—the return type of `append` carries
`add(n, m)`; length preservation is borne by a proof term (structural induction on `n`, using the
recursive eliminator's induction hypothesis), which the kernel checks.

```yaoxiang
append: (T: Type, n: Nat, m: Nat) ->
    ((xs: Vec(T, n), ys: Vec(T, m)) -> Vec(T, add(n, m))) = ...
```

`add`/`mul` are provided by the prelude (`add: (Nat, Nat) -> Nat`, structurally recursive and
transparent), and their reductions participate in index unification (§5.3).

**Physics (projectile horizontal momentum)**: the state record carries refinement fields; the
postcondition of `step` is a momentum-conservation proposition. The numerical/unit libraries are in
P7; 011c provides only dependent types and proof terms.

```yaoxiang
Projectile: Type = {
    x: Float, y: Float,
    vx: Float, vy: Float,
}
HorizontalMomentumConserved: (s0: Projectile, s1: Projectile) -> Type = {
    momentum_eq: Eq(s0.vx, s1.vx),   # mass normalized to 1; in the general case, write Eq(mul(m, s0.vx), mul(m, s1.vx))
}
StepResult: (s: Projectile) -> Type = {
    next: Projectile,
    h: HorizontalMomentumConserved(s, next),
}
step: (s: Projectile) -> StepResult(s) = ...
```

All three examples use only the three specification rules; the keyword set is identical to
011/010/027.

### 4.9 Compatibility with the existing syntax

| Existing form                                                                                                               | After 011c                                                                                                                                                                    |
| --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Point: Type = { x: Float, y: Float }`                                                                                      | Retained (record)                                                                                                                                                             |
| `Option: (T: Type) -> Type = { some: (T) -> Self, none: () -> Self }`                                                       | Retained (variant; returning Self is a special case)                                                                                                                          |
| `Array(T, N)`, `Matrix(T, Rows, Cols)`                                                                                      | Retained (compile-time value dependency is a special case)                                                                                                                    |
| `factorial: (N: Int) -> (k: N) -> Int`                                                                                      | Retained (`n: N` is a compile-time singleton; q=0)                                                                                                                            |
| `f: (N: Int) -> (n: N) -> Int = (n) => n + N`                                                                               | v1 still requires `N` to be known at compile time (`n: N` is a singleton); runtime dependency is written as `(n: Nat) -> ...` (Q4)                                            |
| `replicate: (T: Type, n: Nat, x: T) -> Vec(T, n)`                                                                           | New capability: `n` is used at runtime and appears in a type position, q=1/ω (D-class relaxation)                                                                             |
| `Vec: (T: Type, n: Nat) -> Type = { ... }`                                                                                  | New capability: constructors return different indices; the old syntax is retained                                                                                             |
| `map2(Int, Int)(numbers, f)`, `List(Int)()`                                                                                 | Retained (explicit type arguments = explicit Π application, RFC-011 §1.4)                                                                                                     |
| Existing declarations whose “field return types contain unbound free variables” or “return a non-`Self` family application” | The decision may change from record/rejection to inductive family/acceptance; matches are registered as D-class and their baselines are regenerated in the same commit (§8.3) |

## 5. Detailed Design

### 5.1 Core terms, contexts, and judgments

**Term** (after desugaring):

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

A propositional assumption is a variable of Proof type; Γ has only one form of binding (variable
binding), and assumptions are the subset whose type is Proof. This removes the channel by which
RFC-027 §4.2's `ProofStep.context` fabricates assumptions: proof terms may refer only to variables
in Γ, and `Assumption` is a variable reference.

**Two readings of Γ**: in 027 §3.3/§12, Γ is the “set of path-condition assumptions at the current
program point”; in 011c, Γ is the “type-checking context.” At each program point, elaboration
materializes the former into Proof variable bindings (`h : P`) in the latter, while the kernel
accepts only variable references from Γ (§5.8).

**Judgments**:

| Judgment         | Meaning                                        |
| ---------------- | ---------------------------------------------- |
| `Γ ⊢ t : T`      | The type of t is T                             |
| `Γ ⊢ T : Type_i` | T lies in universe i                           |
| `Γ ⊢ T : σ`      | The usage reading of T is Data/Proof/TypeLevel |
| `Γ ⊢ t ≡ u : T`  | Definitional equality                          |
| `Γ ⊢ D ok`       | The inductive family declaration is valid      |

**`space` judgment** (usage reading; three kinds):

- `Data`: runtime data (`Nat`, `Int`, `Float`, `Array`, `Vec`, `Sigma`, ordinary runtime records);
- `Proof`: proofs/proposition values (`Never`, `Void`, `Assert`, `Eq`, `Le`, `Exists`, `ExistsI`,
  `Acc`, and `And`/`Or` whose arguments are all Proof); proof irrelevance applies (§5.4);
- `TypeLevel`: types and type constructors (`Type` itself, functions such as `Vec` returning `Type`,
  type-level records/items); erased wholesale; proof irrelevance applies only to `Proof`;
- The `space` of `Π (x:A).B` is the `space` of `B` (when `B = Type`, it is `TypeLevel`);
- The `space` of a family application `F(args)` is the result of instantiating the **space
  template** registered by the declaration of `F` with the arguments. There are two kinds of
  template: **constant** (`Vec` registers Data, `Eq` registers Proof) and **parameterized**
  (`And`/`Or` register the “join of the argument spaces”: `Proof ⊔ Proof = Proof`,
  `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and any Data makes the
  result Data). `F` itself is `TypeLevel`. `space` describes the usage of the **inhabitant**: the
  inhabitants of `Vec` are types (TypeLevel), the inhabitants of `Vec(T,n)` are data (Data), and the
  inhabitants of `Eq(T,a,b)` are proofs (Proof);
- The `space` of a record is Data if it has a Data field, TypeLevel if it has no Data field but has
  a TypeLevel field, and Proof if all fields are Proof; Proof records with data witnesses such as
  `Exists` are registered by the prelude/proof library (registration takes precedence over the
  structural default, §5.11);
- The `space` of an inductive family is determined by declaration registration (prelude/proof
  library); the default is Data, and Proof registration must pass the kernel's elimination check
  (the singleton elimination criterion in §5.7);
- When `space` is unknown (type variables or uninstantiated generic parameters), elaboration uses an
  `Unknown` placeholder. All space variables must be solved by the end of elaboration; an unsolved
  one reports “cannot determine space.” The kernel accepts only the three readings
  `Data`/`Proof`/`TypeLevel`, and `Unknown` never enters the kernel;
- `space` is a reading used by the kernel/erasure pass; source-level type positions write only
  types. The implementation currently uses the binary `SortSpace = {Data, Proof}`
  (`src/frontend/core/types/eval/dependent_types.rs`); the three-value scheme and template
  registration point migrate during the implementation phase according to §5.10, with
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
are implicit Π terms; elaboration inserts them; explicit type arguments are explicit Π applications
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

Cumulativity (§4.5) is the sole source of the rule `Type_i ⊆ Type_j`; the level of
Π/records/inductive families is the upper bound of the parameter and field levels (`Type_max`).

**Records/Σ**:

```text
Γ ⊢ A_0 : Type_i    Γ, f_0:A_0 ⊢ A_1 : Type_j    ...
──────────────────────────────────────────────────
Γ ⊢ { f_0: A_0, f_1: A_1, ... } : Type_max(...)
```

- Field types form a **telescope**: `A_k` may refer to `f_0..f_{k-1}`;
- Constructor parameters follow data-field order; proof fields and type-level fields are omitted
  from source-level constructor arguments (the rule in RFC-027 §14.2 is retained);
- Projection `p.f_k : A_k[p.f_0..p.f_{k-1}]`;
- η (record) is optional; v1 applies η only to single-field records/Σ, while η for multi-field
  records is deferred (§5.4);
- Records may be Data, Proof, or TypeLevel; all fields of a Proof record are erased and its
  elimination target is limited to Proof/TypeLevel; a TypeLevel record is erased wholesale; proof
  irrelevance applies only to Proof.

**Σ elimination restriction**: `Sigma` is Data and may be projected; `Exists` is Proof, and the
witness may be eliminated only within Proof space (it may be bound, but projecting it as data is
rejected). The two have the same payload shape but different usage readings, distinguished by the
space template registered by their declarations.

### 5.3 Inductive families

**Declaration**:

```text
D : (p_0 : P_0) -> ... -> (p_n : P_n) -> Type
D = { c_0 : (a_0_0 : A_0_0) -> ... -> D(indices_0),
      c_1 : ... }
```

- All header parameters `p_i` are treated as **indices** (a uniform index is what is usually called
  a parameter); authors need not distinguish parameters from indices. The cost is that the motive
  must abstract all header parameters (see “Recursive eliminator” below). The recursive eliminator
  instantiates uniform parameters; see the uniform-parameter entry under “Recursive eliminator”
  below;
- Every field `c_j` is a constructor: its return type is an application of `D` at some index
  expression; the index expression may refer to header parameters, free variables of the
  constructor, and constructor parameters;
- Unbound free variables in constructor fields (such as `k`) are implicitly universally quantified;
  constructor applications infer them through unification;
- A non-constructor field (one whose return type is not an application of `D`) ⇒ the entire
  declaration is a record (all-or-nothing, retaining RFC-010's decision);
- Constructor names are type-qualified (`Vec(Int,3).cons`), retaining RFC-010's type-qualified form;
- A constructor's proof fields and type-level fields are omitted from source-level constructor
  arguments (consistent with records, §5.2).

**Validity** (`Γ ⊢ D ok`):

1. **Universe**: each field type's level ≤ the level of D; the level of D is the upper bound of the
   header/constructor parameter levels;
2. **Strict positivity**: `D` must not occur in a **negative position** of a constructor parameter
   type. The v1 acceptance surface is: `D` occurs directly as a constructor parameter (`D(...)`), or
   occurs in a strictly positive container (the codomain of Π, or a strictly positive field of a
   record/inductive family); `D` must not occur in its own index expression; nested/higher-order
   occurrences are deferred (conservatively rejected, at the cost of completeness);
3. **Constructor return**: the return type must be an application of `D`; free variables in the
   index expression must be header parameters, constructor parameters, or free index variables of
   the constructor (`k` in `Fin.fzero` belongs to the latter);
4. **Distinguishability**: constructors are distinguished by name/number; index unification is
   limited to first-order constructor forms (`0`, `Nat.succ(k)`, variables, reducible `add`/`mul`).

**Recursive eliminator**: every inductive family generates `D.rec`. Given constructor
`c_j : (a_0 : A_0) -> ... -> (a_m : A_m) -> D(idx_j)`, let `R_j = { k | A_k = D(args_k) }` be the
set of indices of recursive fields:

```text
D.rec : (motive : (i_0 : I_0) -> ... -> (i_n : I_n) -> D(i_0..i_n) -> Type)
      -> (case_c0 : (a_0 : A_0) -> ... -> (a_m : A_m)
                    -> (ih_k : motive(args_k) a_k)_{k ∈ R_0}
                    -> motive(idx_0[a/x]) (c_0 a_0..a_m))
      -> ...
      -> (d : D(i_0..i_n)) -> motive(i_0..i_n) d
```

- **Case arguments = constructor arguments + one induction hypothesis per recursive field**
  (`ih_k`); proofs such as length preservation for `append` rely on `ih_k` to perform induction on
  `n`, and cannot do so without it;
- **Uniform parameter instantiation**: if each constructor's p-th result index is exactly its p-th
  binding, then header parameter p is uniquely determined by the index of the eliminated term; the
  recursive eliminator first instantiates these bindings with that index, then abstracts over the
  remaining indices and the eliminated value. Without this step, the `nil` branch of `Vec.append`
  would have to use `ys : Vec(T,m)` as `Vec(T′,m)`, and the proof of dependent parameters would fail
  kernel checking;
- **ι**:
  `D.rec motive case_0.. (c_j a_0..a_m) ≡ case_j a_0..a_m (D.rec motive case_0.. a_k)_{k ∈ R_j}`—the
  induction-hypothesis positions are filled by recursive calls;
- **Motive result universe**: `Type_k` is arbitrary (predicative MLTT permits small inductive
  families to eliminate largely); the level of `D` is the upper bound of the header and constructor
  parameter levels (§4.5); unsolvable level constraints report “universe inconsistency”;
- **Elimination target**: when `D` is Data, the motive result may be in any space; when `D` is Proof
  or TypeLevel, the motive result is limited to Proof or TypeLevel; when `D` is Proof, **large
  elimination (motive result `Type`) is permitted only for families satisfying the singleton
  elimination criterion** (§5.7);
- Both `Never` (zero constructors) and `Void` (one constructor with no fields) satisfy the singleton
  elimination criterion and may eliminate into any space;
- Coverage checking is performed by elaboration; the kernel checks only the type of the
  recursive-eliminator term. The coverage checker is outside the TCB: if it misses a case, the
  generated recursive-eliminator term lacks an argument or has the wrong type, and the kernel
  rejects it (§5.11).

**Pattern matching**: source-level `match` is compiled by elaboration into a recursive eliminator;
index refinement (`n = Nat.succ(k)`) is produced by unification; impossible cases (such as `cons`
for `Vec(T,0)`) are generated through index disjointness/`Never` elimination, so the source level
needs no `absurd`/`impossible` keyword.

**Examples of inductive families** (type-checking points):

- `Vec(T,3).cons(h, t)`: the result index `Nat.succ(k)=3` ⇒ `k=2`; `t: Vec(T,2)`; constructor
  parameters are `head:T, tail:Vec(T,2)`; it passes.
- `Vec(T,0).cons(h, t)`: `Nat.succ(k)=0` has no solution ⇒ the constructor is unavailable; report
  “index inconsistency” + the two indices.
- `head(v: Vec(T, Nat.succ(n)))`: the index `0` of `nil` is disjoint from `Nat.succ(n)` ⇒
  impossible; `cons` is available; the motive generates only the cons case.
- `refl` of `Eq`: `Eq(T,a,a)`; it can be constructed for `Eq(T,a,b)` only when `b=a`; the motive of
  `J` reduces to `motive(a, refl)` in the refl case.
- The `rec` of `Exists`/`Or`/`Le` may eliminate only into Proof: when the motive result is `Type`,
  the kernel rejects it under the singleton elimination criterion (`Exists` has the witness as a
  field, while `Or`/`Le` have two constructors, §5.7);
- `And(P,Q)` with P/Q in Proof has all fields in Proof space, its sole constructor is `pair`, and
  the singleton elimination criterion permits large elimination; when P/Q are Data, `And` is a Data
  family and the criterion does not apply.

### 5.4 Definitional equality

```text
t ≡ u  ::=  α | β | δ | ι | η | proof-irrelevance
```

- **β**: lambda application;
- **δ**: unfold **total/transparent** definitions; partial/opaque definitions remain opaque (§5.5);
- **ι**: computation of a recursive eliminator on a constructor;
- **η**: function extensionality; optional for Σ/single-field records; η for multi-field records is
  deferred;
- **proof irrelevance** (already ruled, Q2): if `Γ ⊢ T : Proof`, then any two terms of that type are
  definitionally equal; `TypeLevel` is excluded (`Nat` and `Bool` remain distinguishable as type
  values). This is the basis for erasure and for exchanging record proof fields; the guard condition
  is the `space` reading;
- **Proof irrelevance paired with large elimination**: proof irrelevance makes inhabitants of Proof
  types indistinguishable; large elimination of a Proof family (motive result `Type`) must
  additionally satisfy the **singleton elimination criterion** (§5.7). Under proof irrelevance, `Or`
  is semantically singleton-valued but has two constructors, so the criterion rejects large
  elimination; `Exists` has the witness as a field and cannot recover it from the index, so the
  criterion rejects it; `And(P,Q)` with P/Q in Proof has all fields in Proof space, so the criterion
  permits it. Without this restriction, the two `pack` terms of `Exists(Nat, P)` being
  definitionally equal would imply `Bool ≡ Nat`;
- **K** (uniqueness/reflection elimination for `Eq`) follows the registered-axiom route (Q11).

**Normalization**:

- The kernel uses NBE/WHNF + lazy δ; fuel is only a defensive measure;
- Strong normalization of transparent fragments is expected to follow the standard MLTT/CoC result,
  on the premise that this rule set (proof irrelevance + singleton elimination criterion +
  cumulative universes + inductive-family ι) remains coherent; this property is deferred to
  subsequent formalization and auditing;
- Fuel exhaustion causes type checking to fail/`Unproven`;
- Partial definitions remain opaque; their equalities may be used only through axioms/contracts
  (§5.5).

### 5.5 Termination and partiality

**The core accepts only structural recursion**:

- The recursive eliminator `D.rec` is the sole recursive construct; it descends through
  constructors;
- `fix` appears only on the program side and is opaque to the kernel; the core syntax for
  proofs/types contains only recursive eliminators;
- The termination checker therefore remains outside the TCB: if elaboration disguises non-structural
  recursion as a recursive eliminator, the generated term has the wrong type (the case signature
  does not match the motive instance), and the kernel rejects it. Elaboration's termination
  heuristics determine only **which source programs are accepted**; the kernel's reliability is
  guaranteed by “accept only recursive eliminators + kernel positivity checking” (§5.11).

**Source-level total functions**:

- Structural recursion, descending `match`, and explicit measures (RFC-027a) are attempted by
  elaboration for compilation into recursive eliminators;
- Successful compilation ⇒ total/transparent and expandable by the kernel;
- Failed compilation ⇒ the definition is partial/opaque; the kernel keeps it opaque, and
  specifications may use it only through contracts/axioms;
- This is a **conservative** acceptance criterion: rejecting a valid total function is a
  completeness problem.

**Partiality**:

- General recursion remains on the program side; the core for proofs/types accepts only structural
  recursion;
- The equations of a `partial` definition remain opaque; using one in a proof requires registering
  it as an axiom/contract (trust surface, §5.11);
- **An opaque constant is an axiom**: partial/opaque definitions are unproved axioms to the kernel,
  and their entry in the `signature` must register an id, proposition, and hash and follow the same
  audit path as user axioms; an unregistered opaque constant cannot be referenced in a proof term,
  and the kernel reports “unregistered constant”;
- The semantics/resources of runtime `fix` are the responsibility of RFC-039's execution layer.

**Mutual recursion/well-founded recursion**: v1 supports only structural recursion + single-family
recursive eliminators; mutual-recursion SCCs, `Acc` well-founded recursion, and measure composition
are deferred (Q7).

### 5.6 Elaboration

**Bidirectional checking**: `check(Γ, t, T)` / `infer(Γ, t)`; metavariables, unification, and occurs
check; type parameters are inserted implicitly, explicit type arguments are explicit Π applications,
and ordinary value parameters are explicit.

**Universes**:

- `Type` unfolds to a fresh level metavar; level constraints (`i ≤ j`) are collected, solved, and
  generalized;
- If unsolvable ⇒ “universe inconsistency” + the minimal cycle; `Type: Type` is rejected at the same
  level;
- Level syntax remains implicit (Q1); when needed, use internal attributes/library annotations,
  keeping the source level clean.

**Index unification**:

- First-order and constructor-form; `Nat.succ`/`0`/variables/reducible `add`/`mul`;
- The unification scope is limited to constructor forms; `k + 1` is written as `Nat.succ(k)`;
- Undecidable or ambiguous ⇒ report “cannot infer index” + expected/actual + a suggestion to write
  the constructor form explicitly;
- Index-unification failure becomes a type error (the E1002 family); `Unproven` is used only for
  failed proof obligations.

**Implicit parameters**:

- Type parameters (kind `Type`) are implicit;
- Free index variables of constructors are implicit;
- Value parameters of ordinary functions are explicit by default; the old q=0 “call-site evidence”
  is replaced by the kernel's proof obligations (the q revision in this section);
- On inference failure, report “cannot infer implicit parameter” + candidates + the explicit form;

**q revision** (to RFC-011 §4.1):

- q is an **erasure/ownership reading**: `q=0` means the binding is erased from the runtime layout;
  `q=1/ω` means it is retained (for Move/Dup, see RFC-009);
- q is determined by use analysis/the erasure pass; the condition for `q=0` is that neither runtime
  computation nor layout needs the value, otherwise `q=1/ω` is used;
- The old strength declaration “type-position reference ⇒ q=0” is **retired**; a type-position
  reference now indicates only type dependency;
- The old “four sources of evidence at the call site” obligation for q=0 **type checking** is
  retired; proof obligations for `Assert`/propositions are handled by the kernel/027's dispatch;
- The singleton/pinning rule for `n: N` is independent of q: it remains a singleton type checked
  according to RFC-011 §4.1. The scope retired by this section is limited to “an ordinary value
  parameter forced to q=0 by a type-position reference + four-source evidence”;
- **Registration point and cross-module propagation**: q's registration point moves from the
  strength declaration in the signature (currently `ast::Param.quantity`) to the result of
  erasure/use analysis. Exported function signatures must carry the q of every parameter; otherwise
  the argument view at the call site and the implementation-header binding view cannot be derived
  (RFC-011 §4.1);
- **Derived views and diagnostic codes**: the “call-site argument view / implementation-header
  binding view” and the counting rules for E1011 and E1112 in RFC-011 §4.1 now take the erased q as
  input;
- **RFC-009 wiring**: the sentence “q=0 is driven by the strength declaration in RFC-011 §4.1” is
  revised in the same commit (§8.2, §10.3);
- Existing accepted programs remain valid: they either used q=0 values only in type positions or had
  compile-time evidence; the new rules make “type-position reference + runtime use” legal (D-class
  relaxation).

**Boundary of `n: N`**:

- When `N` is a compile-time value, `n: N` remains a singleton type (pinned); the value may exist at
  runtime and may be erased/constant-folded;
- When `N` is a runtime value, v1 keeps `n: N` compile-time restricted: report an error and suggest
  `(n: Nat)` + an equality proposition; runtime singletons are Q4;
- This boundary preserves the compatibility surface of the issue #529 ruling, while ordinary
  dependent types remain available.

**Errors**: §5.12.

### 5.7 Erasure and runtime representation

**Erased objects**:

| Object                                    | Compile time         | Runtime                                                             |
| ----------------------------------------- | -------------------- | ------------------------------------------------------------------- |
| Types/universes/indices                   | Check/normalize      | Erased                                                              |
| Proof terms (space=Proof)                 | Kernel checking      | Completely erased                                                   |
| Type-level terms (space=TypeLevel)        | Check/normalize      | Completely erased (proof irrelevance applies only to Proof)         |
| Proof fields (records/constructors)       | Proposition/evidence | Erased; source-level constructor arguments contain only data fields |
| `q=0` bindings                            | Type/evidence        | Erased                                                              |
| Data fields/data constructors             | Type/layout          | Retained                                                            |
| Dependent data fields (Σ's `snd: B(fst)`) | Type dependency      | Witness/data retained as needed                                     |

**Discipline**:

- **Elimination matrix**: Data may eliminate into any space (data may be used in proofs); TypeLevel
  may eliminate into TypeLevel or Proof; Proof may eliminate into Proof, with large elimination into
  TypeLevel constrained by the singleton elimination criterion below; Proof/TypeLevel elimination
  must not produce Data (except for `Never` and `Void`);
- **Singleton elimination criterion (large elimination of Proof families)**: when `D` is in Proof
  space, a recursive eliminator whose motive result is `Type` is available only if `D` satisfies the
  following condition—**there is at most one constructor, and every non-Proof field can be recovered
  from the indices (elimination introduces no new information)**. Families satisfying it are: `Eq`
  (sole constructor `refl`, no fields), `Void`, `Never`, `Acc` (the constructor field is a function
  returning `Acc`, and `x` is an index), `And` when P/Q are Proof (sole constructor `pair`, with all
  fields in Proof space), and `ExistsI` (the witness is in an index position and constructor field
  `p` is in Proof space). Families not satisfying it are: `Exists` (the witness is a field and
  cannot be recovered from the index), `Or` (two constructors), and `Le` (two constructors); they
  may eliminate only into `Proof`;
- **Why this must be tightened**: proof irrelevance makes any two `pack` terms of `Exists(Nat, P)`
  definitionally equal. If large elimination into `Type` were also permitted,
  `F (pack 0 _) ≡ F (pack 1 _)` would yield `Bool ≡ Nat` (§5.4). Downgrading proof irrelevance to a
  propositional axiom does not close the hole either: `cong F` gives `Eq(Type, Bool, Nat)`, while
  `Bool = Nat` is refutable in MLTT (take the inverse function `e⁻¹ : Nat -> Bool`; the three terms
  `0`/`succ 0`/`succ (succ 0)` fall into two values, so the pigeonhole principle gives `i ≠ j`, yet
  `e⁻¹ i = e⁻¹ j`, and injectivity of `e` then gives `i = j`). Lean 4 and Coq similarly permit large
  elimination for `Prop` only under singleton elimination;
- **Precise form of the criterion and `Acc`**: the criterion is “elimination introduces no new
  information.” The standard constructor of `Acc` is `acc : (∀ y, r y x -> Acc r y) -> Acc r x`; `x`
  is an index, and the constructor field is a function returning `Acc` (Proof), so elimination
  introduces no new data information and `Acc.rec` may eliminate largely (Lean 4 uses it to support
  well-founded recursion). The `w` of `Exists` is a field and cannot be recovered from the index, so
  elimination would extract data from an irrelevant proof. Under proof irrelevance, `Or`/`Le` are
  semantically singleton-valued, but they have two constructors and the singleton elimination
  criterion rejects them; the criterion examines constructor shape and index recoverability. v1
  implements only structural recursion (Q7), but the criterion is written precisely to leave room
  for Q7's well-founded recursion;
- **Fields of records/constructors**: proof fields and type-level fields are erased field by field
  according to `space`; proof fields of Data records are absent from the runtime layout (RFC-027
  §14.6 is retained);
- **Singletons/indices**: the runtime representation of `Vec` is a tagged list, with length indices
  erased; if the `n` of `Array(T,n)` is used for layout, it takes `q=1/ω`; if used only for types,
  it is erased;
- **Singleton/`n: N`**: v1's compile-time singleton types retain the existing representation (the
  value is a literal/constant);
- **Code generation**: core → erased IR; constructor tag + data fields; index refinement in `match`
  is completed at compile time, and runtime dispatch uses only tags; proof parameters are erased at
  call sites;
- **Trust boundary**: the erasure pass is a code-generation trust surface; an erasure error
  manifests as incorrect runtime behavior and does not affect the kernel's logical conclusions;
  erasure correctness relies on testing and auditing.

### 5.8 Interface with the RFC-027 Kernel, Certificates, and SMT

**Kernel entry point**:

```text
Kernel::check(Γ, term, type, signature) -> Result<(), CheckError>
```

- `Γ` is the real type context; assumptions are variables; Γ comes only from the real type context
  (path conditions are materialized by elaboration into Proof variables in Γ, §5.1), and
  `Assumption` is a variable reference;
- `signature` supplies axioms/external lemmas/rules/libraries; axioms and opaque constants must be
  registered, hashed, and auditable (§5.5);
- `check` is a pure function that performs only rule checking; fuel exhaustion causes
  failure/`Unproven`;
- Design outline §4.9 initially wrote `Kernel::check(signature, proof_term, proposition, Γ)`; that
  section notes that the parameter order follows RFC-011c, so this RFC uses
  `(Γ, term, type, signature)`.

**Relationship to `Certificate`**:

- Internal proofs use proof terms; `Certificate`/`ProofStep` remain for external lemma/axiom
  libraries (SMT adapters and lemmas produced by tactics);
- An external lemma is a `lemma(id)` constant; its proposition is in the `signature`; its evidence
  is either a core proof term (checked recursively) or an external certificate (replayed according
  to the registered rules);
- The sole exit for `Proved` is successful `check`; the three-valued `CheckVerdict` remains in the
  orchestration layer (the implementation-side `ProofResult = Result<(), ProofFailure>` is binary;
  the risk from coexistence is unified by an RFC-027 revision, as registered in design outline
  §9.2);
- `unsat` supplies only candidates; an `sat` model must first be converted into a kernel-decidable
  counterexample/certificate before becoming `Disproved` (RFC-027 §8 is retained);
- SMT adapters produce proof terms/lemmas/certificates; an `unsat` result from an unregistered
  theory must not enter `Proved` (RFC-027 §8.3 is retained).

**Revisions to existing RFCs** (the sole authoritative table of corresponding provisions; §10.3
lists only the rules newly added or removed by this RFC):

| Provision                      | Current state                                                                         | 011c                                                                                                                                                                                                                                           |
| ------------------------------ | ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check`             | Three arguments + certificate steps                                                   | Four arguments `(Γ, term, type, signature)`; proof terms are primary, certificates are for external lemmas; same argument set as design outline §4.9                                                                                           |
| §4.1 `SortSpace`               | Per-family `space` in signatures                                                      | `space` becomes a type judgment + a declaration-registered space template; records/Π are computed structurally, and inductive families are instantiated from templates; the value domain expands from two values to three (adding `TypeLevel`) |
| §4.2 `ProofStep.context`       | Γ carried by certificate                                                              | Removed; assumptions may come only from the real Γ, and path conditions are materialized by elaboration into Proof variables in Γ                                                                                                              |
| §4.3 Proof functions           | `ExplicitProof(AstNodeId)`                                                            | Proof term; checked directly by the kernel                                                                                                                                                                                                     |
| §13 Erasure                    | Certificate erasure + witness erasure                                                 | Same discipline, extended to type/index/Proof elimination restrictions (including the singleton elimination criterion)                                                                                                                         |
| §14 Σ                          | Restricted Σ with evidence fields                                                     | Full dependent records; data/proof fields are erased according to space                                                                                                                                                                        |
| RFC-010 variant decision       | All fields return `Self`                                                              | Generalized to “return any instance of the family”; `Self` is a special case                                                                                                                                                                   |
| RFC-010 inference discipline   | Type-self-contained, no new inference rules, expected positions flow in one direction | Adds first-order index unification, allowing expected/argument types to infer index variables backward; the type-self-containment of type-qualified constructors is retained (§4.4)                                                            |
| RFC-010 bare-name constructors | Type-qualified, no bare names                                                         | Retains the type-qualified form                                                                                                                                                                                                                |
| RFC-011 §4.1 q                 | Type-position reference ⇒ q=0 + four-source call-site evidence                        | q becomes an erasure/ownership reading; evidence obligations move to the kernel; the `n: N` pinning rule is retained                                                                                                                           |
| RFC-011 §4.1 derived views     | Two views + E1011/E1112 counted by q                                                  | Now takes the erased q as input (§5.6)                                                                                                                                                                                                         |
| RFC-011 §1.4 explicit filling  | Explicit type arguments                                                               | Retained: explicit type arguments = explicit Π application                                                                                                                                                                                     |
| RFC-009 §quantifier wiring     | q=0 driven by the strength declaration in RFC-011 §4.1                                | Driven by erasure/use analysis (§5.6)                                                                                                                                                                                                          |
| RFC-039 stage contract         | Exhaustive enumeration of 12 stages                                                   | Adds candidate stages `CoreElaboration`/`CoreCheck`; equivalence criteria take the union of C1–C6 from 03                                                                                                                                      |
| The ruling in issue #529       | Type positions accept only compile-time values                                        | Overturned (ordinary bindings and type families); compile-time semantics of `n: N` retained                                                                                                                                                    |

### 5.9 Interface with 027c's Program Logic

011c provides only the **meta-logic**: Π/Σ/inductive families/universes/proof terms/erasure. 027c
provides the **program logic**:

- States, heaps, resources, observational/trace equivalence, Hoare triples, and the semantics of
  `impl ≡ ref`;
- The representation of programs as terms (deep embedding or semantic function) is determined by
  027c;
- 011c guarantees that 027c can express the types it needs: `State` records, `Hoare` type families,
  `forall`/`exists`, equality/induction;
- 027c's proof obligations enter the same kernel; there is only one proof checker, the kernel.

**Boundary**: the concrete types of `State`/`Hoare`/`Program` are defined by 027c; 011c guarantees
only that they can be expressed using Π/Σ/inductive families. The 027c draft is pending (design
outline P0-02); this RFC's value-dependent quantifier capability is evaluated against 027c's
semantic objects.

### 5.10 Migration from HM/`MonoType`/Monomorphization

**Target architecture**: one core, one semantics.

- Add a core layer: `Term`/`Type`/`Context`/`Kernel`/`Elab`; place it between the frontend and IR
  according to RFC-039's four layers;
- Source level → core: elaboration; core → IR: erasure/monomorphization/lowering;
- Existing HM/`MonoType` are **elaboration strategies and fallback representations**, while only
  core has semantics; there is one criterion (if HM accepts but core rejects, report according to
  core);
- `DepFn` is a dormant seed; core's `Π` is the authoritative representation; `MonoType::DepFn` is
  retained only as an erased fallback signature;
- `Refined` becomes a refinement layer (predicate + proof field); `Struct` extends to dependent
  records; `Enum` extends to inductive families;
- Monomorphization: type parameters/indices are erased; q=0 is specialized; data layout follows the
  erased types; core semantics are retained;
- **Migration period**: declarations not yet brought into core use the legacy path and are
  explicitly marked; a given batch of declarations uses only one path; verification-related
  declarations must be brought into core; the goal is to remove the legacy path in P2/P3;
- **Core and runtime code share a source**: core serves as both the verification and runtime
  language; a “verification-specific second language” would fork accepted code from runtime code;
- **Equivalence criterion**: introduction of the core layer takes the union of C1–C6 from
  [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md). Existing accepted programs not
  classified as inductive families have zero drift in normalized IR snapshots and corpus
  differencing; matches are registered as D-class and their baselines are regenerated in the same
  commit, and the core → IR erasure path enters the criteria surface of C4 (IR shape) and C2
  (orchestration).

### 5.11 Trust Base (TCB)

**Trust structure**:

| Layer                         | Contents                                                                                                            | Reason for trust                                                  | Consequence of failure                                               |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- | -------------------------------------------------------------------- |
| TCB-0 Kernel                  | Type checking, defeq, universes, positivity, space, erasure restrictions                                            | Small, pure, auditable; rule/mutation testing                     | A false proof is accepted (logic unreliable)                         |
| TCB-1 Signature/Axioms        | Prelude, `Eq`/`Le`/`Acc`, classical axioms, SMT lemmas, external certificate rules                                  | Explicit registration, hashing, auditing; fewer axioms are better | A false axiom makes the logic unreliable                             |
| TCB-2 Elaborator              | Source level → core translation (including implicit parameters, index unification, coverage and termination heuristics) | Auditing/testing; the kernel checks the core terms it produces    | The source-level meaning is mistranslated (not caught by the kernel) |
| TCB-3 Erasure/code generation | Core → IR/machine code                                                                                              | Testing/auditing; affects runtime behavior only                   | Incorrect runtime behavior; `Proved` still exits through the kernel  |

Producers (SMT/tactics/proof search) are outside the TCB: they submit only candidates; certificates
affect `Proved` only after passing the kernel.

**Honest declarations**:

- The numbering uses TCB-0..TCB-3; producers are outside the TCB, and this numbering is unrelated to
  RFC-039's four layers L1–L4 (compiler-stage partitioning);
- The kernel's consistency, strong normalization, and correctness are deferred to subsequent
  formalization and auditing; this RFC follows standard MLTT/CoC rules and additionally introduces
  the combination of “proof irrelevance + singleton elimination criterion”;
- The kernel's `space` registrations, prelude axioms, and positivity/universe checks are trust
  surfaces: the correctness of registration and rule implementation determines reliability;
- The elaborator is the trust surface for **source-level meaning**: what the kernel guarantees is
  that “the produced core term has that core type.” The correspondence between core terms and the
  author's source program is the elaborator's audited responsibility; this is a trust assumption
  similar to Lean's;
- Erasure/code generation is the trust surface for runtime correctness; logical reliability and
  compilation correctness are different things;
- The scope of “similar to Lean 4” is the trust structure (small kernel + proof term +
  certificates + producers outside the TCB); maturity, performance, and ecosystem are deferred;

**Measures to reduce the trust surface**:

- Test every kernel rule; conduct adversarial testing (false proofs, universe paradoxes, negative
  induction, nontermination proofs, forged certificates, `unsat` without a certificate, large
  elimination of Proof families such as `Exists`/`Or`/`Le` → `Type`);
- Mutation testing: removing a check must make the corresponding test case fail;
- Register/hash/audit axioms; separate the prelude from user libraries;
- Separate the elaborator from the kernel, and allow the kernel to run hand-written core terms
  independently;
- Review each stage against the rule budget (X-06 in design outline §10.0).

### 5.12 Diagnostics

Every error category provides the “general rule violated + minimal counterexample + remedy.”
Categories:

| Category                    | Shape                                   | Example                                                       |
| --------------------------- | --------------------------------------- | ------------------------------------------------------------- |
| Type mismatch               | Expected/actual + location              | `Expected Vec(Int, 2), found Vec(Int, 1)`                     |
| Index inconsistency         | Two indices + unification failure point | `Nat.succ(k) = 0 has no solution`                             |
| Cannot infer implicitly     | Candidates + explicit form              | `Cannot infer k; write Nat.succ(...)`                         |
| Universe inconsistency      | Level constraints + minimal cycle       | `i ≤ j ≤ i on Type_i`                                         |
| Positivity violation        | Constructor/field + negative position   | `Vec occurs to the left of an arrow`                          |
| Nontermination/opacity      | Definition + reason                     | `partial definition cannot be unfolded in a proof`            |
| Proof failure               | Proposition + reason + missing evidence | `Unproven: ...; provide a proof function`                     |
| Erasure restriction         | Proof elimination into Data             | `cannot eliminate Eq into Int`                                |
| Large-elimination violation | Family + constructor count/field space  | `Exists witness is a field; cannot recover it from the index` |
| Cannot determine space      | Type variable + expected reading        | `cannot determine space of P; instantiate or annotate`        |

Code table: type mismatch reuses E1002, refinement violation reuses E4018, and the general
`Unproven` reuses E4023. Dedicated codes for index inconsistency, implicit inference failure,
universe inconsistency, positivity violation, nontermination/opacity, large-elimination violation,
erasure restriction, and undetermined space are registered during the implementation phase according
to RFC-013's code-allocation rules (allocate new codes according to their actual trigger surface and
register them before use); this RFC does not reserve code numbers.

## 6. Trade-offs

### 6.1 Advantages

- **Expressiveness**: 027c's relational specifications can express value-dependent quantifiers,
  `Vec`/`Eq`/`Fin`/`Le`, and program relations;
- **Trustworthiness**: a small kernel + proof terms + producers outside the TCB; the sole exit for
  `Proved` is the kernel's `check`;
- **Unity**: types/propositions/proofs/programs use one set of terms; the keyword and specification
  syntax sets are preserved; Σ/inductive families reuse the existing record/variant rules;
- **Compatibility**: the old q=0 subset is a special case; `n: N` is retained; existing accepted
  programs not classified as inductive families retain their behavior;
- **Evolvability**: elaboration/coverage/termination/SMT are replaceable producers; the core rules
  remain stable.

### 6.2 Disadvantages

- **Research-grade engineering**: elaboration, defeq, universes, inductive families, erasure,
  performance, and diagnostics;
- **A larger kernel**: dependent type checker + universes/positivity/erasure + axiom library; high
  auditing cost;
- **Migration risk**: while HM/`MonoType`/monomorphization coexist with core, there may be two
  semantics; the constraint is “one batch of declarations uses only one path”;
- **Learning cost**: inductive families/index unification/universes are advanced rules; the basic
  specification surface is preserved, but library authors must master them;
- **Maturity gap**: formal proofs and Lean's ecosystem/performance remain future work; this RFC
  completes only trust-structure parity.
- **Restricted large elimination**: large elimination of Proof families is permitted only for
  families satisfying the singleton elimination criterion (§5.7); type-level elimination of
  `Exists`/`Or`/`Le` must instead use indices + `Eq` constraints or the indexed form `ExistsI`
  (§4.6); `And(P,Q)` is permitted when P/Q are Proof;

### 6.3 Risk mitigation

- Separate the kernel from the elaborator; test the kernel independently;
- Start with a small core (Π/Σ/Nat/Eq/`Vec`) + a prototype, then expand;
- Explicitly mark `legacy` during migration; verification declarations must use core;
- Review the rule budget; prioritize error messages;
- Audit axioms/space registrations; use mutation testing; add the singleton elimination criterion to
  kernel rule tests;
- Defer performance until correctness is established.

## 7. Alternatives

| Alternative                     | Approach                                                                               | Boundary                                                                                                  |
| ------------------------------- | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Maintain the #529 ruling        | Types depend only on compile-time values + shallow embedding of the verification layer | Expressive range is limited to type families with compile-time constants; proofs remain certificate steps |
| Singleton types (route 1)       | `n: N` singleton + value-level witness                                                 | Expressive range is limited to singleton dependency; `Vec(n)`/inductive families are out of scope         |
| Existential packaging (route 2) | `Vec` packages the length into a value                                                 | The length enters the value; length guarantees are lost at the type level                                 |
| New top-level RFC-040           | Start a separate core RFC                                                              | Overlaps with 011 as the authority; design outline D9 has ruled in favor of 011c                          |
| External proof assistants       | Export to Coq/Lean                                                                     | Two languages/toolchains; accepted code and proofs diverge                                                |
| Library encoding only           | Simulate dependent types with records/functions                                        | Lacks inductive families/universes/erasure discipline; the kernel cannot check proof terms                |

## 8. Implementation Strategy

### 8.1 Phases

| Phase | Contents                                                                                | Output                                                                |
| ----- | --------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| A0    | Core terms/judgments/context; kernel prototype for hand-written core terms (Π/Σ/Nat/Eq) | Independently runnable kernel + rule tests                            |
| A1    | Inductive families/recursive eliminators/positivity/index unification/coverage          | `Vec`/`Fin`/`Le` pass                                                 |
| A2    | Elaboration (bidirectional/metavariables/universes/implicit parameters/q revision)      | Existing surface subset → core                                        |
| A3    | Erasure/code generation/runtime representation                                          | `Vec`/`append` end to end (including length-preservation proof terms) |
| A4    | Migrate HM/`MonoType`/monomorphization; isolate legacy                                  | One path per declaration                                              |
| B     | Basic usability (generic constraints/record patterns/GAT/conditional types/Σ)           | B-01..B-05 (design outline §10.0)                                     |
| C     | Verification prototype (obligations/kernel skeleton/three rules/type-leak)              | C-01..C-04 (design outline §10.0)                                     |

A0–A4 correspond to A-01..A-10 (P0.5/P0.6) in design outline §10.0: A0 ≈ A-01..A-03, A1 ≈ A-07/A-09,
A2 ≈ A-04, A3 ≈ A-08, A4 ≈ A-05. The identifiers B-01..B-05, C-01..C-04, and X-06 likewise come from
design outline §10.0.

### 8.2 Dependencies

- Depends on RFC-010's declaration/variant/pattern syntax; 011c requires an **extensional revision**
  to RFC-010: `Self` → family instance (`Self` remains a special case); constructor applications add
  first-order index unification, allowing index variables to be inferred backward from
  expected/argument types; the type-self-containment of type-qualified constructors is retained,
  while the remaining one-way inference-flow rules are revised item by item according to the table
  in §5.8 (§4.4);
- Depends on RFC-011's q/value dependency/generics; 011c requires revisions to q and the derived
  views/E1011/E1112 counting rules in RFC-011 §4.1 (§5.6); the explicit filling in §1.4 is retained;
- Depends on RFC-027's kernel/signature/certificate/`Assert`; 011c requires revisions to the `check`
  signature, `space` (two values expand to three + templates), `ProofStep.context`, and the naming
  of `CheckVerdict` in 027 (§5.8);
- Depends on RFC-039's stages/obligation ledger/caching; adds the candidate stages
  `CoreElaboration`/`CoreCheck`, with equivalence criteria taking the union of C1–C6 from 03
  (§5.10);
- Same batch as 027c: 011c provides the core, while 027c provides program logic; the 027c draft is
  pending (design outline P0-02), and review of this RFC is prerequisite to drafting 027c;
- With RFC-009/009a: q/ownership/resources are wired into the erasure and borrowing layers, while
  the core type rules retain only the q reading; the sentence in RFC-009 §quantifier wiring is
  revised in the same commit (§5.6).

### 8.3 Risks

| Risk                                                          | Impact                                               | Mitigation                                                                                                                                                      |
| ------------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dual semantics (HM vs core)                                   | Two conclusions for one program                      | One path per declaration; explicit legacy; verification must use core                                                                                           |
| Elaboration complexity                                        | Error messages/performance/acceptance rate           | Start with a small core; bidirectional + metavariables; test corpus; errors first                                                                               |
| Index unification/coverage                                    | False rejection/undecidability                       | First-order constructor forms; conservative rejection; kernel backstop                                                                                          |
| Universe inference                                            | Unsolvable/performance                               | Level metavars + constraints; conservative generalization; report the cycle                                                                                     |
| Erasure errors                                                | Incorrect runtime behavior                           | Erasure-pass testing/auditing; separate from logical trust                                                                                                      |
| Compatibility-breaking migration                              | Existing code changes behavior                       | Existing accepted programs not classified as inductive families retain behavior; matches are registered as D-class and baselines regenerated in the same commit |
| Performance                                                   | Slow compilation                                     | Defer NBE/caching/incremental work; prioritize correctness                                                                                                      |
| Drift in inductive-family decisions for existing declarations | Record/rejection becomes inductive family/acceptance | Scan the entire repository and std before implementation; register each D-class behavior change; regenerate baselines in the same commit                        |
| Restricted large elimination of Proof families                | Type-level existence/disjunction must be rewritten   | Singleton elimination criterion; add indexed + `Eq`-constraint alternatives to the prelude                                                                      |

### 8.4 Acceptance and metrics

- Kernel soundness: zero false acceptances under adversarial/mutation testing; every rule has
  positive and negative examples; the adversarial list is in design outline §11.1, with large
  elimination of Proof families and unknown space added here;
- Type precision: type-leak audit classification failures are zero or registered;
- End to end: `Vec/append`, `head`, symmetry/transitivity of `Eq`, and the `Money` specification
  pass kernel checking;
- Gates: `cargo fmt`/`clippy`/tests/docs; baselines regenerated in the same commit;
- Metrics: specification line count, automatic proof rate, verification time, and error rate;
  acceptance metrics are those in this section, and expression complexity is not among them.

## 9. Open Questions

| #   | Question                                     | Options                                    | Recommendation                                                                                      | Decision required   |
| --- | -------------------------------------------- | ------------------------------------------ | --------------------------------------------------------------------------------------------------- | ------------------- |
| Q1  | Should universe levels be exposed in syntax? | Implicit/explicit `Type n`                 | Implicit; retain the keyword set                                                                    | No (implementation) |
| Q2  | Proof irrelevance                            | Kernel rule/axiom/defer                    | **Already ruled**: kernel rule + `space` guard + singleton elimination criterion (§5.4, §5.7)       | No (already ruled)  |
| Q3  | User-defined Proof inductive families        | Allow/prelude only                         | v1 prelude only (§4.6's And/Or/Exists/ExistsI belong to the prelude); users use records/`Assert`    | Yes (scope)         |
| Q4  | Runtime singleton `n: N`                     | Compile-time restriction/runtime singleton | v1 compile-time restriction; runtime singleton later                                                | Yes (compatibility) |
| Q5  | q polymorphism                               | Declaration-level q/call-site q            | v1 declaration-level; q polymorphism later                                                          | No (implementation) |
| Q6  | Scope of index unification                   | First-order/arithmetic                     | First-order constructor form                                                                        | No (implementation) |
| Q7  | Mutual recursion/well-founded recursion      | Structural/`Acc`/measure                   | v1 structural; the singleton elimination criterion already covers `Acc` (§5.7), with the rest later | Yes (scope)         |
| Q8  | Coinduction/quotients/classical logic        | Core/axiom                                 | Outside the core scope; axioms are registered                                                       | Yes (scope)         |
| Q9  | Elaborator trust                             | Auditing/LCF certificate                   | Auditing + kernel checking of core; LCF later                                                       | Yes (trust surface) |
| Q10 | SMT proof format                             | Alethe/registered rules                    | Registered rules + adapter; to be settled by the RFC-027 revision                                   | Yes (027 scope)     |
| Q11 | K/reflection for `Eq`                        | Axiom route                                | K follows the registered-axiom route; introduce when needed                                         | Yes (logic)         |
| Q12 | Code generation/performance goals            | Interpreter/IR/LLVM                        | IR/interpreter first; LLVM later                                                                    | No (implementation) |

## 10. Appendix

### 10.1 Core Syntax (Summary)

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
| space                           | Usage reading Data/Proof/TypeLevel; controls erasure and elimination; instantiated from templates                                                |
| space template                  | Space rule registered by an inductive family declaration: constant (`Vec`/`Eq`) or parameterized (`And`/`Or`)                                    |
| Singleton elimination criterion | At most one constructor, and every non-Proof field can be recovered from the index; the condition permitting large elimination of Proof families |
| Large elimination               | A recursive eliminator whose motive result is `Type` (large elimination)                                                                         |
| Recursive eliminator            | An inductive family's elimination term `D.rec`; cases carry induction hypotheses for recursive fields; ι reduction                               |
| Index unification               | Solving free index variables from expected/argument types during constructor application; first-order constructor form                           |
| Constructor free variable       | An unbound variable in a constructor field type (such as `k` in `Vec.cons`); implicitly universally quantified                                   |
| Opaque constant                 | A definition kept opaque by the kernel; equivalent to an axiom and referenceable only after registration                                         |
| TCB-0..TCB-3                    | Trust-base layers: kernel / signature / elaborator / erasure; producers are outside the TCB                                                      |

Definitions of Π, Σ, inductive families, proof terms, defeq, erasure, and elaboration are in design
outline §13.1; this RFC registers only new terminology.

### 10.3 Provision Cross-reference with Existing RFCs

The cross-reference for the ruling in issue `#529` and the provisions of RFC-010/011/027/039/009 is
in the revision table in §5.8; this appendix lists only the rules newly added or removed by this
RFC:

| Category              | Contents                                                                                                                                          |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| New rules             | Implicit universal quantification of constructor free index variables (§4.4); space templates and three-value readings (§5.1)                     |
| Removed restriction   | Type positions accept only compile-time values (the ruling in issue #529, §2.3)                                                                   |
| Superseded provisions | RFC-010 variant decision, RFC-010 inference discipline, RFC-011 §4.1 q and derived views, RFC-027 §4/§4.1/§4.2, RFC-009 §quantifier wiring (§5.8) |
| Retained provisions   | `n: N` singleton pinning, explicit type arguments, `Assert`/`IsTrue`, RFC-010 type-qualified constructors (§4.7, §5.6, §5.8)                      |

### 10.4 Example Index

- `Vec`/`append`/`head`: §4.4, §4.8, §5.3;
- `Eq`/`refl`/`J`: §4.4, §5.3;
- `Fin`/`Le`: §4.4;
- `Sigma`/`Exists`/`And`/`Or`: §4.3, §4.6;
- `Money`/`TotalOptEquiv`: §4.7, §4.8;
- Projectile momentum: §4.8;
- `n: N`: §4.7, §5.6.

## 11. Lifecycle and Destination

This RFC is a **draft**. After approval:

- Move it to `rfc/review/`, and update the RFC index and `TRACKING.md` (script-generated);
- Conduct a same-batch review with 027c (the 027c draft is pending); revisions to dependent
  RFC-010/011/027/009 are implemented in the corresponding documents in place;
- This document states design rules in the present tense; after implementation is complete, add the
  implementation status and PR;
- Provisions take effect when the RFC is accepted; SPEC is synchronized afterward; this RFC's basis
  chain points only upward (RFC → SPEC).

## 12. References

- Lean 4: _Theorem Proving in Lean 4_; Lean 4 kernel (dependent type checker, `Prop`, universes,
  singleton elimination).
- Coq: _Certified Programming with Dependent Types_ (CPDT); `Prop`/`Set`/`Type`, proof irrelevance,
  singleton elimination.
- Agda: _Programming Language Foundations in Agda_; inductive families, GADTs, coverage.
- Idris 2: quantitative type theory (QTT); a reference for q=0/1/ω and erasure.
- A. Chlipala, _Formal Reasoning About Programs_; Hoare/relational semantics (background for 027c).
- [RFC-010 Unified Type Syntax](../accepted/010-unified-type-syntax.md),
  [RFC-011 Generic Type System](../accepted/011-generic-type-system.md),
  [RFC-027 Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md),
  [RFC-039 Compiler Architecture](../accepted/039-compiler-architecture.md).
- [RFC-009 Ownership Model](../accepted/009-ownership-model.md),
  [RFC-009a Borrow Proof Pipeline](../accepted/009a-borrow-proof-pipeline.md) (q/ownership wiring).
- [RFC-013 Error Code Specification](../accepted/013-error-code-specification.md) (§code-allocation
  rules),
  [RFC-027a Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md),
  [RFC-010b Pattern Matching Completeness](../accepted/010b-pattern-matching-completeness.md).
- [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md) (equivalence criteria C1–C6 and
  semantic-correction routing).
- [verification.md design outline](../../dev/design/verification.md) (§2.0 core, §2.8 domain
  examples, §4.9 kernel shape, §5.1a rule budget, §9.9 carrier, §10.0 WBS identifiers, §11.1
  adversarial list, §13.1 terminology).
- issue #529 (three routes for dependent types and the ruling that “type positions accept only
  compile-time values”), #535 (defeq kernel), #536 (Σ records), #603 (this document).
