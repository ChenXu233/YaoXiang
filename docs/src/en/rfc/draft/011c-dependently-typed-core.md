---
title: 'RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)'
status: 'Draft'
author: 'Chenxu'
created: '2026-12-06'
updated: '2026-12-06'
issue: '#603'
group: 'rfc-011'
impl_status: 'not-started'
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
> **Status**: Draft. This document defines the core rules and trust boundaries; consistency, strong
> normalization, and kernel correctness are deferred to subsequent formalization and auditing.
> Implementation proceeds along Tracks A/B/C of the design outline.

## 1. Summary

This document extends YaoXiang's type core from “HM inference + compile-time value dependencies” to
a **complete Π/Σ**: dependent functions, dependent records (Σ), inductive families, universes,
definitional equality, proof terms, elaboration, termination/positivity checking, and erasure.

The extension retains the existing keywords and specification surface. The three existing
specification rules remain unchanged (`Name: Type = { ... }` names a type/type family; a proof is a
function returning a proposition type; preconditions = parameter types, postconditions = return
types). What changes is the **interpretation** of those rules:

- The type of an ordinary function parameter may depend on a runtime value
  (`(n: Nat) -> Vec(T, n)`), provided the value is known at runtime;
- Later fields of a record may depend on earlier fields; Σ is this form of record and continues to
  use the record syntax;
- Function fields in a variant declaration may return **any instance of the family**; this is an
  inductive family and continues to use the variant syntax;
- Propositions remain types and proofs remain terms; the kernel changes from a “step replayer” into
  a dependent type checker;
- `q ∈ {0, 1, ω}` is downgraded to an **erasure/ownership reading**; compile-time evidence
  obligations are replaced by the kernel's proof obligations.

The **trust structure** is similar to Lean 4: a small kernel checks core terms; elaboration,
coverage checking, termination heuristics, and SMT/tactics are producers outside the TCB; the sole
exit for `Proved` is the kernel's `check`. This document fixes that structure; maturity alignment is
deferred to subsequent work.

## 2. Motivation

### 2.1 Three limitations of the current system

**Limitation 1: Types can depend only on compile-time-known values.** RFC-011 §4.1 treats a
“type-position reference” as a strength declaration and derives `q=0` (a compile-time value, erased
at runtime), after which call sites are checked against four sources of evidence. This design makes
`Array(T, N)` and `Matrix(T, Rows, Cols)` available, while excluding “type dependency on runtime
values”: when `y` in `f(y)` is a runtime value, the old rules must reject it (the ruling in issue
#529; see RFC-011 §4.1 and RFC-027 §3.4), or require the author to turn `y` into a compile-time
constant.

**Limitation 2: Σ is only a restricted form of “record + evidence field.”** RFC-027 §14 already
allows record fields to reference preceding fields and uses the `space=Proof` criterion to erase
evidence fields. However, the `P` in `w: P(v)` is limited to registered proof families, and field
types are not yet arbitrary dependent types; the **data** portion of Σ (`snd: B(fst)`, where `B` is
a runtime-indexed type family) is not yet a first-class type.

**Limitation 3: Proofs are certificate steps or Bool execution, not yet proof terms.** The
`Certificate` in RFC-027 §4 is a transitional form: an external producer supplies steps, and the
kernel replays them. Its expressive range is limited to first-order derivations; dependent-type
proofs such as “for every `n`, `append` preserves the length of `Vec(T, n)`” remain outside that
range. Bool proof functions are merely interpreter execution during migration, and their trust
assumptions have not yet been encoded in the type system.

### 2.2 Why a complete Π/Σ is necessary

The verification layer aims to **accept code written by AI/LLMs and humans**, with the criterion
that **proofs can be checked independently**. This requires:

1. **Value-dependent quantification**: 027c's relational specifications need to express
   `forall n: Nat, Vec(T, n) -> ...` and `forall s: State, {P(s)} c {Q(s)}`. These quantifiers
   exceed the expressive range of type families restricted to compile-time constants.
2. **Proof terms**: propositions = types, proofs = terms, and the kernel checks proofs under the
   same rules by which it checks `add(a, b): Int`. Certificates remain reserved for external
   lemma/axiom libraries.
3. **Inductive families**: `Vec`, `Eq`, `Fin`, `List`, and `Le` are everyday vocabulary for
   specifications and proofs; enums/records are proper subsets of them, while “length,” “index,” and
   “inductive hypothesis” remain outside the expressive range.
4. **Erasure discipline**: proofs, types, and indices are erased from the runtime layout; otherwise
   “verification” would change program behavior and make acceptance results untrustworthy.
5. **A unified term world**: types, propositions, proofs, programs, and resources share one set of
   terms; otherwise every new verification feature requires a second language (the discipline in
   RFC-027 §4).

### 2.3 Relationship with prior rulings

- **The ruling in issue #529** (see RFC-011 §4.1 and RFC-027 §3.4): its conclusion was “types do not
  depend on runtime values”; this document overturns that conclusion. The reason is that the
  verification layer requires a complete Π/Σ, and ordinary bindings and type families must be able
  to depend on runtime values; #529 originally reserved Π/Σ as the end state, and this document
  takes that path. The compile-time singleton semantics of `n: N` is retained (§4.7).
- **#529** clearly presents the three routes for dependent types (singletons/existential packaging/a
  complete Π/Σ); this document takes the third, and §7 explains the boundaries of the first two.
- **#535 / #536**: the `defeq` kernel and the restricted implementation of Σ records have already
  landed; this document extends them to the complete form.
- **RFC-011**: 011 retains the **surface** and examples of generics/value dependencies; 011c carries
  the core. The q=0 call-site evidence in 011 §4.1 is replaced in 011c by proof obligations (§5.6),
  requiring an RFC-011 amendment.
- **RFC-027**: 027 retains the three-valued `CheckVerdict`, `LogicSignature`, and producer trust
  model; 011c extends the objects checked by the kernel from `Certificate` steps to proof terms,
  while certificates remain in use for external lemma/axiom libraries (§5.8).

### 2.4 Non-goals

- The set of specification keywords remains unchanged (`theorem`/`requires`/`ensures`/`Prop`/`by`
  and others are all absent);
- The verification layer and programs share the same terms and the same file suffix; the translation
  pipeline for exporting to Coq/Lean is subsequent work;
- Program logic and relational semantics are carried by 027c;
- A tactic language, SMT proof producer, and IDE belong to a later implementation round;
- Formal verification of the kernel and maturity alignment with Lean 4 are subsequent work.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                                               |
| --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressiveness  | Can express `Vec`, `Eq`, `Fin`, `Le`, `Sigma`, and `Exists`; can prove that `append` preserves length and that `head` requires non-emptiness                            |
| Trustworthiness | Small, pure, auditable kernel; the sole exit for `Proved` is the kernel; `unsat`/tactics remain outside the TCB                                                         |
| Checkability    | Proofs are core terms checked by the kernel against the rules; criteria use only core terms                                                                             |
| Compatibility   | Behavior of existing valid programs that do not hit inductive-family reclassification is preserved; the old q=0 subset is a special case; `n: N` semantics are retained |
| Diagnosability  | Errors provide “general rule + minimal counterexample + remedy”; see the shape in §5.12                                                                                 |
| Evolvability    | Core rules are separated from elaboration; rule changes go through an RFC; heuristics remain in elaboration                                                             |

### 3.2 Rule budget

**The set of syntax rules in this document remains unchanged.** The syntax surface does two things
and adds two elaboration/kernel rules:

1. **Generalize one existing declaration rule**: a variant field's return type is generalized from
   “must be `Self`” to “any instance of the family”; this is the inductive family in §4.4. `Self` is
   a special case.
