---
title: 'RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)'
status: 'Draft'
author: 'Chen Xu'
created: '2026-12-06'
updated: '2026-12-10'
issue: '#603'
group: 'rfc-011'
impl_status: 'Partial'
---

# RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)

> **Parent RFC**: [RFC-011: Generic Type System Design](../accepted/011-generic-type-system.md)
>
> **Dependencies**: [RFC-010: Unified Type Syntax](../accepted/010-unified-type-syntax.md),
> [RFC-027: Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md),
> [RFC-039: Compiler Architecture](../accepted/039-compiler-architecture.md).
>
> **Same-batch review**: Sub-RFC-027c (relational specifications; draft pending). The division of
> labor is: 011c defines the core type theory for languages and proof terms, while 027c defines
> program logic and relational semantics.
>
> **Status**: Draft. This document defines the core rules and trust boundary; consistency, strong
> normalization, and kernel correctness are deferred to subsequent formalization and auditing.
> Implementation proceeds along Tracks A/B/C of the design outline.

## 1. Abstract

This document extends the type core of YaoXiang from “HM inference + compile-time value dependence”
to a **complete Π/Σ**: dependent functions, dependent records (Σ), inductive families, universes,
definitional equality, proof terms, elaboration, termination/positivity checking, and erasure.

The extension retains the existing keywords and specification surface. The three existing
specification rules—(`Name: Type = { ... }` names a type/type family; a proof is a function
returning a proposition type; precondition = parameter types, postcondition = return type)—remain
unchanged; what changes is the **interpretation** of those rules:

- The type of an ordinary function parameter may depend on a runtime value
  (`(n: Nat) -> Vec(T, n)`), provided the value is known at runtime;
- Later fields of a record may depend on earlier fields. Σ is such a record and retains the record
  syntax;
- Function fields in variant declarations may return **any instance of the family**. These are
  inductive families and retain the variant syntax;
- Propositions remain types, and proofs remain terms. The kernel evolves from a “step replayer” into
  a dependent type checker;
- `q ∈ {0, 1, ω}` is demoted to an **erasure/ownership reading**. Compile-time evidence obligations
  are replaced by the kernel’s proof obligations.

The **trust structure** is similar to Lean 4: a small kernel checks core terms; elaboration,
coverage checking, termination heuristics, and SMT/tactics are producers outside the TCB. The sole
path to `Proved` is the kernel’s `check`. This document fixes that structure; maturity alignment is
deferred to later work.

## 2. Motivation

### 2.1 Three limitations of the existing system

**Limitation one: types can depend only on values known at compile time.** RFC-011 §4.1 treats a
“type-position reference” as a strength assertion, yielding `q=0` (compile-time value, erased at
runtime), followed by a four-source evidence check at each call site. This design makes
`Array(T, N)` and `Matrix(T, Rows, Cols)` usable, but blocks “types depending on runtime values”:
when `y` in `f(y)` is a runtime value, the old rules can only reject it (the issue #529 ruling; see
RFC-011 §4.1 and RFC-027 §3.4), or require the author to turn `y` into a compile-time constant.

**Limitation two: Σ is only a restricted form of “record + evidence field.”** RFC-027 §14 already
allows record fields to refer to preceding fields and uses the `space=Proof` criterion to erase
evidence fields. However, the `P` in `w: P(v)` is restricted to registered proof families, so field
types are not yet arbitrary dependent types. The **data** portion of Σ (`snd: B(fst)`, where `B` is
a runtime-indexed type family) is not yet a first-class type.

**Limitation three: proofs are certificate steps or Bool executions, not yet proof terms.** The
`Certificate` in RFC-027 §4 is a transitional form: an external producer submits steps and the
kernel replays them. Its expressive range is limited to first-order derivations. Dependent-type
proofs such as “for every `n`, `append` preserves the length of `Vec(T, n)`” remain outside that
range. Bool proof functions are merely interpreter executions during migration, and their trust
assumptions have not yet been encoded in the type system.

### 2.2 Why a complete Π/Σ is necessary

The verification layer aims to **accept code written by AI/LLMs and humans**, with **independently
checkable proofs** as its criterion. This requires:

1. **Value-dependent quantifiers**: the relational specifications in 027c must be able to express
   `forall n: Nat, Vec(T, n) -> ...` and `forall s: State, {P(s)} c {Q(s)}`. These quantifiers
   exceed the expressive range of type families with only compile-time-constant parameters.
2. **Proof terms**: proposition = type and proof = term. The kernel checks proofs under the same
   rules used to check terms such as `add(a, b): Int`. Certificates remain available for external
   lemma/axiom libraries.
3. **Inductive families**: `Vec`, `Eq`, `Fin`, `List`, and `Le` are everyday vocabulary for
   specifications and proofs. Enums/records are strict subsets of these, and concepts such as
   “length,” “index,” and “induction hypothesis” lie outside their expressive range.
4. **Erasure discipline**: proofs, types, and indices are erased from the runtime layout. Otherwise
   “verification” would change program behavior and make acceptance results untrustworthy.
5. **A unified term world**: types, propositions, proofs, programs, and resources share one term
   language. Otherwise every new verification feature would require a second language, violating the
   discipline established in RFC-027 §4.

### 2.3 Relationship to prior rulings

- **The issue #529 ruling** (see RFC-011 §4.1 and RFC-027 §3.4) concluded that “types do not depend
  on runtime values.” This document overturns that conclusion. The verification layer requires a
  complete Π/Σ: ordinary bindings and type families must be able to depend on runtime values. Issue
  #529 reserved Π/Σ for a final-stage solution; this document follows that path. The compile-time
  singleton semantics of `n: N` are retained (§4.7).
- **Issue #529** laid out three routes for dependent types (singletons/existential
  packaging/complete Π/Σ). This document takes the third route; §7 describes the boundaries of the
  first two.
- **Issues #535 / #536**: the `defeq` kernel and the restricted implementation of Σ records are
  already in place. This document generalizes them to the complete form.
- **RFC-011**: 011 retains the **surface** and examples of generics/value dependence; 011c carries
  the core. The q=0 call-site evidence in 011 §4.1 is replaced in 011c by proof obligations (§5.6),
  requiring one revision to RFC-011.
- **RFC-027**: 027 retains the tri-valued `CheckVerdict`, `LogicSignature`, and producer trust
  model. 011c extends the object checked by the kernel from `Certificate` steps to proof terms,
  while retaining certificates for external lemma/axiom libraries (§5.8).

### 2.4 Non-goals

- The specification keyword set remains unchanged (`theorem`/`requires`/`ensures`/`Prop`/`by` and
  others remain absent);
- The verification layer and programs use the same terms and file suffixes. The translation pipeline
  to Coq/Lean is future work;
- Program logic and relational semantics are carried by 027c;
- Number theory, arithmetic decision procedures, units, and physical libraries: the core provides
  only `Nat`/`Int` and `add`/`mul` reductions for use as indices. Widening, overflow, arithmetic
  lemmas, and domain-library proofs move to `LibraryRef`/P7;
- The tactic language, SMT proof producers, and IDE are implementation-phase work;
- Formal verification of the kernel and maturity alignment with Lean 4 are future work.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                                 |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressiveness  | Can express `Vec`, `Eq`, `Fin`, `Le`, `Sigma`, and `Exists`; can prove that `append` preserves length and that `head` requires non-emptiness              |
| Trustworthiness | The kernel is small, pure, and auditable; the sole path to `Proved` is the kernel; `unsat`/tactics remain outside the TCB                                 |
| Checkability    | Proofs are core terms checked by the kernel; the criterion uses only core terms                                                                           |
| Compatibility   | Existing valid programs not reclassified as inductive families retain their behavior; the old q=0 subset is a special case; `n: N` semantics are retained |
| Diagnosability  | Errors provide “general rule + minimal counterexample + remedy”; see the shape in §5.12                                                                   |
| Evolvability    | Core rules are separated from elaboration; rule changes go through an RFC; heuristics remain in elaboration                                               |

### 3.2 Rule budget

**The syntax rule set of this document remains unchanged.** The syntax surface makes two changes and
adds two elaboration/kernel rules:

1. **Generalize one existing declaration rule**: the return type of a variant field changes from
   “must be `Self`” to “any instance of the family.” This is the inductive family in §4.4. `Self` is
   a special case.
2. **Remove one restriction**: type positions may contain only compile-time values (the issue #529
   ruling). After removal, ordinary bindings may depend on runtime values; the compile-time
   singleton semantics of `n: N` are retained.
3. **Add an implicit quantification rule for index variables**: unbound free variables in
   constructor field types are implicitly universally quantified over index variables, with indices
   unified when the constructor is applied (§4.4, §5.6).
4. **Add a space template rule**: the usage reading of a family application is instantiated from the
   template registered in the declaration. The `space` reading expands to `Data`/`Proof`/`TypeLevel`
   (§5.1).

The rule-budget gate is answered point by point below:

| Question                                                                        | Answer                                                                                                                                                                                                                                                                                     |
| ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Which rule was added? Which old rule was removed?                               | Two rules were added (implicit quantification of index variables and space templates); the syntax rule set remains unchanged; the restriction that type positions accept only compile-time values was removed; q=0 call-site evidence obligations are replaced by kernel proof obligations |
| Is this merely a local desugaring of existing rules?                            | Yes: Σ = dependent records; inductive families = an extension of the variant rule; Π = the dependent interpretation of the existing function type; the term language remains unique                                                                                                        |
| Can it express three cross-domain examples?                                     | Yes: §4.8 gives three—shopping carts (business), `Vec/append` (data structures), and projectiles (physics). The four examples in §2.8 of the design outline are written in the current syntax and serve only as background                                                                 |
| What is the prediction cost for new users and AI systems?                       | The basic specification surface remains stable (3 rules + 2 conventions); advanced rules (inductive families, universes, q) are isolated, so users writing business specifications need not memorize them                                                                                  |
| Can errors be explained in one sentence with a general rule and counterexample? | Yes: §5.12 provides the shape for each error category                                                                                                                                                                                                                                      |

**Known costs**:

- The core type theory is a research-grade engineering effort: elaboration, defeq, universes,
  inductive families, erasure, performance, and error messages are all long-term work;
- The kernel grows: dependent type checker + defeq + universes/positivity/erasure + axiom library;
- Existing HM/`MonoType`/monomorphization must be migrated; coexistence of two semantics is the
  largest risk (§8.3);
- “Complete” and “mature” are different things: Lean 4’s kernel has undergone years of auditing and
  formal research, whereas this document aligns only the trust structure.

## 4. Proposal

### 4.1 A unified term world

The core has only one term language. Types, propositions, proofs, and programs are all terms; `Type`
is the universe of terms; `space` is a term’s **usage reading** (Data/Proof/TypeLevel). There is
only one universe system, `Type_i`.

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

`Γ` is the **type context**: variable bindings plus propositional assumptions. Assumptions are
variables of Proof type. Γ has only one binding channel (a revision to RFC-027 §4.2, §5.8).

### 4.2 Π: dependent functions

The existing function type `(x: A) -> B` is already in the syntax; this document changes only its
interpretation:

- When `B` does not reference `x`, it is an ordinary function type;
- When `B` references `x`, `x` may be a runtime value. `B(x)` is a dependent type;
- Type parameters `(T: Type)` remain implicit and erased; ordinary value parameters are explicit.
  Explicit type arguments remain legal (`f(Int)(x)` is an explicit Π application, i.e. the explicit
  instantiation in RFC-011 §1.4);
- The result type of `f(a)` is `B(a)`; `a` may be a runtime term;
- β/η are rules of definitional equality (§5.4).

```yaoxiang
# Existing form: the return type does not depend on the parameter
add: (a: Int, b: Int) -> Int = a + b

# New interpretation: the return type depends on the parameter
replicate: (T: Type, n: Nat, x: T) -> Vec(T, n) = ...
```

`n` is a runtime parameter; the type of `replicate(3, x)` is `Vec(T, 3)`. The old system required
`n` to be a compile-time constant because it appeared in a type position; 011c removes that
requirement.

### 4.3 Σ: dependent records

Σ is the dependent form of a record and retains the record syntax:

```yaoxiang
Sigma: (A: Type, B: (A) -> Type) -> Type = {
    fst: A,
    snd: B(fst),
}
```

- Later fields may refer to earlier fields. This extends the existing rule from RFC-027 §14: the
  type of `snd` is `B(fst)`, and `fst` may be a runtime field;
- Construction: `Sigma(A, B)(a, b)`; projections: `p.fst`, `p.snd`;
- Pairing retains the record-construction syntax; the `Σ` keyword remains absent;
- Tuples `(T, U)` remain unchanged;
- If `B(a)` is in Proof space, `snd` is a proof field and is erased under §5.7. If `B(a)` is Data,
  `snd` is a runtime field.

`Sigma` is Data (it carries a witness). Logical existence uses the prelude’s `Exists` (Proof, with
the witness erased):

```yaoxiang
Exists: (T: Type, P: (T) -> Type) -> Type = {
    pack: (w: T, p: P(w)) -> Self,
}
```

The two have the same payload shape (witness + proof) but different usage readings: a `Sigma` value
can be projected as data, whereas an `Exists` value is used only in proofs, and its witness may be
eliminated only within Proof space (§5.7’s elimination restriction). In v1, the only user-facing way
to express an existence proposition is the prelude’s `Exists`; user-defined Proof records carrying
witnesses must be registered (Q3).

### 4.4 Inductive families: extending the variant rule

The existing variant rule (RFC-010) requires all fields of the type body to be function types whose
return type becomes `Self` after substitution. 011c extends it to:

> **All fields of the type body are function types; every field returns an application of this
> family at some index expression. If this holds, all fields are promoted to constructors;
> otherwise, the entire declaration is a record.**

`Self` is a special case of “an application of the family at its head parameters.” There is only one
new elaboration rule:

> **Unbound free variables in constructor field types are implicitly universally quantified over
> index variables; the indices are unified when the constructor is applied.**

This rule is part of the variant rule. The GADT form retains the existing syntax;
`forall`/`where`/`data` remain absent.

```yaoxiang
# Natural numbers: no indices; constructors return Self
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

`k` is a free index variable in `Vec.cons`, `Fin.fzero`, and `Le.le_s`; it is unified from the
expected type/argument type when the constructor is applied. In `Vec(Int, 3).cons(head, tail)`,
`k=2` follows from `tail: Vec(Int, 2)` and the result index `Nat.succ(k)=3`.

**Scope of index unification** (§5.3): first-order, constructor form. `Nat.succ(k)`, `0`, variables,
and **reductions** of `add`/`mul` may participate. `k + 1` is written as `Nat.succ(k)` to preserve
constructor form. This ensures that unification is decidable and errors are explainable.

### 4.5 Universes

`Type` remains the only visible universe name:

- Internally, there is `Type_0 : Type_1 : Type_2 : ...`, cumulative (`Type_i ⊆ Type_j`, `i ≤ j`);
- Source-level `Type` expands to a fresh layer variable (universe metavariable); `Type: Type` is
  rejected at the same level;
- Source code writes only `Type`; the layer is inferred/generalized during elaboration;
- The layers of Π/Σ/inductive families are upper bounds over the layers of their parameters and
  fields; the system is predicative;
- When layer constraints cannot be solved, report “universe inconsistency” with a minimal
  counterexample. `Type: Type` is rejected at the same level.

```yaoxiang
Point: Type = { x: Float, y: Float }   # Point : Type_0
List: (T: Type) -> Type = { ... }      # List : Type_0 -> Type_0
```

### 4.6 Propositions and proof terms

- A proposition is a type; a proof is a term of that type. RFC-027 already established this mental
  model; 011c grounds it in the kernel.
- The prelude provides the following connectives, without changing the keyword set:

```yaoxiang
# Void/Never are respectively the carriers of True/False (the “Never and Void” subsection of RFC-011)
And: (P: Type, Q: Type) -> Type = { pair: (P, Q) -> Self }
Or: (P: Type, Q: Type) -> Type = { inl: (P) -> Self, inr: (Q) -> Self }
Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }
```

`And`/`Or`/`Exists`/`ExistsI` are prelude types. User-defined Proof inductive families must be
registered within the v1 scope defined by Q3.

- The usage readings of `And`/`Or`/`Exists` are instantiated from the **space templates** registered
  by their declarations (§5.1): `And`/`Or` use the “join of argument spaces”; when `P` and `Q` are
  both Proof, they are Proof; if either is Data, `And` is a data product and `Or` is a data sum.
  `Exists` is registered as Proof, with its witness field erased.
- **Two forms of existence propositions, with separate responsibilities**:

  ```yaoxiang
  # Hidden witness: proofs only; rec can eliminate only into Proof
  Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }

  # Witness in an index position: the constructor field contains only p : P(w) (P(w) is Proof) ⇒ the singleton-elimination criterion permits large elimination to Type
  ExistsI: (T: Type, P: (T) -> Type, w: T) -> Type = { mk: (p: P(w)) -> Self }
  ```

  - `Exists`: the witness is hidden in a field and erased. The index cannot recover the witness, so
    `rec` can eliminate only into `Proof` (§5.7’s singleton-elimination criterion). It is suitable
    when only a proof is needed and the type is never extracted.
  - `ExistsI`: the witness is moved into an index position. When `P(w)` is Proof, all fields of `mk`
    are in Proof space, and the family satisfies the singleton-elimination criterion. `rec` may
    therefore eliminate into `Type`. It is suitable when a type must be computed from an existence
    proposition, such as type-level existence or existence of a length/dimension.
  - The cost is that the witness must appear explicitly in the type and signature. The benefit is
    that proof irrelevance and large elimination coexist.

- `Eq` is an inductive family in Proof space; `refl` is its only constructor; `J` is supplied by the
  recursive child (§5.3).
- `Assert`/`IsTrue` retain the semantics of RFC-011 §4.3: `true → Void`, `false → Never`. They are
  in Proof space. When a Boolean condition is unknown at runtime, RFC-027 §11’s dispatch is used
  (compile-time decision/runtime check/proof obligation).
- `Void`/`Never` are degenerate types: `Never` has no constructors and permits elimination into any
  space (ex falso); `Void` has exactly one constructor with no fields and likewise permits
  elimination into any space. Both satisfy §5.7’s elimination restrictions. The `Never <: T` subtype
  reading (RFC-011) is implemented in the core by this elimination rule, with the SPEC side
  synchronized accordingly.
- **Propositions and data share `Type_i` (already ruled)**: there is only one universe system, and
  `space` is a usage reading. Erasure and elimination restrictions rely on `space` (Proof/TypeLevel)
  and the discipline in §5.7. References to `Prop` in design-outline A-08, §10.2a, §10.2b, and §13.1
  are changed to `space` in the same commit.

### 4.7 Specification surface: the three rules remain

The specification surface still consists of only three rules + two conventions (design-outline
§5.1a):

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function returning a proposition type;
3. Precondition = parameter types; postcondition = return type.

The specification surface has the same keyword set as 011/010/027
(`theorem`/`requires`/`ensures`/`invariant`/`by`/`Prop` are all absent). The compile-time singleton
semantics of `n: N` are retained: when `N` is a compile-time value, `n: N` remains a singleton type
(the pinning in RFC-011 §4.1); when `N` is a runtime value, write an ordinary dependent type
(`(n: Nat) -> ...`) or `n: Nat` plus an equality proposition. Singleton types remain restricted to
compile time. This boundary is a v1 compatibility commitment; runtime singletons remain the open
question Q4.

```yaoxiang
Money: Type = { amount: Int, currency: Currency }
TotalOptEquiv: (cart: Cart) -> Type = { ... }
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }

# Precondition = parameter types; postcondition = return type
g: (x: Positive(x)) -> Int = ...
f: (x: Int) -> (r: NonNegative(r)) = ...
```

### 4.8 Three cross-domain examples

**Business (shopping-cart total)**: `TotalOptEquiv` is a proposition type, and `total_opt_equiv` is
a proof function. The relation between the implementation and a reference implementation is defined
by 027c; 011c guarantees only that the types can express it and that the proof term can be checked.

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    total_eq: Eq(total(cart), total_ref(cart)),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = ...
```

**Data structure (`Vec/append`)**: types are specifications—the return type of `append` carries
`add(n, m)`; length preservation is carried by a proof term (structural induction on `n`, using the
recursive child’s induction hypothesis), and the kernel checks that proof term.

```yaoxiang
append: (T: Type, n: Nat, m: Nat) ->
    ((xs: Vec(T, n), ys: Vec(T, m)) -> Vec(T, add(n, m))) = ...
```

The prelude provides `add`/`mul` (`add: (Nat, Nat) -> Nat`, structurally recursive and transparent),
whose reductions participate in index unification (§5.3).

**Physics (horizontal momentum of a projectile)**: the state record contains refinement fields; the
postcondition of `step` is a momentum-conservation proposition. The numerical/unit library is part
of P7; 011c provides only dependent types and proof terms.

```yaoxiang
Projectile: Type = {
    x: Float, y: Float,
    vx: Float, vy: Float,
}
HorizontalMomentumConserved: (s0: Projectile, s1: Projectile) -> Type = {
    momentum_eq: Eq(s0.vx, s1.vx),   # mass is normalized to 1; the general case is written as Eq(mul(m, s0.vx), mul(m, s1.vx))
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

| Existing form                                                                                                                           | After 011c                                                                                                                                                                 |
| --------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Point: Type = { x: Float, y: Float }`                                                                                                  | Unchanged (record)                                                                                                                                                         |
| `Option: (T: Type) -> Type = { some: (T) -> Self, none: () -> Self }`                                                                   | Unchanged (variant; returning `Self` is a special case)                                                                                                                    |
| `Array(T, N)`, `Matrix(T, Rows, Cols)`                                                                                                  | Unchanged (compile-time value dependence is a special case)                                                                                                                |
| `factorial: (N: Int) -> (k: N) -> Int`                                                                                                  | Unchanged (`n: N` is a compile-time singleton; q=0)                                                                                                                        |
| `f: (N: Int) -> (n: N) -> Int = (n) => n + N`                                                                                           | v1 still requires `N` to be known at compile time (`n: N` is a singleton); runtime dependence is written as `(n: Nat) -> ...` (Q4)                                         |
| `replicate: (T: Type, n: Nat, x: T) -> Vec(T, n)`                                                                                       | New capability: `n` is used at runtime and appears in a type position; q=1/ω (Class D relaxation)                                                                          |
| `Vec: (T: Type, n: Nat) -> Type = { ... }`                                                                                              | New capability: constructors return different indices; the old syntax remains valid                                                                                        |
| `map2(Int, Int)(numbers, f)`, `List(Int)()`                                                                                             | Unchanged (explicit type argument = explicit Π application, RFC-011 §1.4)                                                                                                  |
| An existing declaration whose “field return type contains an unbound free variable” or “returns a family application other than `Self`” | Classification may change from record/rejection to inductive family/acceptance; matches are registered as Class D, and baselines are regenerated in the same commit (§8.3) |

### 4.10 Where existing type features go: GATs, conditional types, type families, and Σ

The current specification (`reference/language-spec/type-system.md`) already defines GATs (§6.2),
conditional types (§8.1), type families (§8.2), and dependent-record Σ (§8.3). This section maps
each of them to 011c’s core representation and gives its implementation/acceptance destination. None
remains in the state of “present in the specification but absent from the core.”

| Feature               | 011c core representation                                                                                                                                                                              | Existing implementation evidence                                                                                                                                                                                         | Destination and acceptance                                                                                                                                                                                                                                               |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Type family           | A definition or inductive family returning `Type` (§4.4): `Name: (params) -> Type = body` is a definition whose body is a type expression; recursion is constrained by the kernel’s termination check | `DependentTypeEnv`/`TypeFamily` cover the restricted subset used by `Assert`/evidence; core A-02/A-07 provide general definitions and inductive families                                                                 | B: retain the existing subset; full type-level matching/normalization is accepted through the P4 specification slice; no new keywords                                                                                                                                    |
| Conditional type `If` | A type family over `Bool`: `If(C, T, E) = Bool.rec (\lambda_. Type) T E C`; `Bool` is Data and permits large elimination into `Type`                                                                  | The source form in specification §8.1 is `match C { true => T, false => E }`; the current parser/elaborator does not evaluate `match` in type positions                                                                  | B: define `If` as a derived type family (a prelude definition, not a built-in type); elaboration of source-level type-position `match` is accepted in P4; until then, specification examples are read in their target form                                               |
| GAT                   | A **type-level field** of dependent-record Σ: the field’s space is `TypeLevel`, and later fields may refer to it (§4.3); a parameterized associated type is a field whose type is `\Pi ... . Type`    | Existing interface associated types use the interface type parameters from RFC-011a/b (implemented); parameterized GATs have no surface implementation, and the record model currently classifies only Data/Proof fields | B: extend the record model with `TypeLevel` fields and references from later fields; accept with the `Container` example in P4. Parts that cannot be absorbed (field projection/instantiation rules) are explicitly deferred and are not written back into the 011c body |
| Σ                     | Core `RecordType` (§4.3): later fields may depend on earlier fields; Proof fields are erased under §5.7                                                                                               | `record_model`/`EvidenceSlot`/`FieldPath` cover non-generic/generic evidence fields and type-level `b.w` access; complete dependent data fields and TypeLevel fields are not implemented                                 | B/P2: retain existing evidence semantics; construction/projection for complete Σ fields proceeds through P2 (kernel wiring) and P3 (path state); example slices are covered in P4                                                                                        |

**Conclusions**:

1. All four features have core representations and require no new keywords: type
   families/conditional types are definitions returning `Type`, GATs are TypeLevel fields of Σ, and
   Σ is a record;
2. The gap between implementation status and specification status is explicitly registered as phased
   work (B/P2/P3/P4). No feature remains in the state “promised by the specification but with no
   destination in the implementation”;
3. Before the corresponding phase lands, the examples in specification §6.2/§8.1/§8.2 are read in
   their **target form** and do not constitute an implementation promise. 011c introduces no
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

**Contexts**:

```text
Γ ::= · | Γ, x : T
```

A propositional assumption is simply a variable of Proof type. Γ has one kind of binding (variable
binding), and assumptions are the Proof-typed subset. This removes the channel by which RFC-027
§4.2’s `ProofStep.context` fabricated assumptions: proof terms may reference only variables in Γ,
and `Assumption` is a variable reference.

**Two readings of Γ**: in 027 §3.3/§12, Γ is the “set of path-condition assumptions at the current
program point”; in 011c, Γ is the “type-checking context.” At each program point, elaboration
materializes the former into Proof variable bindings (`h : P`) in the latter. The kernel accepts
only variable references from Γ (§5.8).

**Judgments**:

| Judgment         | Meaning                                            |
| ---------------- | -------------------------------------------------- |
| `Γ ⊢ t : T`      | The type of t is T                                 |
| `Γ ⊢ T : Type_i` | T is in universe level i                           |
| `Γ ⊢ T : σ`      | The usage reading of T is σ (Data/Proof/TypeLevel) |
| `Γ ⊢ t ≡ u : T`  | Definitional equality                              |
| `Γ ⊢ D ok`       | The inductive-family declaration is valid          |

**`space` judgments** (usage readings, three kinds):

- `Data`: runtime data (`Nat`, `Int`, `Float`, `Array`, `Vec`, `Sigma`, ordinary runtime records);
- `Proof`: proofs/proposition values (`Never`, `Void`, `Assert`, `Eq`, `Le`, `Exists`, `ExistsI`,
  `Acc`, and `And`/`Or` when all arguments are Proof); proof-irrelevant (§5.4);
- `TypeLevel`: types and type constructors (`Type` itself, functions such as `Vec` returning `Type`,
  type-level records/terms); erased in their entirety; proof irrelevance applies only to `Proof`;