2. **Remove one restriction**: type positions allow only compile-time values (the ruling in issue
   #529). After removal, ordinary bindings can depend on runtime values; the compile-time singleton
   semantics of `n: N` is retained.
3. **Add an implicit-quantification rule for index variables**: free variables not bound in a
   constructor field type are implicitly universally quantified as index variables, and indices are
   jointly inferred when the constructor is applied (§4.4, §5.6).
4. **Add a space template rule**: the usage reading of a family application is instantiated from the
   template registered in the declaration; the `space` reading expands to `Data`/`Proof`/`TypeLevel`
   (§5.1).

The rule-budget gate is answered point by point below:

| Question                                                                          | Answer                                                                                                                                                                                                                                                                                         |
| --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added, and which old rule was removed?                             | Two rules were added (implicit quantification of index variables and space templates); the set of syntax rules remains unchanged; the restriction that type positions permit only compile-time values was removed; q=0 call-site evidence obligations are replaced by kernel proof obligations |
| Is this merely a local desugaring of existing rules?                              | Yes: Σ = dependent record; inductive family = extension of the variant rule; Π = dependent interpretation of the existing function type; the term language remains unique                                                                                                                      |
| Can three cross-domain examples be written?                                       | Yes: §4.8 gives shopping carts (business), `Vec/append` (data structures), and projectiles (physics); the four examples in design outline §2.8 are written using the current syntax and serve only as background                                                                               |
| What is the prediction cost for new users and AIs?                                | The basic specification surface is retained (3 rules + 2 conventions); advanced rules (inductive families, universes, q) are isolated, so people writing business specifications need not memorize them                                                                                        |
| Can an error be explained in one sentence with a general rule and counterexample? | Yes: §5.12 gives the shape for each error class                                                                                                                                                                                                                                                |

**Known costs**:

- Research-grade engineering for the core type theory: elaboration, defeq, universes, inductive
  families, erasure, performance, and error messages are all long-term work;
- A larger kernel: dependent type checker + defeq + universes/positivity/erasure + axiom library;
- Existing HM/`MonoType`/monomorphization must be migrated; coexistence of two semantics is the
  largest risk (§8.3);
- “Complete” and “mature” are different things: Lean 4's kernel has undergone years of auditing and
  formal research, whereas this document aligns only the trust structure.

## 4. Proposal

### 4.1 One term world

The core has only one term language. Types, propositions, proofs, and programs are all terms; `Type`
is the universe of terms; `space` is a term's **usage reading** (Data/Proof/TypeLevel), and there is
only one universe hierarchy, `Type_i`.

```text
Term ::= x | c | Type | Π (x : Term) . Term | λ x . Term | Term Term
       | record-type | record-value | Term.field
       | family-type | constructor | match
       | literal
```

Judgment forms:

```text
Γ ⊢ t : T            The type of term t is T
Γ ⊢ T : Type_i       T is a type in the i-th universe
Γ ⊢ T : σ            The usage reading of T is σ (Data | Proof | TypeLevel)
Γ ⊢ t ≡ u : T        t and u are definitionally equal at T
Γ ⊢ D ok             The declaration of inductive family D is valid (positivity/universe/constructors)
```

`Γ` is the **type context**: variable bindings plus propositional assumptions. Assumptions are
variables of Proof type; Γ has only one channel for variable bindings (an amendment to RFC-027 §4.2,
§5.8).

### 4.2 Π: Dependent functions

The existing function type `(x: A) -> B` is already in the syntax; this document changes only its
interpretation:

- When `B` does not reference `x`, it is an ordinary function type;
- When `B` references `x`, `x` may also be a runtime value; `B(x)` is a dependent type;
- Type parameters `(T: Type)` remain implicit and erased; ordinary value parameters are explicit;
  explicit type arguments remain legal (`f(Int)(x)` is an explicit Π application, i.e. explicit
  filling in RFC-011 §1.4);
- The result type of an application `f(a)` is `B(a)`; `a` may be a runtime term;
- β/η are definitional equality rules (§5.4).

```yaoxiang
# Existing form: the return type does not depend on the parameter
add: (a: Int, b: Int) -> Int = a + b

# New interpretation: the return type depends on the parameter
replicate: (T: Type, n: Nat, x: T) -> Vec(T, n) = ...
```

`n` is a runtime parameter; the type of `replicate(3, x)` is `Vec(T, 3)`. The old system would
require `n` to be a compile-time constant because it occurs in a type position; 011c removes that
requirement.

### 4.3 Σ: Dependent records

Σ is the dependent form of a record and continues to use the record syntax:

```yaoxiang
Sigma: (A: Type, B: (A) -> Type) -> Type = {
    fst: A,
    snd: B(fst),
}
```

- Later fields may reference earlier fields; this generalizes the existing rule in RFC-027 §14: the
  type of `snd` is `B(fst)`, and `fst` may also be a runtime field;
- Construction: `Sigma(A, B)(a, b)`; projection: `p.fst`, `p.snd`;
- Pairing continues to use the record construction syntax; the `Σ` keyword remains absent;
- Tuples `(T, U)` remain unchanged;
- If `B(a)` is in Proof space, `snd` is a proof field and is erased under §5.7; if `B(a)` is Data,
  `snd` is a runtime field.

`Sigma` is Data (it carries a witness); logical existence uses the prelude's `Exists` (Proof, with
the witness erased):

```yaoxiang
Exists: (T: Type, P: (T) -> Type) -> Type = {
    pack: (w: T, p: P(w)) -> Self,
}
```

The two have the same payload shape (witness + proof) but different usage readings: values of
`Sigma` may be projected as data; values of `Exists` are used only for proofs, and the witness may
be eliminated only within Proof space (the elimination restriction in §5.7). In v1, the only path
for users to express existential propositions is the prelude's `Exists`; user-defined Proof records
with witnesses require registration (Q3).

### 4.4 Inductive families: extension of the variant rule

The existing variant rule (RFC-010) requires every field of the type body to have a function type
whose return type, after substitution, is `Self`. 011c generalizes it as follows:

> **Every field of the type body has a function type; each field's return type is an application of
> the family at some index expression. If this holds, all fields are promoted to constructors;
> otherwise, the entire declaration is a record.**

`Self` is a special case of “an application of the family at the header parameters.” There is only
one new elaboration rule:

> **Free variables not bound in a constructor field type are implicitly universally quantified as
> index variables; indices are jointly inferred when the constructor is applied.**

This rule is part of the variant rule; the GADT form continues to use the existing syntax, while
`forall`/`where`/`data` remain absent.

```yaoxiang
# Natural numbers: no indices; constructor returns Self
Nat: Type = {
    zero: () -> Self,
    succ: (pred: Nat) -> Self,
}

# Length-indexed vector: constructors return different instances of the family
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

# Less than or equal: le_n is at (a, a), and le_s is at (a, succ(k))
Le: (a: Nat, b: Nat) -> Type = {
    le_n: () -> Le(a, a),
    le_s: (Le(a, k)) -> Le(a, Nat.succ(k)),
}
```

`k` is a free index variable in `Vec.cons`, `Fin.fzero`, and `Le.le_s`; when a constructor is
applied, it is inferred jointly from the expected type/argument types. In
`Vec(Int, 3).cons(head, tail)`, `k=2` is derived from `tail: Vec(Int, 2)` and the result index
`Nat.succ(k)=3`.

The **scope of index unification** (§5.3) is first-order and in constructor form. `Nat.succ(k)`,
`0`, variables, and **reductions** of `add`/`mul` may participate; `k + 1` is written as
`Nat.succ(k)` to preserve constructor form. This guarantees decidable unification and explainable
errors.

### 4.5 Universes

`Type` remains the only visible universe name:

- Internally, there are `Type_0 : Type_1 : Type_2 : ...`, which are cumulative (`Type_i ⊆ Type_j`,
  `i ≤ j`);
- Source-level `Type` expands to a new level variable (universe metavariable); `Type: Type` is
  rejected at the same level;
- Source code writes only `Type`; levels are inferred/generalized during elaboration;
- The levels of Π/Σ/inductive families are upper bounds of the parameter and field levels; the
  system is predicative;
- When a level constraint cannot be solved, report “universe inconsistency” with a minimal
  counterexample; `Type: Type` is rejected at the same level.

```yaoxiang
Point: Type = { x: Float, y: Float }   # Point : Type_0
List: (T: Type) -> Type = { ... }      # List : Type_0 -> Type_0
```

### 4.6 Propositions and proof terms

- A proposition is a type; a proof is a term of that type. This is the mental model already used by
  RFC-027, and 011c implements it in the kernel.
- The following connectives are provided by the prelude, while the keyword set remains unchanged:

```yaoxiang
# Void/Never are respectively the carriers of True/False (the “Never and Void” section of RFC-011)
And: (P: Type, Q: Type) -> Type = { pair: (P, Q) -> Self }
Or: (P: Type, Q: Type) -> Type = { inl: (P) -> Self, inr: (Q) -> Self }
Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }
```

`And`/`Or`/`Exists`/`ExistsI` are prelude types; user-defined Proof inductive families are
registered within Q3's v1 scope.

- The usage readings of `And`/`Or`/`Exists` are instantiated from the **space templates** registered
  in their declarations (§5.1): `And`/`Or` are registered as the “join of argument spaces”; when `P`
  and `Q` are both Proof, they are Proof; if either is Data, `And` is a data product and `Or` is a
  data sum; `Exists` is registered as Proof (its witness field is erased).
- **Two ways to write existential propositions (division of labor)**:

  ```yaoxiang
  # Hidden witness: proofs only; rec may eliminate only to Proof
  Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }

  # Witness in an index position: the constructor field contains only p : P(w) (P(w) is Proof) ⇒ the singleton elimination criterion permits rec to eliminate largely to Type
  ExistsI: (T: Type, P: (T) -> Type, w: T) -> Type = { mk: (p: P(w)) -> Self }
  ```

  - `Exists`: the witness is hidden in a field and erased; the index cannot recover the witness, and
    `rec` may eliminate only to `Proof` (the singleton elimination criterion in §5.7); this is
    suitable when only a proof is needed and a type is never extracted.
  - `ExistsI`: the witness is moved into an index position; when `P(w)` is Proof, all fields of `mk`
    are in Proof space, the family satisfies the singleton elimination criterion, and `rec` may
    eliminate largely to `Type`; this is suitable when a type must be computed from an existential
    proposition (type-level existence, existence of lengths/dimensions).
  - Cost: the witness must be written into the type and signature, and made explicit in
    specifications; in exchange, proof irrelevance and large elimination coexist.

- `Eq` is an inductive family in Proof space; `refl` is its sole constructor; `J` is provided by the
  recursor (§5.3).
- `Assert`/`IsTrue` retain the semantics of RFC-011 §4.3: `true → Void`, `false → Never`; they are
  in Proof space; when a Boolean condition is unknown at runtime, RFC-027 §11's dispatch is used
  (compile-time decision/runtime check/proof obligation).
- `Void`/`Never` are degenerate types: `Never` has no constructors and permits elimination into any
  space (ex falso); `Void` has exactly one constructor with no fields and likewise permits
  elimination into any space. Both satisfy the elimination restrictions in §5.7. The `Never <: T`
  subtype reading (RFC-011) is carried by this elimination rule in the core and is synchronized on
  the SPEC side.
- **Propositions and data share `Type_i` (already ruled)**: there is only one universe, and `space`
  is a usage reading; erasure and elimination restrictions rely on `space` (Proof/TypeLevel) and the
  discipline in §5.7. The `Prop` wording in design outline A-08, §10.2a, §10.2b, and §13.1 is
  changed to `space` in the same commit.

### 4.7 Specification surface: the three rules remain

The specification surface still consists of only three rules + two conventions (design outline
§5.1a):

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function returning a proposition type;
3. Preconditions = parameter types; postconditions = return types.

The specification surface's keyword set is identical to that of 011/010/027
(`theorem`/`requires`/`ensures`/`invariant`/`by`/`Prop` are all absent). The compile-time singleton
semantics of `n: N` is retained: when `N` is a compile-time value, `n: N` remains a singleton type
(the pinning rule in RFC-011 §4.1); when `N` is a runtime value, write an ordinary dependent type
(`(n: Nat) -> ...`) or `n: Nat` plus an equality proposition; singleton types remain restricted to
compile time. This boundary is v1's compatibility commitment; runtime singletons are the open
question Q4.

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
defined by 027c. 011c only guarantees that the type can be expressed and that the proof term can be
checked.

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    total_eq: Eq(total(cart), total_ref(cart)),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = ...
```

**Data structures (`Vec/append`)**: types are specifications—the return type of `append` carries
`add(n, m)`; length preservation is carried by a proof term (structural induction on `n`, using the
recursor's inductive hypothesis), and the kernel checks that proof term.

```yaoxiang
append: (T: Type, n: Nat, m: Nat) ->
    ((xs: Vec(T, n), ys: Vec(T, m)) -> Vec(T, add(n, m))) = ...
```

`add`/`mul` are provided by the prelude (`add: (Nat, Nat) -> Nat`, structural recursion,
transparent), and their reductions participate in index unification (§5.3).

**Physics (projectile horizontal momentum)**: the state record has refinement fields; the
postcondition of `step` is a momentum-conservation proposition; the numerical/unit library is in P7,
while 011c provides dependent types and proof terms.

```yaoxiang
Projectile: Type = {
    x: Float, y: Float,
    vx: Float, vy: Float,
}
HorizontalMomentumConserved: (s0: Projectile, s1: Projectile) -> Type = {
    momentum_eq: Eq(s0.vx, s1.vx),   # Mass is normalized to 1; in the general case write Eq(mul(m, s0.vx), mul(m, s1.vx))
}
StepResult: (s: Projectile) -> Type = {
    next: Projectile,
    h: HorizontalMomentumConserved(s, next),
}
step: (s: Projectile) -> StepResult(s) = ...
```

All three examples use only the three specification rules; their keyword sets are identical to those
of 011/010/027.

### 4.9 Compatibility with the existing syntax

| Existing form                                                                                                                             | After 011c                                                                                                                                                                  |
| ----------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Point: Type = { x: Float, y: Float }`                                                                                                    | Retained (record)                                                                                                                                                           |
| `Option: (T: Type) -> Type = { some: (T) -> Self, none: () -> Self }`                                                                     | Retained (variant; returning Self is a special case)                                                                                                                        |
| `Array(T, N)`, `Matrix(T, Rows, Cols)`                                                                                                    | Retained (compile-time value dependencies are special cases)                                                                                                                |
| `factorial: (N: Int) -> (k: N) -> Int`                                                                                                    | Retained (`n: N` is a compile-time singleton; q=0)                                                                                                                          |
| `f: (N: Int) -> (n: N) -> Int = (n) => n + N`                                                                                             | In v1, `N` must still be known at compile time (`n: N` singleton); write runtime dependencies as `(n: Nat) -> ...` (Q4)                                                     |
| `replicate: (T: Type, n: Nat, x: T) -> Vec(T, n)`                                                                                         | New capability: `n` is used at runtime and occurs in a type position, q=1/ω (class-D relaxation)                                                                            |
| `Vec: (T: Type, n: Nat) -> Type = { ... }`                                                                                                | New capability: constructors return different indices; the old syntax is retained                                                                                           |
| `map2(Int, Int)(numbers, f)`, `List(Int)()`                                                                                               | Retained (explicit type argument = explicit Π application, RFC-011 §1.4)                                                                                                    |
| Existing declarations where “a field's return type contains an unbound free variable” or “returns a family application other than `Self`” | Classification may change from record/rejection to inductive family/acceptance; matches are registered as class D and the baseline is regenerated in the same commit (§8.3) |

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

A propositional assumption is simply a variable of Proof type; Γ has only one form of binding
(variable binding), and assumptions are the Proof-typed subset of that form. This removes RFC-027
§4.2's channel for fabricating assumptions through `ProofStep.context`: a proof term may reference
only variables in Γ, and `Assumption` is a variable reference.

**Two readings of Γ**: in 027 §3.3/§12, Γ is the “set of path-condition assumptions at the current
program point”; in 011c, Γ is the “type-checking context.” Elaboration materializes the former as
Proof variable bindings (`h : P`) at each program point, while the kernel accepts only variable
references from Γ (§5.8).

**Judgments**:

| Judgment         | Meaning                                         |
| ---------------- | ----------------------------------------------- |
| `Γ ⊢ t : T`      | The type of `t` is `T`                          |
| `Γ ⊢ T : Type_i` | `T` is in the i-th universe                     |
| `Γ ⊢ T : σ`      | The usage reading of `T` (Data/Proof/TypeLevel) |
| `Γ ⊢ t ≡ u : T`  | Definitional equality                           |
| `Γ ⊢ D ok`       | The inductive-family declaration is valid       |

**`space` judgments** (usage readings, three kinds):

- `Data`: runtime data (`Nat`, `Int`, `Float`, `Array`, `Vec`, `Sigma`, ordinary runtime records);
- `Proof`: proofs/proposition values (`Never`, `Void`, `Assert`, `Eq`, `Le`, `Exists`, `ExistsI`,
  `Acc`, as well as `And`/`Or` whose arguments are all Proof); proof irrelevance applies (§5.4);
- `TypeLevel`: types and type constructors (`Type` itself, functions such as `Vec` that return
  `Type`, type-level records/terms); erased entirely; proof irrelevance applies only to `Proof`;