- The `space` of `Π (x:A).B` is the `space` of `B` (when `B = Type`, it is `TypeLevel`);
- The `space` of a family application `F(args)` is the result of instantiating the **space
  template** registered by the declaration of `F` with the arguments. There are two kinds of
  template: **constant** (`Vec` is registered as Data, `Eq` as Proof) and **parameterized**
  (`And`/`Or` use the “join of argument spaces”: `Proof ⊔ Proof = Proof`,
  `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and any Data argument makes
  the result Data). `F` itself is `TypeLevel`. The `space` describes the usage of the
  **inhabitant**: the inhabitants of `Vec` are types (TypeLevel), the inhabitants of `Vec(T,n)` are
  data (Data), and the inhabitants of `Eq(T,a,b)` are proofs (Proof);
- The `space` of a record is Data if it has a Data field; otherwise TypeLevel if it has a TypeLevel
  field; otherwise Proof if all fields are Proof. Proof records such as `Exists`, which carry a data
  witness, are registered by the prelude/proof library (registration takes precedence over the
  structural default, §5.11);
- The `space` of an inductive family is registered by its declaration (prelude/proof library); the
  default is Data. Proof registration must pass the kernel’s elimination check (§5.7’s
  singleton-elimination criterion);
- **Unknown space** (type variables and uninstantiated generic parameters): elaboration uses an
  `Unknown` placeholder. All space variables must be solved by the end of elaboration; otherwise
  report “cannot determine space.” The kernel accepts only the three readings
  `Data`/`Proof`/`TypeLevel`; `Unknown` never enters the kernel;
- `space` is a reading used by the kernel/erasure pass. Source-level type positions contain only
  types. On the implementation side, the current reading is the binary `SortSpace = {Data, Proof}`
  (`src/frontend/core/types/eval/dependent_types.rs`). The three-valued system and template
  registration points will migrate during the implementation phase under §5.10, with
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

Cumulativity (§4.5) is the sole source of the rule `Type_i ⊆ Type_j`. The layers of
Π/records/inductive families are upper bounds over the layers of their parameters and fields
(`Type_max`).

**Records/Σ**:

```text
Γ ⊢ A_0 : Type_i    Γ, f_0:A_0 ⊢ A_1 : Type_j    ...
──────────────────────────────────────────────────
Γ ⊢ { f_0: A_0, f_1: A_1, ... } : Type_max(...)
```

- Field types form a **telescope**: `A_k` may refer to `f_0..f_{k-1}`;
- Constructor parameters follow data-field order; proof fields and type-level fields are absent from
  source-level constructor arguments (the rule from RFC-027 §14.2 is retained);
- Projection `p.f_k : A_k[p.f_0..p.f_{k-1}]`;
- η (records) is optional; v1 supports η only for single-field records/Σ, while η for multi-field
  records is deferred (§5.4);
- Records may be Data, Proof, or TypeLevel. All fields of a Proof record are erased, and elimination
  targets are limited to Proof/TypeLevel. TypeLevel records are erased entirely. Proof irrelevance
  applies only to Proof.

**Σ elimination restriction**: `Sigma` is Data and may be projected; `Exists` is Proof, and its
witness may be eliminated only within Proof space (it may be bound, but projecting it as data is
rejected). Both have the same payload shape but different usage readings, distinguished by the space
template registered in the declaration.

### 5.3 Inductive families

**Declaration**:

```text
D : (p_0 : P_0) -> ... -> (p_n : P_n) -> Type
D = { c_0 : (a_0_0 : A_0_0) -> ... -> D(indices_0),
      c_1 : ... }
```

- All head parameters `p_i` are treated as **indices** (a uniform index is what is usually called a
  parameter). Authors need not distinguish parameters from indices; the cost is that the motive must
  abstract over all head parameters (see “Recursive child” below). The recursive child instantiates
  uniform parameters as parameters; see the uniform-parameter entry under “Recursive child”;
- Every field `c_j` is a constructor: its return type is an application of `D` at some index
  expression. The index expression may refer to head parameters, constructor free variables, and
  constructor parameters;
- Unbound free variables in constructor fields (such as `k`) are implicitly universally quantified;
  indices are unified when the constructor is applied;
- A non-constructor field (one whose return type is not an application of `D`) means the entire
  declaration is a record (all-or-nothing, retaining RFC-010’s decision procedure);
- Constructor names are type-qualified (`Vec(Int,3).cons`), retaining RFC-010’s type-qualified form;
- Constructor proof fields and type-level fields are absent from source-level constructor arguments
  (consistent with records, §5.2).

**Validity** (`Γ ⊢ D ok`):

1. **Universes**: the layer of every field type is ≤ the layer of D. The layer of D is the upper
   bound over the layers of its head parameters and constructor parameters;
2. **Strict positivity**: `D` must not occur in a **negative position** in a constructor parameter
   type. In v1, the accepted forms are direct construction as a parameter type (`D(...)`) or
   occurrence in a strictly positive container (the codomain of a Π, a strictly positive field of a
   record/inductive family). `D` must not occur in its own index expressions. Nested/higher-order
   occurrences are deferred (conservative rejection, at the cost of completeness);
3. **Constructor return types**: the return type must be an application of `D`. Free variables in an
   index expression must be head parameters, constructor parameters, or constructor free index
   variables (the `k` in `Fin.fzero` is of the latter kind);
4. **Distinguishability**: constructors are distinguished by name/ordinal. Index unification is
   limited to first-order constructor form (`0`, `Nat.succ(k)`, variables, reducible `add`/`mul`).

**Recursive child**: each inductive family generates `D.rec`. Given constructor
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

- **Case parameters = constructor parameters + one induction hypothesis per recursive field**
  (`ih_k`). Proofs such as length preservation for `append` rely on `ih_k` to perform induction on
  `n`; without it, induction on `n` is impossible;
- **Uniform-parameter instantiation**: if the p-th result index of every constructor is exactly its
  p-th binding, then head parameter p is uniquely determined by the index of the eliminated term.
  The recursive child first instantiates these bindings from that index, then abstracts over the
  remaining indices and the eliminated value. Without this step, the `nil` branch of `Vec.append`
  would have to use `ys : Vec(T,m)` as `Vec(T′,m)`, and dependent-parameter proofs would fail kernel
  checking;
- **ι**:
  `D.rec motive case_0.. (c_j a_0..a_m) ≡ case_j a_0..a_m (D.rec motive case_0.. a_k)_{k ∈ R_j}`—the
  induction-hypothesis positions are filled by recursive calls;
- **Result layer of the motive**: `Type_k` is arbitrary (predicative MLTT permits small inductive
  families to eliminate largely). The layer of `D` is the upper bound over the layers of its head
  parameters and constructor parameters (§4.5). Unsolvable layer constraints produce “universe
  inconsistency”;
- **Elimination target**: when `D` is Data, the motive result may have any space. When `D` is Proof
  or TypeLevel, the motive result is limited to Proof or TypeLevel. When `D` is Proof, **large
  elimination** (motive result `Type`) is permitted only for families satisfying the
  singleton-elimination criterion (§5.7);
- Both `Never` (zero constructors) and `Void` (one constructor with no fields) satisfy the
  singleton-elimination criterion and may eliminate into any space;
- Coverage checking is performed by elaboration. The kernel checks only the type of the
  recursive-child term. The coverage checker lies outside the TCB: if it misses a case, the
  generated recursive-child term lacks an argument or has the wrong type, and the kernel rejects it
  (§5.11).

**Pattern matching**: source-level `match` is compiled by elaboration into a recursive child. Index
refinement (`n = Nat.succ(k)`) is generated by unification. Impossible cases (such as `cons` for
`Vec(T,0)`) are generated through index disjointness/`Never` elimination, so the source needs no
`absurd`/`impossible` keyword.

**Inductive-family examples** (type-checking highlights):

- `Vec(T,3).cons(h, t)`: the result index `Nat.succ(k)=3` implies `k=2`; `t: Vec(T,2)`; the
  constructor parameters are `head:T, tail:Vec(T,2)`; it passes;
- `Vec(T,0).cons(h, t)`: `Nat.succ(k)=0` has no solution, so the constructor is unavailable; report
  “index mismatch” with both indices;
- `head(v: Vec(T, Nat.succ(n)))`: the index `0` of `nil` is disjoint from `Nat.succ(n)`, so that
  case is impossible; `cons` is available, and only the cons case is generated for the motive;
- The `refl` constructor of `Eq`: `Eq(T,a,a)`; it can be constructed over `Eq(T,a,b)` only when
  `b=a`. The motive of `J` reduces to `motive(a, refl)` in the refl case;
- The `rec` eliminators for `Exists`/`Or`/`Le` may eliminate only into Proof. When the motive result
  is `Type`, the kernel rejects it under the singleton-elimination criterion (the witness of
  `Exists` is a field; `Or`/`Le` each have two constructors; §5.7);
- `And(P,Q)` has all fields in Proof space when P/Q are Proof. Its sole constructor `pair` passes
  the singleton-elimination criterion. When P/Q are Data, `And` is a Data family and the criterion
  does not apply.

### 5.4 Definitional equality

```text
t ≡ u  ::=  α | β | δ | ι | η | proof-irrelevance
```

- **β**: lambda application;
- **δ**: unfolding of **total/transparent** definitions; partial/opaque definitions remain opaque
  (§5.5);
- **ι**: computation of a recursive child on a constructor;
- **η**: function extensionality; optional for Σ/single-field records; η for multi-field records is
  deferred;
- **Proof irrelevance** (already ruled, Q2): if `Γ ⊢ T : Proof`, any two terms of that type are
  definitionally equal. `TypeLevel` is excluded (`Nat` and `Bool`, as type values, remain
  distinguishable). This is the basis for erasure and exchange of record proof fields; the guard is
  the `space` reading;
- **Proof irrelevance paired with large elimination**: proof irrelevance makes inhabitants of Proof
  types indistinguishable. Large elimination of a Proof family (motive result `Type`) must
  additionally satisfy the **singleton-elimination criterion** (§5.7). Under proof irrelevance, `Or`
  is semantically singleton-valued but has two constructors, so the criterion rejects large
  elimination. The witness of `Exists` is a field and cannot be recovered from the index, so the
  criterion rejects it. For `And(P,Q)` with P/Q in Proof space, all fields are Proof, so the
  criterion permits it. Without this restriction, the equality of two `pack` terms for
  `Exists(Nat, P)` would imply `Bool ≡ Nat`;
- **K** (uniqueness/reflection elimination for `Eq`) follows the registered-axiom route (Q11).

**Normalization**:

- The kernel uses NBE/WHNF + lazy δ; fuel is only defensive;
- Strong normalization of transparent fragments is expected to follow the standard MLTT/CoC result,
  provided the rule set in this document (proof irrelevance + singleton-elimination criterion +
  cumulative universes + inductive-family ι) remains coherent. This property is deferred to
  subsequent formalization and auditing;
- Exhausting fuel causes type checking to fail with `Unproven`;
- Partial definitions remain opaque; their equalities may be used only through axioms/contracts
  (§5.5).

### 5.5 Termination and partiality

**The core accepts only structural recursion**:

- The recursive child `D.rec` is the sole recursive construct; it descends through constructors;
- `fix` appears only on the program side and is opaque to the kernel. The core syntax for
  proofs/types contains only recursive children;
- The termination checker therefore remains outside the TCB. If elaboration passes non-structural
  recursion off as a recursive child, the generated term has the wrong type (the case signature does
  not match the motive instance), and the kernel rejects it. Elaboration’s termination heuristic
  determines only **which source programs are accepted**; kernel reliability follows from “accept
  only recursive children + perform kernel positivity checking” (§5.11).

**Source-level total functions**:

- Structural recursion, descending `match`, and explicit measures (RFC-027a) are attempted by
  elaboration and compiled into recursive children;
- Successful compilation means total/transparent and permits kernel unfolding;
- Failed compilation makes the definition partial/opaque. The kernel keeps it opaque, and
  specifications may use it only through contracts/axioms;
- This is a **conservative** acceptance criterion: rejecting valid total functions is a completeness
  problem.

**Partiality**:

- General recursion remains on the program side. The proof/type core accepts only structural
  recursion;
- Equations of `partial` definitions remain opaque. A proof using one must register it as an
  axiom/contract (trust surface, §5.11);
- **An opaque constant is an axiom**: partial/opaque definitions are unproved axioms to the kernel.
  When they enter `signature`, they must register an id, proposition, and hash and use the same
  audit path as user axioms. An unregistered opaque constant cannot be referenced in a proof term,
  and the kernel reports “unregistered constant”;
- The semantics/resources of runtime `fix` are handled by RFC-039’s execution layer.

**Mutual recursion/well-founded recursion**: v1 supports only structural recursion and single-family
recursive children. Mutually recursive SCCs, `Acc`-based well-founded recursion, and measure
composition are deferred (Q7).

### 5.6 Elaboration

**Bidirectional checking**: `check(Γ, t, T)` / `infer(Γ, t)`; metavariables, unification, and the
occurs check. Type parameters are inserted implicitly; explicit type arguments are explicit Π
applications. Ordinary value parameters are explicit.

**Universes**:

- `Type` expands to a fresh level metavariable. Level constraints (`i ≤ j`) are collected, solved,
  and generalized;
- Unsolvable constraints produce “universe inconsistency” with the minimal cycle. `Type: Type` is
  rejected at the same level;
- Level syntax remains implicit (Q1). Internal attributes/library annotations are used when
  necessary, keeping the source clean.

**Index unification**:

- First-order constructor form: `Nat.succ`/`0`/variables/reducible `add`/`mul`;
- The unification scope is limited to constructor form; `k + 1` is written as `Nat.succ(k)`;
- Undecidable or ambiguous cases report “cannot infer index,” with expected/actual values and a
  suggestion to use constructor form explicitly;
- Index-unification failures become type errors (the E1002 family). `Unproven` is reserved for
  failed proof obligations.

**Implicit parameters**:

- Type parameters (kind `Type`) are implicit;
- Constructor free-index variables are implicit;
- Ordinary function value parameters are explicit by default. The old q=0 “call-site evidence” is
  replaced by the kernel’s proof obligations (the q revision in this section);
- Inference failures report “cannot infer implicit parameter,” with candidates and an explicit form;

**Revision of q** (relative to RFC-011 §4.1):

- q is an **erasure/ownership reading**: `q=0` means the binding is erased from the runtime layout;
  `q=1/ω` means it is retained (Move/Dup are defined in RFC-009);
- q is determined by use analysis/the erasure pass. The condition for `q=0` is that neither runtime
  computation nor layout needs the value; otherwise it is `q=1/ω`;
- The old strength assertion “reference in a type position ⇒ q=0” is **retired**. A type-position
  reference now means only type dependence;
- The old “four sources of evidence at the call site” **type-checking** obligation for q=0 is
  retired. Proof obligations for `Assert`/propositions are handled by the kernel/027’s dispatch;
- The singleton/pinning rules for `n: N` are independent of q: it remains a singleton type and is
  checked under RFC-011 §4.1. This revision retires only the rule under which an ordinary value
  parameter was forced to q=0 by a type-position reference and then required four-source evidence;
- **Registration point and cross-module propagation**: q’s registration point moves from the
  strength assertion in the signature (currently `ast::Param.quantity`) to the erasure/use-analysis
  result. Exported function signatures must carry the q of every parameter. Otherwise, the call-site
  argument view and the implementation-header binding view cannot be derived from one another
  (RFC-011 §4.1);
- **Derived views and diagnostic codes**: the “call-site argument view / implementation-header
  binding view” and the counting rules for E1011/E1112 in RFC-011 §4.1 now take the erased q as
  input;
- **RFC-009 wiring**: the sentence “q=0 is driven by the strength assertion in RFC-011 §4.1” is
  revised in the same commit (§8.2, §10.3);
- Existing accepted programs remain valid: they already used q=0 values only in type positions or
  had compile-time evidence. The new rules make “type-position reference plus runtime use” legal
  rather than erroneous (Class D relaxation).

**Boundary of `n: N`**:

- When `N` is a compile-time value, `n: N` remains a singleton type (pinned). The value may exist at
  runtime and may be erased/constant-folded;
- When `N` is a runtime value, v1 keeps `n: N` restricted to compile time: report an error and
  suggest `(n: Nat)` plus an equality proposition. Runtime singletons remain Q4;
- This boundary preserves the compatibility surface of the issue #529 ruling while ordinary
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
| Dependent data fields (Σ’s `snd: B(fst)`) | Type dependence        | Witness/data retained as needed                                     |

**Discipline**:

- **Elimination matrix**: Data may eliminate into any space (data may be used in proofs); TypeLevel
  may eliminate into TypeLevel or Proof; Proof may eliminate into Proof, while large elimination
  into TypeLevel is constrained by the singleton-elimination criterion below. Proof/TypeLevel
  elimination must not produce Data, except for `Never` and `Void`;
- **Singleton-elimination criterion (large elimination of Proof families)**: when `D` is in Proof
  space, a recursive child whose motive result is `Type` may be used only if **D has at most one
  constructor and every non-Proof field can be recovered from the index (elimination introduces no
  new information)**. Satisfied by: `Eq` (one constructor, `refl`, with no fields), `Void`, `Never`,
  `Acc` (its constructor field is a function returning `Acc`, and `x` is an index), `And` when P/Q
  are Proof (one constructor `pair`, all fields in Proof space), and `ExistsI` (the witness is in an
  index position and constructor field `p` is in Proof space). Not satisfied by: `Exists` (the
  witness is a field and cannot be recovered from the index), `Or` (two constructors), and `Le` (two
  constructors). These may eliminate only into `Proof`;
- **Why this must be tightened**: proof irrelevance makes any two `pack` terms for `Exists(Nat, P)`
  definitionally equal. If large elimination into `Type` were also allowed, then
  `F (pack 0 _) ≡ F (pack 1 _)` would imply `Bool ≡ Nat` (§5.4). Downgrading proof irrelevance to a
  propositional axiom does not close the hole: `cong F` gives `Eq(Type, Bool, Nat)`, while
  `Bool = Nat` is refutable in MLTT (take the inverse function `e⁻¹ : Nat -> Bool`;
  `0`/`succ 0`/`succ (succ 0)` fall into two values, the pigeonhole principle gives `i ≠ j`, yet
  `e⁻¹ i = e⁻¹ j`, and injectivity of `e` then gives `i = j`). Lean 4 and Coq similarly permit large
  elimination from `Prop` only under singleton-elimination conditions;
- **Precise form of the criterion and `Acc`**: the criterion is “elimination introduces no new
  information.” The standard `Acc` constructor is `acc : (∀ y, r y x -> Acc r y) -> Acc r x`; `x` is
  an index, and the constructor field is a Proof-valued function returning `Acc`. Elimination
  introduces no new data information, so large elimination via `Acc.rec` is safe. Lean 4 uses it to
  support well-founded recursion. By contrast, the `w` of `Exists` is a field and cannot be
  recovered from the index, so elimination extracts data from an irrelevant proof. Under proof
  irrelevance, `Or`/`Le` are semantically singleton-valued, but each has two constructors, so the
  singleton-elimination criterion rejects them. The criterion examines constructor shape and index
  recoverability. v1 supports only structural recursion (Q7), but the criterion is written precisely
  to leave room for well-founded recursion in Q7;
- **Record/constructor fields**: proof fields and type-level fields are erased field by field
  according to `space`. Proof fields in Data records are absent from the runtime layout (retaining
  RFC-027 §14.6);
- **Singletons/indices**: the runtime representation of `Vec` is a tagged list, and the length index
  is erased. If the `n` in `Array(T,n)` is used for layout, it takes `q=1/ω`; if it is used only in
  a type, it is erased;
- **Singletons/`n: N`**: v1’s compile-time singleton types retain their existing representation (the
  value is a literal/constant);
- **Code generation**: core → erased IR; constructor tags + data fields. Index refinement in `match`
  is completed at compile time, and runtime dispatch is by tag only. Proof arguments are erased at
  call sites;
- **Trust boundary**: the erasure pass is a code-generation trust surface. An erasure error
  manifests as incorrect runtime behavior and does not affect the kernel’s logical conclusions.
  Erasure correctness relies on testing and auditing.

### 5.8 Interface with the RFC-027 kernel, certificates, and SMT

**Kernel entry point**:

```text
Kernel::check(Γ, term, type, signature) -> Result<(), CheckError>
```

- `Γ` is the real type context. Assumptions are variables, and Γ comes only from the real type
  context (path conditions are materialized into Proof variables in Γ by elaboration; §5.1).
  `Assumption` is a variable reference;
- `signature` supplies axioms/external lemmas/rules/libraries. Axioms and opaque constants must be
  registered, hashed, and auditable (§5.5);
- `check` is a pure function that performs only rule checking. Exhausting fuel causes
  failure/`Unproven`;
- Design-outline §4.9 originally wrote `Kernel::check(signature, proof_term, proposition, Γ)`. That
  section notes that the parameter order follows RFC-011c; this document uses
  `(Γ, term, type, signature)`.

**Relationship with `Certificate`**:

- Internal proofs use proof terms. `Certificate`/`ProofStep` remain for external lemma/axiom
  libraries (SMT adapters and lemma-producing tactics);
- An external lemma is a `lemma(id)` constant. Its proposition is in `signature`. Its evidence is
  either a core proof term (checked recursively) or an external certificate (replayed under
  registered rules);
- The sole path to `Proved` is successful `check`. The tri-valued `CheckVerdict` remains at the
  orchestration layer (the implementation-side `ProofResult = Result<(), ProofFailure>` is binary;
  the risk of coexistence is unified by an RFC-027 revision, registered in design-outline §9.2);
- `unsat` provides only candidates. An `sat` model becomes `Disproved` only after conversion into a
  kernel-checkable counterexample/certificate (retaining RFC-027 §8);
- SMT adapters produce proof terms/lemmas/certificates. An `unsat` result for an unregistered theory
  must not enter `Proved` (retaining RFC-027 §8.3).

**Revisions to existing RFCs** (the authoritative table of clause mappings; §10.3 lists only rules
newly added or removed by this document):

| Clause                              | Current state                                                                                     | 011c                                                                                                                                                                                                                                               |
| ----------------------------------- | ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check`                  | Three parameters + certificate steps                                                              | Four parameters, `(Γ, term, type, signature)`; proof terms are primary, certificates are used for external lemmas; this is the same set of parameters as design-outline §4.9                                                                       |
| §4.1 `SortSpace`                    | Per-family `space` in signatures                                                                  | `space` becomes a type judgment plus declaration-registered space templates. Records/Π are computed structurally, while inductive families are instantiated from templates. The value domain expands from binary to tri-valued, adding `TypeLevel` |
| §4.2 `ProofStep.context`            | Certificates carry Γ                                                                              | Removed. Assumptions may come only from the real Γ; path conditions are materialized into Proof variables in Γ by elaboration                                                                                                                      |
| §4.3 Proof functions                | `ExplicitProof(AstNodeId)`                                                                        | Proof terms checked directly by the kernel                                                                                                                                                                                                         |
| §13 Erasure                         | Certificate erasure + witness erasure                                                             | The same discipline, extended to type/index/Proof elimination restrictions, including the singleton-elimination criterion                                                                                                                          |
| §14 Σ                               | Restricted Σ over evidence fields                                                                 | Complete dependent records; data/proof fields are erased according to space                                                                                                                                                                        |
| RFC-010 Variant decision            | Every field returns `Self`                                                                        | Generalized to “return any instance of the family”; `Self` is a special case                                                                                                                                                                       |
| RFC-010 Inference discipline        | Type-self-contained; no new inference rules; expected-position information flows in one direction | Adds first-order index unification; expected types/argument types can infer index variables. Type-qualified constructors remain type-self-contained (§4.4)                                                                                         |
| RFC-010 Bare-name constructors      | Type-qualified, no bare names                                                                     | Retains the type-qualified form                                                                                                                                                                                                                    |
| RFC-011 §4.1 q                      | Type-position reference ⇒ q=0 + four-source call-site evidence                                    | q becomes an erasure/ownership reading; evidence obligations move to the kernel; the `n: N` pinning rule is retained                                                                                                                               |
| RFC-011 §4.1 Derived views          | Two views + E1011/E1112 counted by q                                                              | Now use the erased q as input (§5.6)                                                                                                                                                                                                               |
| RFC-011 §1.4 Explicit instantiation | Explicit type arguments                                                                           | Retained: an explicit type argument is an explicit Π application                                                                                                                                                                                   |
| RFC-009 §Quantifier wiring          | q=0 is driven by the strength assertion in RFC-011 §4.1                                           | Driven by erasure/use analysis instead (§5.6)                                                                                                                                                                                                      |
| RFC-039 Stage contract              | Exhaustive enumeration of 12 stages                                                               | Adds candidate stages `CoreElaboration`/`CoreCheck`; equivalence criteria use the union of C1–C6 from 03                                                                                                                                           |
| issue #529 ruling                   | Type positions accept only compile-time values                                                    | Overturned for ordinary bindings and type families; compile-time `n: N` semantics are retained                                                                                                                                                     |

### 5.9 Interface with 027c program logic

011c provides only the **meta-logic**: Π/Σ/inductive families/universes/proof terms/erasure. 027c
provides the **program logic**:

- States, heaps, resources, observational/trace equivalence, Hoare triples, and the semantics of
  `impl ≡ ref`;
- The representation of programs as terms (deep embedding or semantic functions) is defined by 027c;
- 011c guarantees that the types needed by 027c can be written: `State` records, `Hoare` type
  families, `forall`/`exists`, equality/induction;
- 027c’s proof obligations enter the same kernel. There is only one proof checker: the kernel.

**Boundary**: the concrete types of `State`/`Hoare`/`Program` are defined by 027c. 011c guarantees
only that they can be expressed using Π/Σ/inductive families. The 027c draft is pending
(design-outline P0-02). The value-dependent quantifier capability of this document assumes the
semantic objects defined by 027c.

### 5.10 Migration from HM/`MonoType`/monomorphization

**Target architecture**: one core, one semantics.

- Add a core layer: `Term`/`Type`/`Context`/`Kernel`/`Elab`; place it between the frontend and IR
  according to RFC-039’s four layers;
- Source → core: elaboration; core → IR: erasure/monomorphization/lowering;
- Existing HM/`MonoType` are **elaboration strategies and degraded representations**. There is only
  one core semantics. There is a single criterion: if HM accepts but core rejects, report according
  to core;
- `DepFn` is a dormant seed. The core’s `Π` is the authoritative representation; `MonoType::DepFn`
  is only an erased degraded signature;
- `Refined` becomes a refinement layer (predicate + proof fields); `Struct` is extended to dependent
  records; `Enum` is extended to inductive families;
- Monomorphization: type parameters/indices are erased; q=0 is specialized; data layout follows the
  erased types; core semantics are retained;
- **Migration period**: declarations not yet ported to core take the legacy path and are explicitly
  marked. A given set of declarations takes only one path. Verification-related declarations must be
  ported to core. The goal is to remove the legacy path in P2/P3;
- **Core and runtime code share one source**: core serves both verification and runtime. A
  “verification-only second language” would cause accepted code and runtime code to diverge;
- **Equivalence criteria**: introduction of the core layer uses the union of C1–C6 from
  [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md). Existing accepted programs not
  reclassified as inductive families must exhibit zero drift between normalized IR snapshots and
  corpus differencing. Matches are registered as Class D, with baselines regenerated in the same
  commit, and the core → IR erasure path is included in the C4 (IR shape) and C2 (orchestration)
  criteria.

### 5.11 Trust base (TCB)

**Trust structure**:

| Layer                         | Contents                                                                                                          | Rationale for trust                                               | Consequence of failure                                                   |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------ |
| TCB-0 Kernel                  | Type checking, defeq, universes, positivity, space, elimination restrictions                                      | Small, pure, auditable; rule tests/mutation testing               | A false proof is accepted (logical unreliability)                        |
| TCB-1 Signatures/axioms       | Prelude, `Eq`/`Le`/`Acc`, classical axioms, SMT lemmas, external-certificate rules                                | Explicit registration, hashing, auditing; fewer axioms are better | A false axiom makes the logic unreliable                                 |
| TCB-2 Elaborator              | Source → core translation, including implicit parameters, index unification, coverage, and termination heuristics | Auditing/testing; the kernel checks the core terms it produces    | The source-level meaning is mistranslated (undetectable by the kernel)   |
| TCB-3 Erasure/code generation | Core → IR/machine code                                                                                            | Testing/auditing; affects only runtime behavior                   | Incorrect runtime behavior; `Proved` still originates only in the kernel |

Producers (SMT/tactics/proof search) are outside the TCB. They submit only candidates; a certificate
affects `Proved` only after passing the kernel.

**Honest statements**:

- The numbering uses TCB-0..TCB-3. Producers lie outside the TCB, and these numbers are unrelated to
  RFC-039’s four layers L1–L4 (compiler-stage divisions);
- Kernel consistency, strong normalization, and correctness are deferred to subsequent formalization
  and auditing. This document follows the standard MLTT/CoC rules and additionally introduces the
  combination of “proof irrelevance + singleton-elimination criterion”;
- The kernel’s `space` registrations, prelude axioms, and positivity/universe checks are trust
  surfaces. The correctness of registration and rule implementation determines reliability;
- The elaborator is a trust surface for **source-level meaning**: the kernel guarantees only that a
  produced core term has the corresponding core type. The correspondence between core terms and the
  author’s source program is the responsibility of elaborator auditing—a trust assumption similar to
  Lean’s;
- Erasure/code generation is a trust surface for runtime correctness. Logical reliability and
  compiler correctness are distinct;
- The scope of “similar to Lean 4” is the trust structure (small kernel + proof terms +
  certificates + producers outside the TCB). Maturity, performance, and ecosystem work are deferred.

**Measures to reduce the trust surface**:

- Test each kernel rule individually; conduct adversarial tests (false proofs, universe paradoxes,
  negative induction, nontermination proofs, forged certificates, `unsat` without certificates,
  large elimination from Proof families such as `Exists`/`Or`/`Le` into `Type`);
- Mutation testing: removing any check must make the corresponding test fail;
- Register/hash/audit axioms; separate the prelude from user libraries;
- Separate the elaborator from the kernel, and allow the kernel to run hand-written core terms
  independently;
- Review each phase against the rule budget (X-06 in design-outline §10.0).

### 5.12 Diagnostics

Every error category provides “the violated general rule + a minimal counterexample + a remedy.”
Categories:

| Category                        | Shape                                    | Example                                                       |
| ------------------------------- | ---------------------------------------- | ------------------------------------------------------------- |
| Type mismatch                   | Expected/actual + location               | `Expected Vec(Int, 2), found Vec(Int, 1)`                     |
| Index mismatch                  | Two indices + unification failure point  | `Nat.succ(k) = 0 has no solution`                             |
| Cannot infer implicit parameter | Candidates + explicit form               | `Cannot infer k; write Nat.succ(...)`                         |
| Universe inconsistency          | Level constraints + minimal cycle        | `i ≤ j ≤ i on Type_i`                                         |
| Positivity violation            | Constructor/field + negative position    | `Vec occurs to the left of an arrow`                          |
| Nontermination/opacity          | Definition + reason                      | `partial definition cannot be unfolded in a proof`            |
| Proof failure                   | Proposition + reason + required evidence | `Unproven: ...; provide a proof function`                     |
| Erasure restriction             | Proof eliminated into Data               | `cannot eliminate Eq into Int`                                |
| Large-elimination violation     | Family + constructor count/field spaces  | `Exists witness is a field; cannot recover it from the index` |
| Cannot determine space          | Type variable + expected reading         | `cannot determine space of P; instantiate or annotate`        |

Code table: type mismatch reuses E1002, refinement violation reuses E4018, and the general
`Unproven` reuses E4023. Dedicated codes for index mismatch, cannot infer implicit parameter,
universe inconsistency, positivity violation, nontermination/opacity, large-elimination violation,
erasure restriction, and cannot determine space will be registered during the implementation phase
under RFC-013’s code-allocation rules (allocate new codes according to their actual trigger surface
and register them before use). This document does not reserve code numbers.

## 6. Trade-offs

### 6.1 Advantages

- **Expressiveness**: 027c’s relational specifications can express value-dependent quantifiers,
  `Vec`/`Eq`/`Fin`/`Le`, and program relations;
- **Trustworthiness**: a small kernel + proof terms + producers outside the TCB; the sole path to
  `Proved` is the kernel’s `check`;
- **Unification**: types/propositions/proofs/programs share one term language; keywords and the
  specification syntax set remain stable. Σ/inductive families reuse existing record/variant rules;
- **Compatibility**: the old q=0 subset is a special case; `n: N` is retained; existing accepted
  programs not reclassified as inductive families retain their behavior;
- **Evolvability**: elaboration/coverage/termination/SMT are replaceable producers, while core rules
  remain stable.

### 6.2 Disadvantages

- **Research-grade engineering**: elaboration, defeq, universes, inductive families, erasure,
  performance, and error messages;
- **Larger kernel**: dependent type checker + universes/positivity/erasure + axiom library; high
  audit cost;
- **Migration risk**: coexistence of HM/`MonoType`/monomorphization with core creates dual semantics
  during migration. The constraint is that “a given set of declarations takes only one path”;
- **Learning cost**: inductive families/index unification/universes are advanced rules. The basic
  specification surface remains stable, but library authors must master them;
- **Maturity gap**: formal proofs and the Lean ecosystem/performance remain future work. This
  document aligns only the trust structure;
- **Restricted large elimination**: large elimination from Proof families is permitted only for
  families satisfying the singleton-elimination criterion (§5.7). Type-level elimination of
  `Exists`/`Or`/`Le` must instead use an index + `Eq` constraint or the indexed `ExistsI` form
  (§4.6). `And(P,Q)` is permitted when P/Q are Proof.

### 6.3 Risk mitigation

- Separate the kernel from the elaborator; test the kernel independently;
- Start with a small core (Π/Σ/Nat/Eq/`Vec`) and a prototype, then expand;
- Mark `legacy` explicitly during migration; verification declarations must use core;
- Review the rule budget; prioritize error messages;
- Audit axiom/space registrations; perform mutation testing; add the singleton-elimination criterion
  to kernel rule tests;
- Defer performance; prioritize correctness.

## 7. Alternatives

| Alternative                     | Approach                                                                        | Boundary                                                                                                            |
| ------------------------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Retain the #529 ruling          | Types depend only on compile-time values + shallow verification-layer embedding | Expressive range is limited to type families with compile-time-constant parameters; proofs remain certificate steps |
| Singleton types (route 1)       | `n: N` singleton + value-level witness                                          | Expressive range is limited to singleton dependence; `Vec(n)`/inductive families are out of scope                   |
| Existential packaging (route 2) | Package the length of `Vec` into a value                                        | Length enters the value; length guarantees are lost at the type level                                               |
| New top-level RFC-040           | Create a separate core RFC                                                      | Overlaps authoritatively with 011; design-outline D9 has ruled in favor of 011c                                     |
| External proof assistant        | Export to Coq/Lean                                                              | Two languages/toolchains; accepted code and proofs diverge                                                          |
| Library encoding only           | Simulate dependent types with records/functions                                 | Lacks inductive families/universes/erasure discipline; the kernel cannot check proof terms                          |

## 8. Implementation Strategy

### 8.1 Phases

| Phase | Contents                                                                                | Output                                                               |
| ----- | --------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| A0    | Core terms/judgments/context; kernel prototype for hand-written core terms (Π/Σ/Nat/Eq) | Independently runnable kernel + rule tests                           |
| A1    | Inductive families/recursive children/positivity/index unification/coverage             | `Vec`/`Fin`/`Le` pass                                                |
| A2    | Elaboration (bidirectional/metavariables/universes/implicit parameters/q revision)      | Existing surface subset → core                                       |
| A3    | Erasure/code generation/runtime representation                                          | `Vec`/`append` end to end, including length-preservation proof terms |
| A4    | Migration of HM/`MonoType`/monomorphization; legacy isolation                           | One path per declaration                                             |
| B     | Basic usability (generic constraints/record patterns/GATs/conditional types/Σ)          | B-01..B-05 (design-outline §10.0)                                    |
| C     | Verification prototype (obligations/kernel skeleton/three rules/type-leak)              | C-01..C-04 (design-outline §10.0)                                    |

A0–A4 correspond to A-01..A-10 (P0.5/P0.6) in design-outline §10.0: A0 ≈ A-01..A-03, A1 ≈ A-07/A-09,
A2 ≈ A-04, A3 ≈ A-08, and A4 ≈ A-05. The identifiers B-01..B-05, C-01..C-04, and X-06 likewise come
from design-outline §10.0.

### 8.2 Dependencies

- Depends on RFC-010’s declaration/variant/pattern syntax. 011c requires an **extensible revision**
  to RFC-010: `Self` → family instance (`Self` remains a special case); constructor application
  gains first-order index unification, allowing expected types/argument types to infer index
  variables. Type-qualified constructors remain type-self-contained, while the remaining one-way
  inference rule is revised item by item according to the table in §5.8 (§4.4);
- Depends on RFC-011’s q/value dependence/generics. 011c requires revisions to q and the
  derived-view/E1011/E1112 counting rules in RFC-011 §4.1 (§5.6). Explicit instantiation in §1.4 is
  retained;
- Depends on RFC-027’s kernel/signatures/certificates/`Assert`. 011c requires revisions to the
  `check` signature, `space` (binary expanded to tri-valued plus templates), `ProofStep.context`,
  and the `CheckVerdict` name in 027 (§5.8);
- Depends on RFC-039’s stages/obligation ledger/cache. Add candidate stages
  `CoreElaboration`/`CoreCheck`, with equivalence criteria using the union of C1–C6 from 03 (§5.10);
- Same batch as 027c: 011c provides the core and 027c provides program logic. The 027c draft is
  pending (design-outline P0-02), and review of this document depends on 027c being drafted;
- With RFC-009/009a: q/ownership/resources are wired into the erasure and borrowing layers, while
  core type rules retain only the q reading. The RFC-009 sentence about quantifier wiring is revised
  in the same commit (§5.6).

### 8.3 Risks

| Risk                                                              | Impact                                               | Mitigation                                                                                                                                                                                |
| ----------------------------------------------------------------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dual semantics (HM vs core)                                       | Two sets of conclusions for the same program         | One path per declaration; explicit legacy marking; verification must use core                                                                                                             |
| Elaborator complexity                                             | Error messages/performance/acceptance rate           | Start with a small core; bidirectional + metavariables; test corpus; errors first                                                                                                         |
| Index unification/coverage                                        | Incorrect rejection/undecidability                   | First-order constructor form; conservative rejection; kernel backstop                                                                                                                     |
| Universe inference                                                | Unsolvable constraints/performance                   | Level metavariables + constraints; conservative generalization; report the cycle                                                                                                          |
| Erasure errors                                                    | Runtime errors                                       | Erasure-pass testing/auditing; separate from logical trust                                                                                                                                |
| Compatibility-breaking migration                                  | Existing program behavior changes                    | Existing accepted programs not reclassified as inductive families retain their behavior; matches are registered as Class D behavior changes with baselines regenerated in the same commit |
| Performance                                                       | Slow compilation                                     | NBE/caching/incremental work deferred; prioritize correctness                                                                                                                             |
| Drift in inductive-family classification of existing declarations | Record/rejection becomes inductive family/acceptance | Scan the entire repository and std before implementation; register each Class D behavior change; regenerate baselines in the same commit                                                  |
| Restricted large elimination from Proof families                  | Type-level existence/disjunction must be rewritten   | Singleton-elimination criterion; add an index + `Eq`-constraint alternative to the prelude                                                                                                |

### 8.4 Acceptance and metrics

- Kernel soundness: zero false accepts under adversarial/mutation testing; each rule has
  positive/negative examples. The adversarial list is in design-outline §11.1, with this document
  adding large elimination from Proof families and unknown space;
- Type precision: classification failures in the type-leak audit are eliminated or explicitly
  registered;
- End to end: `Vec/append`, `head`, `Eq` symmetry/transitivity, and the `Money` specification pass
  kernel checking;
- Gates: `cargo fmt`/`clippy`/tests/docs; baselines regenerated in the same commit;
- Metrics: specification line count, automatic proof rate, verification time, and error rate.
  Acceptance metrics follow this section and exclude expression complexity.

## 9. Open Questions

| #   | Question                              | Options                                    | Recommendation                                                                                           | Decision required   |
| --- | ------------------------------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------------------- | ------------------- |
| Q1  | Expose universe levels in the syntax? | Implicit/explicit `Type n`                 | Implicit; keep the keyword set unchanged                                                                 | No (implementation) |
| Q2  | Proof irrelevance                     | Kernel rule/axiom/defer                    | **Decided**: kernel rule + `space` guard + singleton-elimination criterion (§5.4, §5.7)                  | No (decided)        |
| Q3  | User-defined Proof inductive families | Allow/prelude only                         | v1 permits only the prelude (§4.6’s And/Or/Exists/ExistsI are prelude types); users use records/`Assert` | Yes (scope)         |
| Q4  | Runtime singleton `n: N`              | Compile-time restriction/runtime singleton | Compile-time restriction in v1; runtime singleton later                                                  | Yes (compatibility) |
| Q5  | q polymorphism                        | Declaration-level q/call-site q            | Declaration-level in v1; q polymorphism later                                                            | No (implementation) |
| Q6  | Scope of index unification            | First-order/arithmetic                     | First-order constructor form                                                                             | No (implementation) |
| Q7  | Mutual/well-founded recursion         | Structure/`Acc`/measure                    | Structure in v1; the singleton-elimination criterion already covers `Acc` (§5.7); the rest later         | Yes (scope)         |
| Q8  | Coinduction/quotients/classical logic | Core/axiom                                 | Outside the core scope; register axioms                                                                  | Yes (scope)         |
| Q9  | Elaborator trust                      | Audit/LCF certificate                      | Audit + kernel checking of core; LCF later                                                               | Yes (trust surface) |
| Q10 | SMT proof format                      | Alethe/registered rules                    | Registered rules + adapters; defined by the 027 revision                                                 | Yes (027 scope)     |
| Q11 | K/reflection for `Eq`                 | Axiom route                                | K follows the registered-axiom route; introduce it when needed                                           | Yes (logic)         |
| Q12 | Code generation/performance target    | Interpreter/IR/LLVM                        | IR/interpreter first; LLVM later                                                                         | No (implementation) |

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

| Term                            | Meaning                                                                                                                                            |
| ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| space                           | Usage reading Data/Proof/TypeLevel; controls erasure and elimination; instantiated from templates                                                  |
| Space template                  | The space rule registered by an inductive-family declaration: constant (`Vec`/`Eq`) or parameterized (`And`/`Or`)                                  |
| Singleton-elimination criterion | At most one constructor, and every non-Proof field can be recovered from the index; the condition permitting large elimination from Proof families |
| Large elimination               | A recursive child whose motive result is `Type` (large elimination)                                                                                |
| Recursive child                 | The eliminator `D.rec` of an inductive family; cases carry induction hypotheses for recursive fields; ι reduction                                  |
| Index unification               | Solving free index variables from the expected type/argument types when applying a constructor; first-order constructor form                       |
| Constructor free variable       | An unbound variable in a constructor field type (such as `k` in `Vec.cons`); implicitly universally quantified                                     |
| Opaque constant                 | A definition kept opaque by the kernel; equivalent to an axiom and referenceable only after registration                                           |
| TCB-0..TCB-3                    | Trust-base layers: kernel/signatures/elaborator/erasure; producers lie outside the TCB                                                             |

Definitions of Π, Σ, inductive families, proof terms, defeq, erasure, and elaboration appear in
design-outline §13.1. This document registers only new terminology.

### 10.3 Clause mapping to existing RFCs

The mapping between the issue `#529` ruling and the clauses of RFC-010/011/027/039/009 appears in
the revision table in §5.8. This appendix lists only rules newly added or removed by this document:

| Category            | Contents                                                                                                                                          |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Added rules         | Implicit universal quantification of constructor free-index variables (§4.4); space templates and tri-valued readings (§5.1)                      |
| Removed restriction | Type positions accept only compile-time values (the issue #529 ruling, §2.3)                                                                      |
| Superseded clauses  | RFC-010 variant decision, RFC-010 inference discipline, RFC-011 §4.1 q and derived views, RFC-027 §4/§4.1/§4.2, RFC-009 §Quantifier wiring (§5.8) |
| Retained clauses    | `n: N` singleton pinning, explicit type arguments, `Assert`/`IsTrue`, RFC-010 type-qualified constructors (§4.7, §5.6, §5.8)                      |

### 10.4 Example index

- `Vec`/`append`/`head`: §4.4, §4.8, §5.3;
- `Eq`/`refl`/`J`: §4.4, §5.3;
- `Fin`/`Le`: §4.4;
- `Sigma`/`Exists`/`And`/`Or`: §4.3, §4.6;
- `Money`/`TotalOptEquiv`: §4.7, §4.8;
- Projectile momentum: §4.8;
- `n: N`: §4.7, §5.6.

## 11. Lifecycle and Final Destination

This document is a **draft**. After approval:

- Move it to `rfc/review/` and update the RFC index and `TRACKING.md` (script-generated);
- Review it in the same batch as 027c (the 027c draft is pending). Revisions to dependent
  RFC-010/011/027/009 are applied directly to their corresponding bodies;
- This document states design rules in the present tense. After implementation, add the
  implementation status and PR;
- Clauses take effect when the RFC is accepted; SPEC is synchronized afterward. This document’s
  dependency chain points only upward (RFC → SPEC).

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
  [RFC-009a Borrowing Proof Pipeline](../accepted/009a-borrow-proof-pipeline.md) (q/ownership
  wiring).
- [RFC-013 Error Code Specification](../accepted/013-error-code-specification.md) (§Code allocation
  rules),
  [RFC-027a Explicit Measure for Termination Checking](../accepted/027a-termination-explicit-measure.md),
  [RFC-010b Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md).
- [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md) (equivalence criteria C1–C6 and
  semantic-correction routing).
- [Design outline verification.md](../../dev/design/verification.md) (§2.0 core, §2.8 domain
  examples, §4.9 kernel shape, §5.1a rule budget, §9.9 carrier, §10.0 WBS identifiers, §11.1
  adversarial list, §13.1 terminology).
- issue #529 (three routes for dependent types and the ruling that “type positions accept only
  compile-time values”), #535 (defeq kernel), #536 (Σ records), #603 (this document).