- The `space` of `Π (x:A).B` is the `space` of `B` (when `B = Type`, it is `TypeLevel`);
- The `space` of a family application `F(args)` is the result of instantiating the **space
  template** registered in the declaration of `F` with the arguments. There are two kinds of
  templates: **constant** (`Vec` is registered as Data, `Eq` as Proof) and **parameterized**
  (`And`/`Or` are registered as the “join of argument spaces”: `Proof ⊔ Proof = Proof`,
  `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and any Data makes the
  result Data). `F` itself is `TypeLevel`. `space` describes the usage of the **resident**: the
  residents of `Vec` are types (TypeLevel), the residents of `Vec(T,n)` are data (Data), and the
  residents of `Eq(T,a,b)` are proofs (Proof);
- The `space` of a record is Data if it has a Data field; TypeLevel if it has no Data field but has
  a TypeLevel field; and Proof if all fields are Proof. Proof records with data witnesses, such as
  `Exists`, are registered by the prelude/proof library (registration takes precedence over the
  structural default, §5.11);
- The `space` of an inductive family is registered in the declaration (prelude/proof library); the
  default is Data; Proof registration must pass the kernel's elimination check (the singleton
  elimination criterion in §5.7);
- When `space` is **unknown** (a type variable or an uninstantiated generic parameter), elaboration
  uses an `Unknown` placeholder; all space variables must be solved by the end of elaboration, and
  an unsolved variable produces “cannot determine space.” The kernel accepts only the three readings
  `Data`/`Proof`/`TypeLevel`; `Unknown` never enters the kernel;
- `space` is a reading used by the kernel/erasure pass; source-level type positions contain only
  types. The implementation currently uses the binary `SortSpace = {Data, Proof}`
  (`src/frontend/core/types/eval/dependent_types.rs`). The three-valued form and template
  registration point will be migrated during the implementation round under §5.10, and the sole
  registration point remains `TypeFamilyExport`.

### 5.2 Π/Σ rules

**Π formation/intro/elimination**:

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
Π/records/inductive families are upper bounds of the parameter and field levels (`Type_max`).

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
- η (record) is optional; in v1 it applies only to single-field records/Σ, while η for multi-field
  records is deferred (§5.4);
- A record may be Data, Proof, or TypeLevel; Proof record fields are all erased, and elimination
  targets are restricted to Proof/TypeLevel; TypeLevel records are erased entirely; proof
  irrelevance applies only to Proof.

**Σ elimination restriction**: `Sigma` is Data and may be projected; `Exists` is Proof, and the
witness may be eliminated only within Proof space (it may be bound, but projecting it as data is
rejected). The two have the same payload shape but different usage readings, distinguished by the
space template registered in the declaration.

### 5.3 Inductive families

**Declaration**:

```text
D : (p_0 : P_0) -> ... -> (p_n : P_n) -> Type
D = { c_0 : (a_0_0 : A_0_0) -> ... -> D(indices_0),
      c_1 : ... }
```

- All header parameters `p_i` are treated as **indices** (a uniform index is what is usually called
  a parameter); authors need not distinguish parameters from indices; the cost is that the motive
  must abstract over all header parameters (see “Recursor” below);
- Every field `c_j` is a constructor: its return type is an application of `D` at some index
  expression; the index expression may reference header parameters, free constructor variables, and
  constructor arguments;
- Free variables in a constructor field (such as `k`) are implicitly universally quantified; indices
  are jointly inferred when the constructor is applied;
- A non-constructor field (one whose return type is not an application of `D`) makes the entire
  declaration a record (all-or-nothing, retaining RFC-010's decision);
- Constructor names are type-qualified (`Vec(Int,3).cons`), retaining RFC-010's type-qualified form;
- A constructor's proof fields and type-level fields are absent from source-level constructor
  arguments (consistent with records, §5.2).

**Validity** (`Γ ⊢ D ok`):

1. **Universe**: the level of every field type is ≤ the level of `D`; the level of `D` is the upper
   bound of the header/constructor argument levels;
2. **Strict positivity**: `D` must not occur in a **negative position** in a constructor argument
   type; v1's accepted surface consists of `D` used directly as the construction of an argument type
   (`D(...)`), or occurring in a strictly positive container (the codomain of a Π or a strictly
   positive record/inductive-family field); `D` must not occur in its own index expressions;
   nested/higher-order occurrences are deferred (conservatively rejected, at the cost of
   completeness);
3. **Constructor return**: the return type must be an application of `D`; free variables in the
   index expression must be header parameters, constructor arguments, or free constructor index
   variables (`Fin.fzero`'s `k` is of the latter kind);
4. **Distinguishability**: constructors are distinguished by name/ordinal; index unification is
   limited to first-order constructor form (`0`, `Nat.succ(k)`, variables, and reducible
   `add`/`mul`).

**Recursor**: every inductive family generates `D.rec`. Given constructor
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

- **The arguments of a case = the constructor arguments + one inductive hypothesis per recursive
  field** (`ih_k`); proofs such as length preservation for `append` rely on `ih_k` to perform
  induction on `n`; without it, induction on `n` is impossible;
- **ι**:
  `D.rec motive case_0.. (c_j a_0..a_m) ≡ case_j a_0..a_m (D.rec motive case_0.. a_k)_{k ∈ R_j}`—the
  inductive-hypothesis positions are filled by recursive calls;
- **Result level of the motive**: `Type_k` is arbitrary (predicative MLTT permits large elimination
  from small inductive families); the level of `D` is the upper bound of the header and constructor
  argument levels (§4.5); an unsolvable level constraint produces “universe inconsistency”;
- **Elimination target**: when `D` is Data, the motive result may have any space; when `D` is Proof
  or TypeLevel, the motive result is restricted to Proof or TypeLevel; when `D` is Proof, **large
  elimination (motive result `Type`) is permitted only for families satisfying the singleton
  elimination criterion** (§5.7);
- `Never` (zero constructors) and `Void` (exactly one constructor with no fields) both satisfy the
  singleton elimination criterion and permit elimination into any space;
- Coverage checking is performed by elaboration; the kernel checks only the type of the recursor
  term. The coverage checker is outside the TCB: if it misses a case, the generated recursor term
  has missing arguments or an incorrect type, and the kernel rejects it (§5.11).

**Pattern matching**: source-level `match` is compiled by elaboration into a recursor; index
refinement (`n = Nat.succ(k)`) is produced by unification; impossible cases (such as `cons` for
`Vec(T,0)`) are generated through index disjointness/`Never` elimination, so the source needs no
`absurd`/`impossible` keyword.

**Inductive-family examples** (type-checking points):

- `Vec(T,3).cons(h, t)`: the result index `Nat.succ(k)=3` ⇒ `k=2`; `t: Vec(T,2)`; constructor
  arguments `head:T, tail:Vec(T,2)`; passes.
- `Vec(T,0).cons(h, t)`: `Nat.succ(k)=0` has no solution ⇒ the constructor is unavailable; report
  “index mismatch” with both indices.
- `head(v: Vec(T, Nat.succ(n)))`: the index `0` of `nil` is disjoint from `Nat.succ(n)` ⇒
  impossible; `cons` is available; only the cons case is generated for the motive.
- The `refl` of `Eq`: `Eq(T,a,a)`; on `Eq(T,a,b)` it can be constructed only when `b=a`; the motive
  of `J` reduces to `motive(a, refl)` in the refl case.
- The `rec` of `Exists`/`Or`/`Le` may eliminate only to Proof: when the motive result is `Type`, the
  kernel rejects it under the singleton elimination criterion (`Exists` has a witness field;
  `Or`/`Le` have two constructors, §5.7);
- When P/Q are Proof, `And(P,Q)` has all fields in Proof space and its sole constructor `pair`
  satisfies the singleton elimination criterion; when P/Q are Data, `And` is a Data family and the
  criterion does not apply.

### 5.4 Definitional equality

```text
t ≡ u  ::=  α | β | δ | ι | η | proof-irrelevance
```

- **β**: λ application;
- **δ**: unfolding **total/transparent** definitions; partial/opaque definitions remain opaque
  (§5.5);
- **ι**: computation of a recursor on a constructor;
- **η**: function extensionality; optional for Σ/single-field records; η for multi-field records is
  deferred;
- **proof irrelevance** (already ruled, Q2): if `Γ ⊢ T : Proof`, any two terms of that type are
  definitionally equal; `TypeLevel` is excluded (`Nat` and `Bool`, as type values, remain
  distinguishable). This is the basis for erasure and commutation of record proof fields; the guard
  condition is the `space` reading;
- **Proof irrelevance paired with large elimination**: proof irrelevance makes the residents of
  Proof types indistinguishable; large elimination from a Proof family (motive result `Type`) must
  additionally satisfy the **singleton elimination criterion** (§5.7). Under proof irrelevance, `Or`
  is semantically a singleton, but it has two constructors, so the criterion rejects large
  elimination; `Exists` has a witness field, which cannot be recovered from the index, so the
  criterion rejects it; when P/Q are Proof, `And(P,Q)` has all fields in Proof space, so the
  criterion permits it. Without this rule, the definitional equality of two `pack` terms for
  `Exists(Nat, P)` would imply `Bool ≡ Nat`;
- **K** (uniqueness/reflection elimination for `Eq`) follows the registered-axiom route (Q11).

**Normalization**:

- The kernel uses NBE/WHNF + lazy δ; fuel is used only defensively;
- Strong normalization of transparent fragments is expected to follow the standard MLTT/CoC results,
  on the premise that this document's rule set (proof irrelevance + singleton elimination
  criterion + cumulative universes + inductive-family ι) remains self-consistent; this property is
  deferred to subsequent formalization and auditing;
- Exhausting the fuel causes type-checking failure/`Unproven`;
- Partial definitions remain opaque; their equations may be used only through axioms/contracts
  (§5.5).

### 5.5 Termination and partiality

**The core accepts only structural recursion**:

- A recursor `D.rec` is the sole recursive construct; it descends through constructors;
- `fix` appears only on the program side and is opaque to the kernel; the core syntax for
  proofs/types contains only recursors;
- The termination checker therefore remains outside the TCB: if elaboration passes off
  non-structural recursion as a recursor, the generated term has the wrong type (the case signature
  does not match the motive instance), and the kernel rejects it; elaboration's termination
  heuristics determine only **which source programs are accepted**, while kernel reliability is
  guaranteed by “accept only recursors + perform kernel positivity checking” (§5.11).

**Source-level total functions**:

- Structural recursion, descending `match`, and explicit measures (RFC-027a) are attempted by
  elaboration and compiled into recursors;
- Successful compilation ⇒ total/transparent and expandable by the kernel;
- Failed compilation ⇒ the definition is partial/opaque; the kernel keeps it opaque, and
  specifications may use it only through contracts/axioms;
- This is a **conservative** acceptance criterion: rejecting a valid total function is a
  completeness problem.

**Partiality**:

- General recursion remains on the program side; the core for proofs/types accepts only structural
  recursion;
- The equations of a `partial` definition remain opaque; using one in a proof requires registering
  it as an axiom/contract (a trust surface, §5.11);
- **An opaque constant is an axiom**: partial/opaque definitions are unproved axioms from the
  kernel's perspective; when entering the `signature`, they must register an id, proposition, and
  hash and use the same audit path as user axioms; an unregistered opaque constant cannot be
  referenced in a proof term, and the kernel reports “unregistered constant”;
- The semantics/resources of runtime `fix` are handled by the execution layer in RFC-039.

**Mutual recursion/well-founded recursion**: v1 supports only structural recursion and single-family
recursors; mutual-recursion SCCs, well-founded recursion using `Acc`, and measure composition are
deferred (Q7).

### 5.6 Elaboration

**Bidirectional checking**: `check(Γ, t, T)` / `infer(Γ, t)`; metavariables, unification, and occurs
check; type parameters are inserted implicitly, explicit type arguments are explicit Π applications,
and ordinary value arguments are explicit.

**Universes**:

- `Type` expands to a fresh level metavar; level constraints (`i ≤ j`) are collected, solved, and
  generalized;
- If unsolvable ⇒ “universe inconsistency” with the minimal cycle; `Type: Type` is rejected at the
  same level;
- Level syntax remains implicit (Q1); when necessary, use internal attributes/library annotations,
  keeping the source level clean.

**Index unification**:

- First-order and in constructor form: `Nat.succ`/`0`/variables/reducible `add`/`mul`;
- Unification is limited to constructor form; write `k + 1` as `Nat.succ(k)`;
- If it is undecidable or ambiguous ⇒ report “cannot infer index” with expected/actual values and a
  suggestion to write the constructor form explicitly;
- An index-unification failure becomes a type error (the E1002 family); `Unproven` is used only for
  failed proof obligations.

**Implicit arguments**:

- Type parameters (kind `Type`) are implicit;
- A constructor's free index variables are implicit;
- Ordinary function value arguments are explicit by default; the old q=0 “call-site evidence” is
  replaced by the kernel's proof obligations (the q amendment in this section);
- If inference fails, report “cannot infer implicit argument” with candidates and an explicit form;

**The q amendment** (to RFC-011 §4.1):

- q is an **erasure/ownership reading**: `q=0` means that the binding is erased from the runtime
  layout; `q=1/ω` means that it is retained (Move/Dup are described in RFC-009);
- q is determined by use analysis/the erasure pass; the condition for `q=0` is that neither runtime
  computation nor layout requires the value; otherwise q=1/ω is used;
- The old strength declaration “type-position reference ⇒ q=0” is **retired**; a type-position
  reference now indicates only a type dependency;
- The old “four sources of call-site evidence” obligation for q=0 **type checking** is retired;
  proof obligations for `Assert`/propositions are handled by the kernel/027's dispatch;
- The singleton/pinning rules for `n: N` are independent of q: it remains a singleton type and is
  still checked under RFC-011 §4.1; the retirement in this section is limited to the former
  requirement that “an ordinary value argument appearing in a type position must have q=0 +
  four-source evidence”;
- **Registration point and cross-module propagation**: the registration point for q moves from the
  strength declaration in the signature (currently `ast::Param.quantity`) to the
  erasure/use-analysis result; an exported function signature must carry the q of every argument,
  otherwise the caller's view of arguments and the implementation header's view of bindings cannot
  be derived (RFC-011 §4.1);
- **Derived views and diagnostic codes**: the “caller argument view / implementation-header binding
  view” and the counting rules for E1011 and E1112 in RFC-011 §4.1 now take erased q as their input;
- **RFC-009 wiring**: the statement “q=0 is driven by the strength declaration in RFC-011 §4.1” is
  amended in the same commit (§8.2, §10.3);
- Existing accepted programs remain valid: they already use q=0 values only in type positions or
  have compile-time evidence; the new rules turn “type-position reference plus runtime use” from an
  error into legal code (class-D relaxation).

**Boundary of `n: N`**:

- When `N` is a compile-time value, `n: N` remains a singleton type (pinned); the value may exist at
  runtime and may be erased/constant-folded;
- When `N` is a runtime value, v1 keeps `n: N` restricted to compile time: report an error and
  suggest `(n: Nat)` plus an equality proposition; runtime singletons are Q4;
- This boundary preserves the compatibility surface of the issue #529 ruling, while ordinary
  dependent types remain available.

**Errors**: §5.12.

### 5.7 Erasure and runtime representation

**Erased objects**:

| Object                                     | Compile time           | Runtime                                                             |
| ------------------------------------------ | ---------------------- | ------------------------------------------------------------------- |
| Types/universes/indices                    | Checking/normalization | Erased                                                              |
| Proof terms (`space=Proof`)                | Kernel checking        | Completely erased                                                   |
| Type-level terms (`space=TypeLevel`)       | Checking/normalization | Completely erased (proof irrelevance applies only to Proof)         |
| Proof fields (records/constructors)        | Proposition/evidence   | Erased; source-level constructor arguments contain only data fields |
| `q=0` bindings                             | Type/evidence          | Erased                                                              |
| Data fields/data constructors              | Type/layout            | Retained                                                            |
| Dependent data fields (`snd: B(fst)` in Σ) | Type dependency        | The witness/data are retained as needed                             |

**Discipline**:

- **Elimination matrix**: Data may eliminate into any space (data may be used in proofs); TypeLevel
  may eliminate into TypeLevel or Proof; Proof may eliminate into Proof, while large elimination
  into TypeLevel is constrained by the singleton elimination criterion below; elimination from
  Proof/TypeLevel must not produce Data (except `Never` and `Void`);
- **Singleton elimination criterion (large elimination from Proof families)**: when `D` is in Proof
  space, the recursor whose motive result is `Type` is available only if `D` satisfies the following
  condition—**it has at most one constructor, and every non-Proof field can be recovered from the
  index (elimination introduces no new information)**. Satisfying families include `Eq` (sole
  constructor `refl` has no fields), `Void`, `Never`, `Acc` (the constructor field is a function
  returning `Acc`, and `x` is an index), as well as `And` when P/Q are Proof (sole constructor
  `pair` has only Proof-space fields) and `ExistsI` (the witness is in an index position, and
  constructor field `p` is in Proof space); families that do not satisfy it include `Exists` (the
  witness is a field and cannot be recovered from the index), `Or` (two constructors), and `Le` (two
  constructors); they may eliminate only to `Proof`;
- **Why this must be tightened**: proof irrelevance makes any two `pack` terms for `Exists(Nat, P)`
  definitionally equal; if large elimination into `Type` were also permitted, then
  `F (pack 0 _) ≡ F (pack 1 _)` would imply `Bool ≡ Nat` (§5.4). Downgrading proof irrelevance to a
  propositional axiom does not close the hole either: `cong F` gives `Eq(Type, Bool, Nat)`, and
  `Bool = Nat` is refutable in MLTT (take the inverse function `e⁻¹ : Nat -> Bool`; the three
  elements `0`/`succ 0`/`succ (succ 0)` map into two values, so the pigeonhole principle gives
  `i ≠ j`, while `e⁻¹ i = e⁻¹ j`; then injectivity of `e` gives `i = j`). Lean 4 and Coq similarly
  permit large elimination from `Prop` only under the singleton elimination criterion;
- **The exact criterion and `Acc`**: the criterion is “elimination introduces no new information.”
  The standard `Acc` constructor is `acc : (∀ y, r y x -> Acc r y) -> Acc r x`; `x` is an index, and
  the constructor field is a function returning `Acc` (Proof), so elimination introduces no new data
  information, and large elimination via `Acc.rec` is safe (Lean 4 uses it to support well-founded
  recursion). The `w` of `Exists` is a field and cannot be recovered from the index, so elimination
  would extract data from an irrelevant proof. Under proof irrelevance, `Or`/`Le` are semantically
  singleton, but they have two constructors, so the singleton elimination criterion rejects them;
  the criterion examines constructor shape and index recoverability. v1 implements only structural
  recursion (Q7), but the criterion is written in its precise form to leave room for well-founded
  recursion in Q7;
- **Record/constructor fields**: proof fields and type-level fields are erased field by field
  according to `space`; proof fields in Data records are absent from the runtime layout (the rule in
  RFC-027 §14.6 is retained);
- **Singletons/indices**: the runtime representation of `Vec` is a tagged list, and its length index
  is erased; if the `n` of `Array(T,n)` is used for layout, it takes q=1/ω; if it is used only for
  types, it is erased;
- **Singletons/`n: N`**: v1's compile-time singleton types continue to use the existing
  representation (the value is a literal/constant);
- **Code generation**: core → erased IR; constructor tag + data fields; index refinement in `match`
  is completed at compile time, and runtime dispatch uses only tags; proof arguments are erased at
  call sites;
- **Trust boundary**: the erasure pass is a code-generation trust surface; an erasure error
  manifests as incorrect runtime behavior and does not affect the kernel's logical conclusions;
  erasure correctness relies on testing and auditing.

### 5.8 Interface with RFC-027's Kernel, Certificates, and SMT

**Kernel entry point**:

```text
Kernel::check(Γ, term, type, signature) -> Result<(), CheckError>
```

- `Γ` is the real type context; assumptions are variables; Γ comes only from a real type context
  (path conditions are materialized by elaboration into Proof variables in Γ, §5.1); `Assumption` is
  a variable reference;
- `signature` supplies axioms/external lemmas/rules/libraries; axioms and opaque constants must be
  registered, hashed, and auditable (§5.5);
- `check` is a pure function that performs rule checking only; exhausting the fuel causes
  failure/`Unproven`;
- Design outline §4.9 initially wrote `Kernel::check(signature, proof_term, proposition, Γ)`; that
  section notes that the argument order follows RFC-011c, so this document uses
  `(Γ, term, type, signature)`.

**Relationship with `Certificate`**:

- Internal proofs use proof terms; `Certificate`/`ProofStep` remain reserved for external
  lemma/axiom libraries (SMT adapters and lemmas produced by tactics);
- An external lemma is a `lemma(id)` constant; its proposition is in the `signature`; its evidence
  is either a core proof term (checked recursively) or an external certificate (replayed according
  to registered rules);
- The sole exit for `Proved` is a successful `check`; the three-valued `CheckVerdict` remains at the
  orchestration layer (the implementation's `ProofResult = Result<(), ProofFailure>` is binary; the
  risk of coexistence is unified by an RFC-027 amendment, and is registered in design outline §9.2);
- `unsat` provides only candidates; a `sat` model must be converted into a kernel-checkable
  counterexample/certificate before it becomes `Disproved` (the rule in RFC-027 §8 is retained);
- SMT adapters produce proof terms/lemmas/certificates; `unsat` for an unregistered theory must not
  enter `Proved` (the rule in RFC-027 §8.3 is retained).

**Amendments to existing RFCs** (the table below is the sole authoritative mapping; §10.3 lists only
rules newly added or removed by this document):

| Provision                      | Current state                                                                              | 011c                                                                                                                                                                                                                                                  |
| ------------------------------ | ------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check`             | Three arguments + certificate steps                                                        | Four arguments `(Γ, term, type, signature)`; proof terms are primary, while certificates are used for external lemmas; this is the same set of arguments as in design outline §4.9                                                                    |
| §4.1 `SortSpace`               | Per-family `space` in signatures                                                           | `space` becomes a type judgment plus a space template registered in the declaration; records/Π are computed structurally, while inductive families use template instantiation; the value domain expands from two values to three (adding `TypeLevel`) |
| §4.2 `ProofStep.context`       | The certificate carries Γ                                                                  | Removed; assumptions may come only from a real Γ, and path conditions are materialized by elaboration into Proof variables in Γ                                                                                                                       |
| §4.3 Proof functions           | `ExplicitProof(AstNodeId)`                                                                 | Proof terms; checked directly by the kernel                                                                                                                                                                                                           |
| §13 Erasure                    | Certificate erasure + witness erasure                                                      | The same discipline, extended to type/index/Proof elimination restrictions (including the singleton elimination criterion)                                                                                                                            |
| §14 Σ                          | Restricted Σ with evidence fields                                                          | Complete dependent records; data/proof fields are erased according to space                                                                                                                                                                           |
| RFC-010 Variant classification | Every field returns `Self`                                                                 | Generalized to “returns any instance of the family”; `Self` is a special case                                                                                                                                                                         |
| RFC-010 Inference discipline   | Types are self-contained; no new inference rules; expected positions flow in one direction | Adds first-order index unification, allowing expected types/argument types to infer index variables backward; the self-contained nature of type-qualified constructors is retained (§4.4)                                                             |
| RFC-010 Bare constructor names | Type-qualified; no bare names                                                              | The type-qualified form is retained                                                                                                                                                                                                                   |
| RFC-011 §4.1 q                 | Type-position reference ⇒ q=0 + four-source call-site evidence                             | q becomes an erasure/ownership reading; evidence obligations are handled by the kernel; the `n: N` pinning rule is retained                                                                                                                           |
| RFC-011 §4.1 Derived views     | Two views + E1011/E1112 counted by q                                                       | Now take erased q as their input (§5.6)                                                                                                                                                                                                               |
| RFC-011 §1.4 Explicit filling  | Explicit type arguments                                                                    | Retained: explicit type argument = explicit Π application                                                                                                                                                                                             |
| RFC-009 §Quantifier wiring     | q=0 is driven by the strength declaration in RFC-011 §4.1                                  | Now driven by erasure/use analysis (§5.6)                                                                                                                                                                                                             |
| RFC-039 Stage contract         | Exhaustive enumeration of 12 stages                                                        | Adds candidate stages `CoreElaboration`/`CoreCheck`; equivalence criteria use the union of C1–C6 from 03                                                                                                                                              |
| The ruling in issue #529       | Type positions accept only compile-time values                                             | Overturned (ordinary bindings and type families); compile-time semantics of `n: N` are retained                                                                                                                                                       |

### 5.9 Interface with 027c's Program Logic

011c provides only the **meta-logic**: Π/Σ/inductive families/universes/proof terms/erasure. 027c
provides **program logic**:

- States, heaps, resources, observational/trace equivalence, Hoare triples, and the semantics of
  `impl ≡ ref`;
- The representation of programs as terms (deep embedding or semantic functions) is determined by
  027c;
- 011c guarantees that 027c can express the required types: `State` records, `Hoare` type families,
  `forall`/`exists`, equality, and induction;
- 027c's proof obligations enter the same kernel; there is only one proof checker, the kernel.

**Boundary**: the concrete types of `State`/`Hoare`/`Program` are defined by 027c; 011c only
guarantees that they can be expressed using Π/Σ/inductive families. The 027c draft is pending
(design outline P0-02), and this document's value-dependent quantifier capability is accepted
against 027c's semantic objects as its precondition.

### 5.10 Migration from HM/`MonoType`/Monomorphization

**Target architecture**: one core, one semantics.

- Add a core layer: `Term`/`Type`/`Context`/`Kernel`/`Elab`; place it between the frontend and IR
  according to the four layers in RFC-039;
- Source → core: elaboration; core → IR: erasure/monomorphization/lowering;
- Existing HM/`MonoType` is an **elaboration strategy and degraded representation**, while the core
  is the sole semantics; there is one criterion (when HM accepts but the core rejects, report
  according to the core);
- `DepFn` is a dormant seed; the core's `Π` is the authoritative representation; `MonoType::DepFn`
  is only the degraded signature after erasure;
- `Refined` becomes a refinement layer (predicate + proof field); `Struct` is extended to dependent
  records; `Enum` is extended to inductive families;
- Monomorphization: type parameters/indices are erased; q=0 is specialized; data layout follows the
  erased types; core semantics are preserved;
- **Migration period**: declarations not yet brought into the core use the legacy path and are
  explicitly marked; a given set of declarations uses only one path; verification-related
  declarations must be brought into the core; the goal is to remove the legacy path in P2/P3.
- **The core and runtime code share one source**: the core serves both verification and runtime; a
  “second, verification-only language” would cause accepted code and runtime code to diverge.
- **Equivalence criteria**: adoption of the core layer uses the union of C1–C6 from
  [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md)—existing accepted programs that
  do not hit inductive-family reclassification must exhibit zero drift in normalized IR snapshots
  and corpus differentials; matches are registered as class D and their baselines regenerated in the
  same commit; the core → IR erasure path is included in the C4 (IR shape) and C2 (orchestration)
  criteria.

### 5.11 Trust Base (TCB)

**Trust structure**:

| Layer                         | Contents                                                                                                         | Rationale for trust                                               | Failure consequence                                                  |
| ----------------------------- | ---------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- | -------------------------------------------------------------------- |
| TCB-0 Kernel                  | Type checking, defeq, universes, positivity, space, elimination restrictions                                     | Small, pure, auditable; rule tests/mutation tests                 | A false proof is accepted (logical unsoundness)                      |
| TCB-1 Signature/Axioms        | Prelude, `Eq`/`Le`/`Acc`, classical axioms, SMT lemmas, external certificate rules                               | Explicit registration, hashing, auditing; fewer axioms are better | A false axiom makes the logic unsound                                |
| TCB-2 Elaborator              | Source → core translation (including implicit arguments, index unification, coverage and termination heuristics) | Auditing/testing; the kernel checks the core terms it produces    | The source-level meaning is mistranslated (not caught by the kernel) |
| TCB-3 Erasure/Code generation | Core → IR/machine code                                                                                           | Testing/auditing; affects only runtime behavior                   | Incorrect runtime behavior; the `Proved` exit remains in the kernel  |

Producers (SMT/tactics/proof search) are outside the TCB: they provide candidates only; a
certificate affects `Proved` only after passing the kernel.

**Honest declaration**:

- The numbering uses TCB-0..TCB-3; producers are outside the TCB, and the numbering is unrelated to
  RFC-039's four L1–L4 layers (compiler stage divisions);
- Kernel consistency, strong normalization, and correctness are deferred to subsequent formalization
  and auditing; this document follows standard MLTT/CoC rules and additionally introduces the
  combination of “proof irrelevance + singleton elimination criterion”;
- The kernel's `space` registrations, prelude axioms, and positivity/universe checks are trust
  surfaces: the correctness of registration and rule implementation determines reliability;
- The elaborator is a trust surface for **source-level meaning**: the kernel guarantees that “the
  produced core term has that core type”; the correspondence between the core term and the author's
  source program is the responsibility of elaborator auditing. This is a trust assumption similar to
  Lean's;
- Erasure/code generation is a trust surface for runtime correctness; logical reliability and
  compiler correctness are separate concerns;
- The scope of “similar to Lean 4” is trust structure (small kernel + proof term + certificates +
  producers outside the TCB); maturity, performance, and ecosystem are deferred.

**Measures for reducing the trust surface**:

- Test every kernel rule; conduct adversarial testing (false proofs, universe paradoxes, negative
  induction, nonterminating proofs, forged certificates, `unsat` without a certificate, large
  elimination from Proof families such as `Exists`/`Or`/`Le` → `Type`);
- Mutation testing: deleting any check must cause the corresponding test case to fail;
- Register/hash/audit axioms; separate the prelude from user libraries;
- Separate the elaborator from the kernel; the kernel must be able to run hand-written core terms
  independently;
- Review every stage against the rule budget (X-06 in design outline §10.0).

### 5.12 Diagnostics

Every error class provides “the violated general rule + a minimal counterexample + a remedy.”
Classes:

| Class                               | Shape                                   | Example                                                       |
| ----------------------------------- | --------------------------------------- | ------------------------------------------------------------- |
| Type mismatch                       | Expected/actual + location              | `Expected Vec(Int, 2), found Vec(Int, 1)`                     |
| Index mismatch                      | Two indices + unification failure point | `Nat.succ(k) = 0 has no solution`                             |
| Cannot infer implicit argument      | Candidates + explicit form              | `Cannot infer k; write Nat.succ(...)`                         |
| Universe inconsistency              | Level constraints + minimal cycle       | `i ≤ j ≤ i on Type_i`                                         |
| Positivity violation                | Constructor/field + negative position   | `Vec occurs to the left of an arrow`                          |
| Nontermination/opacity preservation | Definition + reason                     | `partial definition cannot be unfolded in a proof`            |
| Proof failure                       | Proposition + reason + missing evidence | `Unproven: ...; provide a proof function`                     |
| Erasure restriction                 | Proof eliminated into Data              | `cannot eliminate Eq into Int`                                |
| Large-elimination violation         | Family + constructor count/field space  | `Exists witness is a field; cannot recover it from the index` |
| Cannot determine space              | Type variable + expected reading        | `cannot determine space of P; instantiate or annotate`        |

Code table: type mismatch reuses E1002, refinement violations reuse E4018, and the general
`Unproven` reuses E4023. Dedicated codes for index mismatch, inability to infer an implicit
argument, universe inconsistency, positivity violation, nontermination/opacity preservation,
large-elimination violation, erasure restriction, and inability to determine space will be
registered during the implementation round under RFC-013 §code allocation rules (new codes are
allocated according to the actual trigger surface, registered before use); this document does not
reserve code numbers.

## 6. Trade-offs

### 6.1 Advantages

- **Expressiveness**: 027c relational specifications can express value-dependent quantifiers,
  `Vec`/`Eq`/`Fin`/`Le`, and program relations;
- **Trustworthiness**: a small kernel + proof terms + producers outside the TCB; the sole exit for
  `Proved` is the kernel's `check`;
- **Unification**: types/propositions/proofs/programs use one term language; keywords and the
  specification syntax set are retained; Σ/inductive families reuse the existing record/variant
  rules;
- **Compatibility**: the old q=0 subset is a special case; `n: N` is retained; behavior of old
  accepted programs that do not hit inductive-family reclassification is preserved;
- **Evolvability**: elaboration/coverage/termination/SMT are replaceable producers; the kernel rules
  remain stable.

### 6.2 Disadvantages

- **Research-grade engineering**: elaboration, defeq, universes, inductive families, erasure,
  performance, and error messages;
- **A larger kernel**: dependent type checker + universes/positivity/erasure + axiom library; higher
  audit cost;
- **Migration risk**: during the coexistence of HM/`MonoType`/monomorphization and the core, there
  may be two semantics; the constraint is “a given set of declarations uses only one path”;
- **Learning cost**: inductive families/index unification/universes are advanced rules; the basic
  specification surface is retained, but library authors must understand them;
- **Maturity gap**: formal proofs and Lean's ecosystem/performance remain future work; this document
  completes only the alignment of trust structure.
- **Restricted large elimination**: large elimination from Proof families is permitted only for
  families satisfying the singleton elimination criterion (§5.7); type-level elimination from
  `Exists`/`Or`/`Le` must instead use an index + `Eq` constraint, or the indexed `ExistsI` form
  (§4.6); `And(P,Q)` is permitted when P/Q are Proof;

### 6.3 Risk mitigation

- Separate the kernel and elaborator; test the kernel independently;
- First build a small core (Π/Σ/Nat/Eq/`Vec`) and prototype, then expand;
- Explicitly mark `legacy` during migration; verification declarations must use the core;
- Review the rule budget; prioritize error messages;
- Audit axioms/space registrations; use mutation testing; include the singleton elimination
  criterion in kernel rule tests;
- Defer performance work until correctness is established.

## 7. Alternatives

| Alternative                     | Approach                                                                        | Boundary                                                                                                  |
| ------------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Retain the #529 ruling          | Types depend only on compile-time values + shallow verification-layer embedding | Expressive range is limited to type families over compile-time constants; proofs remain certificate steps |
| Singleton types (route 1)       | `n: N` singleton + value-level witness                                          | Expressive range is limited to singleton dependencies; `Vec(n)`/inductive families are outside the range  |
| Existential packaging (route 2) | Pack the length into `Vec`'s value                                              | The length enters the value, and type-level length guarantees are lost                                    |
| New top-level RFC-040           | Start a separate core RFC                                                       | Overlaps with authoritative RFC 011; design outline D9 has already ruled in favor of 011c                 |
| External proof assistants       | Export to Coq/Lean                                                              | Two languages/toolchains; accepted code and proofs diverge                                                |
| Library encoding only           | Simulate dependent types with records/functions                                 | No inductive families/universes/erasure discipline; the kernel cannot check proof terms                   |

## 8. Implementation Strategy

### 8.1 Stages

| Stage | Contents                                                                                  | Output                                                                 |
| ----- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| A0    | Core terms/judgments/context; a kernel prototype for hand-written core terms (Π/Σ/Nat/Eq) | Independently runnable kernel + rule tests                             |
| A1    | Inductive families/recursors/positivity/index unification/coverage                        | `Vec`/`Fin`/`Le` pass                                                  |
| A2    | Elaboration (bidirectional/metavariables/universes/implicit arguments/q amendment)        | Existing surface subset → core                                         |
| A3    | Erasure/code generation/runtime representation                                            | End-to-end `Vec`/`append` (including a length-preservation proof term) |
| A4    | Migration of HM/`MonoType`/monomorphization; legacy isolation                             | One declaration, one path                                              |
| B     | Basic usability (generic constraints/record patterns/GADTs/conditional types/Σ)           | B-01..B-05 (design outline §10.0)                                      |
| C     | Verification prototype (obligations/kernel skeleton/three rules/type-leak)                | C-01..C-04 (design outline §10.0)                                      |

A0–A4 correspond to A-01..A-10 (P0.5/P0.6) in design outline §10.0: A0 ≈ A-01..A-03, A1 ≈ A-07/A-09,
A2 ≈ A-04, A3 ≈ A-08, A4 ≈ A-05. The numbering of B-01..B-05, C-01..C-04, and X-06 likewise comes
from design outline §10.0.

### 8.2 Dependencies

- Depends on RFC-010's declaration/variant/pattern syntax; 011c requires an **extensional
  amendment** to RFC-010: `Self` → family instance (`Self` is retained as a special case);
  constructor applications add first-order index unification, allowing index variables to be
  inferred backward from expected types/argument types; the self-contained nature of type-qualified
  constructors is retained, while the remaining one-way inference rules are amended provision by
  provision according to the table in §5.8 (§4.4);
- Depends on RFC-011's q/value dependencies/generics; 011c requires amendments to the q and
  derived-view/E1011/E1112 counting rules in RFC-011 §4.1 (§5.6); §1.4's explicit filling is
  retained;
- Depends on RFC-027's kernel/signature/certificates/`Assert`; 011c requires amendments to 027's
  `check` signature, `space` (two values expanded to three plus templates), `ProofStep.context`, and
  the `CheckVerdict` name (§5.8);
- Depends on RFC-039's stages/obligation ledger/caches; adds candidate stages
  `CoreElaboration`/`CoreCheck`, with equivalence criteria using the union of C1–C6 from 03 (§5.10);
- Same batch as 027c: 011c provides the core and 027c provides program logic; the 027c draft is
  pending (design outline P0-02), and review of this document is a prerequisite for drafting 027c;
- With RFC-009/009a: q/ownership/resources are wired into the erasure and borrow layers, while the
  core type rules retain only the q reading; the statement in RFC-009 §quantifier wiring is amended
  in the same commit (§5.6).

### 8.3 Risks

| Risk                                                              | Impact                                                  | Mitigation                                                                                                                                                            |
| ----------------------------------------------------------------- | ------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dual semantics (HM vs. core)                                      | Two sets of conclusions for one program                 | One path per declaration; explicit legacy marking; verification must use the core                                                                                     |
| Elaboration complexity                                            | Error messages/performance/acceptance rate              | Start with a small core; bidirectional + metavariables; test corpus; errors first                                                                                     |
| Index unification/coverage                                        | False rejection/undecidability                          | First-order constructor form; conservative rejection; kernel backstop                                                                                                 |
| Universe inference                                                | Unsolvability/performance                               | Level metavars + constraints; conservative generalization; report the cycle in errors                                                                                 |
| Erasure errors                                                    | Runtime errors                                          | Erasure-pass testing/auditing; separation from logical trust                                                                                                          |
| Compatibility-breaking migration                                  | Old code behavior changes                               | Preserve behavior of old accepted programs that do not hit inductive-family reclassification; register matches as class D and regenerate baselines in the same commit |
| Performance                                                       | Slow compilation                                        | NBE/caching/incremental work deferred; prioritize correctness                                                                                                         |
| Drift in inductive-family classification of existing declarations | Record/rejection changes to inductive family/acceptance | Scan the entire repository and std before implementation; register each class-D behavior change; regenerate baselines in the same commit                              |
| Restricted large elimination from Proof families                  | Type-level existence/disjunction must be rewritten      | Singleton elimination criterion; indexed + `Eq`-constrained alternative added to the prelude                                                                          |

### 8.4 Acceptance and metrics

- Kernel soundness: zero false acceptances under adversarial/mutation testing; every rule has
  positive and negative examples; the adversarial list is in design outline §11.1, with the
  large-elimination-of-Proof-families and unknown-space families added here;
- Type precision: type-leak audit classification failures are eliminated or registered;
- End-to-end: `Vec/append`, `head`, `Eq` symmetry/transitivity, and the `Money` specification pass
  kernel checking;
- Gates: `cargo fmt`/`clippy`/tests/docs; baselines regenerated in the same commit;
- Metrics: specification line count, automated proof rate, verification time, and error rate;
  acceptance metrics are defined by this section, and expression complexity is excluded.

## 9. Open Questions

| #   | Question                                         | Options                                   | Recommendation                                                                                            | Requires a ruling   |
| --- | ------------------------------------------------ | ----------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------- |
| Q1  | Should universe levels be exposed in the syntax? | Implicit/explicit `Type n`                | Implicit; retain the keyword set                                                                          | No (implementation) |
| Q2  | proof irrelevance                                | Kernel rule/axiom/defer                   | **Already ruled**: kernel rule + `space` guard + singleton elimination criterion (§5.4, §5.7)             | No (already ruled)  |
| Q3  | User-defined Proof inductive families            | Allow/prelude only                        | v1 is prelude only (And/Or/Exists/ExistsI in §4.6 are prelude); users use records/`Assert`                | Yes (scope)         |
| Q4  | Runtime singleton `n: N`                         | Compile-time restricted/runtime singleton | v1 is compile-time restricted; runtime singletons are deferred                                            | Yes (compatibility) |
| Q5  | q polymorphism                                   | Declaration-level q/call-site q           | v1 is declaration-level; q polymorphism is deferred                                                       | No (implementation) |
| Q6  | Scope of index unification                       | First order/arithmetic                    | First-order constructor form                                                                              | No (implementation) |
| Q7  | Mutual/well-founded recursion                    | Structural/`Acc`/measure                  | v1 is structural; the singleton elimination criterion already covers `Acc` (§5.7), with the rest deferred | Yes (scope)         |
| Q8  | Coinduction/quotients/classical logic            | Core/axioms                               | Outside core scope; register axioms                                                                       | Yes (scope)         |
| Q9  | Elaborator trust                                 | Auditing/LCF certificates                 | Audit + kernel checking of core terms; LCF deferred                                                       | Yes (trust surface) |
| Q10 | SMT proof format                                 | Alethe/registered rules                   | Registered rules + adapter; determined by the RFC-027 amendment                                           | Yes (027 scope)     |
| Q11 | K/reflection for `Eq`                            | Axiom route                               | K follows the registered-axiom route; introduce it when needed                                            | Yes (logic)         |
| Q12 | Code generation/performance targets              | Interpreter/IR/LLVM                       | Start with IR/interpreter; LLVM later                                                                     | No (implementation) |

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

| Term                            | Meaning                                                                                                                                                |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| space                           | Usage reading Data/Proof/TypeLevel; controls erasure and elimination; templates are instantiated with arguments                                        |
| space template                  | Space rule registered in an inductive-family declaration: constant (`Vec`/`Eq`) or parameterized (`And`/`Or`)                                          |
| Singleton elimination criterion | At most one constructor, and every non-Proof field can be recovered from the index; the condition for permitting large elimination from Proof families |
| Large elimination               | A recursor whose motive result is `Type` (large elimination)                                                                                           |
| Recursor                        | An inductive family's eliminator `D.rec`; cases carry inductive hypotheses for recursive fields; ι reduction                                           |
| Index unification               | Solving free index variables from the expected type/argument types when applying a constructor; first-order constructor form                           |
| Constructor free variable       | An unbound variable in a constructor field type (such as `k` in `Vec.cons`); implicitly universally quantified                                         |
| Opaque constant                 | A definition kept opaque by the kernel; equivalent to an axiom and usable only after registration                                                      |
| TCB-0..TCB-3                    | Trust-base layers: kernel / signature / elaborator / erasure; producers are outside the TCB                                                            |

Definitions of Π, Σ, inductive families, proof terms, defeq, erasure, and elaboration are in design
outline §13.1; this document registers only the new terms.

### 10.3 Provision Cross-reference with Existing RFCs

The mapping between the ruling in issue `#529` and the provisions of RFC-010/011/027/039/009 is in
the amendment table in §5.8; this appendix lists only rules newly added or removed by this document:

| Category              | Contents                                                                                                                                                |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Added rules           | Implicit universal quantification of constructor free index variables (§4.4); space templates and three-valued readings (§5.1)                          |
| Removed restriction   | Type positions accept only compile-time values (the ruling in issue #529, §2.3)                                                                         |
| Superseded provisions | RFC-010 variant classification, RFC-010 inference discipline, RFC-011 §4.1 q and derived views, RFC-027 §4/§4.1/§4.2, RFC-009 §quantifier wiring (§5.8) |
| Retained provisions   | `n: N` singleton pinning, explicit type arguments, `Assert`/`IsTrue`, and RFC-010 type-qualified constructors (§4.7, §5.6, §5.8)                        |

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

- Move it to `rfc/review/` and update the RFC index and `TRACKING.md` (generated by script);
- Review it in the same batch as 027c (the 027c draft is pending); amendments to dependent
  RFC-010/011/027/009 are applied directly to their corresponding texts;
- This document states design rules in the present tense; add implementation status and the PR after
  implementation is complete;
- Provisions take effect when the RFC is accepted; SPEC is synchronized afterward; the dependency
  chain of this document points only upward (RFC → SPEC).

## 12. References

- Lean 4: _Theorem Proving in Lean 4_; Lean 4 kernel (dependent type checker, `Prop`, universes,
  singleton elimination).
- Coq: _Certified Programming with Dependent Types_ (CPDT); `Prop`/`Set`/`Type`, proof irrelevance,
  singleton elimination.
- Agda: _Programming Language Foundations in Agda_; inductive families, GADTs, coverage.
- Idris 2: quantitative type theory (QTT); q=0/1/ω and erasure as references.
- A. Chlipala, _Formal Reasoning About Programs_; Hoare/relational semantics (027c background).
- [RFC-010 Unified Type Syntax](../accepted/010-unified-type-syntax.md),
  [RFC-011 Generic Type System](../accepted/011-generic-type-system.md),
  [RFC-027 Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md),
  [RFC-039 Compiler Architecture](../accepted/039-compiler-architecture.md).
- [RFC-009 Ownership Model](../accepted/009-ownership-model.md),
  [RFC-009a Borrow Proof Pipeline](../accepted/009a-borrow-proof-pipeline.md) (q/ownership wiring).
- [RFC-013 Error Code Specification](../accepted/013-error-code-specification.md) (§code allocation
  rules),
  [RFC-027a Explicit Measure for Termination Checking](../accepted/027a-termination-explicit-measure.md),
  [RFC-010b Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md).
- [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md) (equivalence criteria C1–C6 and
  semantic-correction routing).
- [Design outline verification.md](../../dev/design/verification.md) (§2.0 core, §2.8 domain
  examples, §4.9 kernel form, §5.1a rule budget, §9.9 carrier, §10.0 WBS numbering, §11.1
  adversarial list, §13.1 terminology).
- Issues #529 (three routes for dependent types and the ruling that “type positions accept only
  compile-time values”), #535 (defeq kernel), #536 (Σ records), and #603 (this document).
