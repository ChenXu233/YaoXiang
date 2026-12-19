---
title: 'RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)'
status: 'Draft'
author: 'Chen Xu'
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
> **Same review batch**: Sub-RFC-027c (relation specifications; the draft has been written:
> `rfc/draft/027c-relation-specs.md`). Their division of labor is as follows: 011c provides the core
> type theory for the language and proof terms, while 027c provides program logic and relational
> semantics.
>
> **Status**: Draft. This document defines the core rules and trust boundaries; consistency, strong
> normalization, and kernel correctness are deferred to subsequent formalization and auditing.
> Implementation proceeds along Tracks A/B/C of the design outline.

## 1. Summary

This document expands YaoXiang's type core from “HM inference + compile-time value dependency” to
**complete Π/Σ**: dependent functions, dependent records (Σ), inductive families, universes,
definitional equality, proof terms, elaboration, termination/positivity checking, and erasure.

The extension preserves the existing keywords and specification surface. The three existing
specification rules (`Name: Type = { ... }` for named types/type families; a proof is a function
returning a proposition type; precondition = parameter types, postcondition = return type) remain
unchanged; what changes is the **interpretation** of the rules:

- The type of an ordinary function parameter may depend on a runtime value
  (`(n: Nat) -> Vec(T, n)`), provided the value is known at runtime;
- Later record fields may depend on earlier fields; Σ is such a record and retains the record
  syntax;
- Function fields in variant declarations may return **any instance of the family**; this is an
  inductive family and retains the variant syntax;
- Propositions remain types, and proofs remain terms; the kernel changes from a “step replayer” into
  a dependent type checker;
- `q ∈ {0, 1, ω}` is downgraded to an **erasure/ownership reading**; compile-time evidence
  obligations are replaced by the kernel's proof obligations.

The **trust structure** is similar to Lean 4: a small kernel checks core terms; elaboration,
coverage checking, termination heuristics, and SMT/tactics are producers outside the TCB; the sole
exit for `Proved` is the kernel's `check`. This document fixes that structure; maturity alignment is
deferred to subsequent work.

## 2. Motivation

### 2.1 Three limitations of the current system

**Limitation one: types can depend only on values known at compile time.** RFC-011 §4.1 treats a
“type-position reference” as a strength declaration, yielding `q=0` (compile-time value, erased at
runtime), after which call sites are checked against four sources of evidence. This design makes
`Array(T, N)` and `Matrix(T, Rows, Cols)` available while barring “types depend on runtime values”:
in `f(y)`, when `y` is a runtime value, the old rules can only reject the program (the adjudication
in issue #529; see RFC-011 §4.1 and RFC-027 §3.4), or require the author to turn `y` into a
compile-time constant.

**Limitation two: Σ is only a restricted form of “record + evidence field.”** RFC-027 §14 already
permits record fields to refer to preceding fields and uses the `space=Proof` criterion to erase
evidence fields. However, the `P` in `w: P(v)` is limited to registered proof families; field types
are not yet arbitrary dependent types. The **data** portion of Σ (`snd: B(fst)`, where `B` is a type
family indexed by a runtime value) is not yet a first-class type.

**Limitation three: proofs are certificate steps or Bool executions and have not yet become proof
terms.** The `Certificate` in RFC-027 §4 is a transitional form: an external producer supplies steps
and the kernel replays them. Its expressive range is limited to first-order derivations;
dependent-type proofs such as “for every `n`, `append` preserves the length of `Vec(T, n)`” remain
beyond its expressive range. Bool proof functions are merely interpreter executions during
migration, and their trust assumptions have not yet been written into the type system.

### 2.2 Why complete Π/Σ is necessary

The goal of the verification layer is to **accept code written by AI/LLMs or humans**, with the
criterion that **proofs can be checked independently**. This requires:

1. **Value-dependent quantifiers**: the relation specifications in 027c must be able to express
   `forall n: Nat, Vec(T, n) -> ...` and `forall s: State, {P(s)} c {Q(s)}`. These quantifiers
   exceed the expressive range of type families with only compile-time-constant parameters.
2. **Proof terms**: propositions = types and proofs = terms; the kernel checks proofs by the same
   rules it uses to check `add(a, b): Int`. Certificates remain available for external lemma/axiom
   libraries.
3. **Inductive families**: `Vec`, `Eq`, `Fin`, `List`, and `Le` are everyday vocabulary for
   specifications and proofs. Enumerations/records are proper subsets of them, and “length,”
   “index,” and “induction hypothesis” remain beyond their expressive range.
4. **Erasure discipline**: proofs, types, and indices are erased from the runtime layout; otherwise
   “verification” would change program behavior and the acceptance result would lose credibility.
5. **A unified term world**: types, propositions, proofs, programs, and resources share one set of
   terms; otherwise every new verification feature would require inventing a second language (the
   discipline of RFC-027 §4).

### 2.3 Relationship to prior adjudications

- **The adjudication in issue #529** (see RFC-011 §4.1 and RFC-027 §3.4): its conclusion was “types
  do not depend on runtime values”; this document overturns that conclusion. The reason is that the
  verification layer needs complete Π/Σ, and ordinary bindings and type families must be able to
  depend on runtime values. #529 originally left Π/Σ as a terminal-state goal, and this document
  follows that path. The compile-time singleton semantics of `n: N` is preserved (§4.7).
- **#529** identifies three routes for dependent types (singleton/existential packaging/complete
  Π/Σ); this document takes the third, and §7 explains the boundaries of the first two.
- **#535 / #536**: the `defeq` kernel and the restricted implementation of Σ records have landed;
  this document extends the existing implementation to the complete form.
- **RFC-011**: 011 retains the **surface** and examples of generics/value dependency; 011c carries
  the core. The q=0 call-site evidence in 011 §4.1 is replaced in 011c by proof obligations (§5.6),
  requiring one amendment to RFC-011.
- **RFC-027**: 027 retains the three-valued `CheckVerdict`, `LogicSignature`, and producer trust
  model; 011c expands the object checked by the kernel from `Certificate` steps to proof terms,
  while certificates remain in use for external lemma/axiom libraries (§5.8).

### 2.4 Non-goals

- The specification keyword set remains unchanged (`theorem`/`requires`/`ensures`/`Prop`/`by`, etc.
  are all absent);
- The verification layer and programs share the same terms and the same file suffix; the translation
  pipeline to Coq/Lean is subsequent work;
- Program logic and relational semantics are carried by 027c;
- Number theory, arithmetic decision procedures, units, and physical libraries: the core provides
  only `Nat`/`Int` and the reductions of `add`/`mul` for indices; widening, overflow, arithmetic
  lemmas, and domain-library proofs enter `LibraryRef`/P7;
- A tactic language, SMT proof producers, and the IDE belong to the implementation rounds;
- Formal verification of the kernel and alignment with Lean 4's maturity are subsequent work.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                                           |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressiveness  | Can express `Vec`, `Eq`, `Fin`, `Le`, `Sigma`, and `Exists`; can prove that `append` preserves length and that `head` requires non-emptiness                        |
| Trustworthiness | The kernel is small, pure, and auditable; the sole exit for `Proved` is the kernel; `unsat`/tactics are outside the TCB                                             |
| Checkability    | Proofs are core terms, and the kernel checks them by rule; criteria use only core terms                                                                             |
| Compatibility   | Existing legal programs that are not reclassified as inductive families retain their behavior; the old q=0 subset is a special case; `n: N` semantics are preserved |
| Diagnosability  | Errors provide a “general rule + minimal counterexample + remedy”; see §5.12 for the shape                                                                          |
| Evolvability    | Core rules are separated from elaboration; rule changes go through an RFC; heuristics remain in elaboration                                                         |

### 3.2 Rule budget

**The set of syntax rules in this document remains unchanged.** The syntax surface does two things,
plus two additional elaboration/kernel rules:

1. **Generalize one existing declaration rule**: the return type of a variant field is generalized
   from “must be `Self`” to “any instance of the family”; these are the inductive families of §4.4.
   `Self` is a special case.
2. **Remove one restriction**: type positions may contain only compile-time values (the adjudication
   in issue #529). After removal, ordinary bindings may depend on runtime values; the compile-time
   singleton semantics of `n: N` is preserved.
3. **Add an implicit quantification rule for index variables**: free variables that are not bound in
   constructor field types are implicitly universally quantified as index variables, and are
   inferred uniformly from indices when a constructor is applied (§4.4, §5.6).
4. **Add a space template rule**: the usage reading of a family application is instantiated from the
   template registered by its declaration; the `space` reading expands to `Data`/`Proof`/`TypeLevel`
   (§5.1).

The rule-budget gate is answered point by point below:

| Question                                                                     | Answer                                                                                                                                                                                                                                                                                       |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added? Which old rule was removed?                            | Two rules were added (implicit quantification of index variables and space templates); the syntax rule set remains unchanged; the restriction “type positions may contain only compile-time values” was removed; q=0 call-site evidence obligations are replaced by kernel proof obligations |
| Is this a local desugaring of existing rules?                                | Yes: Σ = dependent record; inductive family = generalization of the variant rule; Π = dependent interpretation of the existing function type; one term language                                                                                                                              |
| Can it express three cross-domain examples?                                  | Yes: §4.8 gives shopping-cart (business), `Vec/append` (data structure), and projectile (physics) examples; the four examples in §2.8 of the design outline are written in the current syntax and serve only as background                                                                   |
| What is the prediction cost for new users/AI?                                | The basic specification surface is preserved (three rules + two conventions); advanced rules (inductive families, universes, q) are isolated, so users writing business specifications need not memorize them                                                                                |
| Can each error be stated in one sentence as a general rule + counterexample? | Yes: §5.12 gives the shape for each error category                                                                                                                                                                                                                                           |

**Known costs**:

- This is research-grade engineering for the core type theory: elaboration, defeq, universes,
  inductive families, erasure, performance, and error messages are all long-term work;
- A larger kernel: dependent type checker + defeq + universes/positivity/erasure + axiom library;
- Existing HM/`MonoType`/monomorphization must be migrated; coexistence of two semantics is the
  greatest risk (§8.3);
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

The judgment forms are:

```text
Γ ⊢ t : T            项 t 的类型是 T
Γ ⊢ T : Type_i       T 是第 i 层宇宙的类型
Γ ⊢ T : σ            T 的用途读数是 σ（Data | Proof | TypeLevel）
Γ ⊢ t ≡ u : T        t 与 u 在 T 上定义相等
Γ ⊢ D ok             归纳族 D 的声明合法（正性/宇宙/构造子）
```

`Γ` is the **type context**: variable bindings + propositional assumptions. An assumption is a
variable of Proof type; Γ has only one channel for variable bindings (an amendment to RFC-027 §4.2,
§5.8).

### 4.2 Π: dependent functions

The existing function type `(x: A) -> B` is already in the syntax; this document changes only its
interpretation:

- When `B` does not refer to `x`, it is an ordinary function type;
- When `B` refers to `x`, `x` may be a runtime value; `B(x)` is a dependent type;
- Type parameters `(T: Type)` remain implicit and erased; ordinary value parameters are explicit;
  explicit type arguments remain legal (`f(Int)(x)` is an explicit Π application, i.e. the explicit
  instantiation of RFC-011 §1.4);
- The result type of an application `f(a)` is `B(a)`; `a` may be a runtime term;
- β/η are definitional equality rules (§5.4).

```yaoxiang
# Existing form: the return type does not depend on the parameter
add: (a: Int, b: Int) -> Int = a + b

# New interpretation: the return type depends on the parameter
replicate: (T: Type, n: Nat, x: T) -> Vec(T, n) = ...
```

`n` is a runtime parameter; the type of `replicate(3, x)` is `Vec(T, 3)`. The old system would
require `n` to be a compile-time constant because it appeared in a type position; 011c removes that
requirement.

### 4.3 Σ: dependent records

Σ is the dependent form of a record and retains the record syntax:

```yaoxiang
Sigma: (A: Type, B: (A) -> Type) -> Type = {
    fst: A,
    snd: B(fst),
}
```

- Later fields may refer to earlier fields; this generalizes the existing rule from RFC-027 §14: the
  type of `snd` is `B(fst)`, and `fst` may be a runtime field;
- Construction: `Sigma(A, B)(a, b)`; projections: `p.fst`, `p.snd`;
- Pairing retains the record construction syntax; the `Σ` keyword remains absent;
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

The two have the same payload shape (witness + proof) but different usage readings: a value of
`Sigma` may be treated as data and projected; a value of `Exists` is used only for proofs, and its
witness may be eliminated only within Proof space (the elimination restriction in §5.7). In v1, the
only user-side route for expressing existence propositions is the prelude's `Exists`; user-defined
Proof records carrying witnesses must be registered (Q3).

### 4.4 Inductive families: generalization of the variant rule

The existing variant rule (RFC-010) requires that all fields of the type body be function types
whose return types, after substitution, are `Self`. 011c generalizes it as follows:

> **All fields of the type body are function types; every field's return type is an application of
> this family at some index expression. If this holds, all fields are promoted to constructors;
> otherwise the entire declaration is a record.**

`Self` is a special case of “an application of the family at the head parameters.” There is only one
new elaboration rule:

> **Free variables that are not bound in constructor field types are implicitly universally
> quantified as index variables; when a constructor is applied, they are inferred uniformly from the
> indices.**

This rule is part of the variant rule; the GADT form retains the existing syntax, while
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

# Less than or equal: le_n is at (a, a); le_s is at (a, succ(k))
Le: (a: Nat, b: Nat) -> Type = {
    le_n: () -> Le(a, a),
    le_s: (Le(a, k)) -> Le(a, Nat.succ(k)),
}
```

`k` is a free index variable in `Vec.cons`, `Fin.fzero`, and `Le.le_s`; it is inferred uniformly
when a constructor is applied from the expected type/argument type. In
`Vec(Int, 3).cons(head, tail)`, `k=2` is inferred from `tail: Vec(Int, 2)` and the result index
`Nat.succ(k)=3`.

**Scope of index unification** (§5.3): first-order and constructor-form. `Nat.succ(k)`, `0`,
variables, and the **reduction** of `add`/`mul` may participate; `k + 1` is written as `Nat.succ(k)`
to preserve constructor form. This ensures that unification is decidable and errors are explainable.

### 4.5 Universes

`Type` remains the only visible universe name:

- Internally, `Type_0 : Type_1 : Type_2 : ...`, cumulative (`Type_i ⊆ Type_j`, `i ≤ j`);
- Source-level `Type` expands to a fresh level variable (universe metavariable); `Type: Type` is
  rejected at the same level;
- At source level, only `Type` is written; the level is inferred/generalized by elaboration;
- The levels of Π/Σ/inductive families are upper bounds of the parameter and field levels;
  predicative;
- When level constraints cannot be solved, report “universe inconsistency” + a minimal
  counterexample; `Type: Type` is rejected at the same level.

```yaoxiang
Point: Type = { x: Float, y: Float }   # Point : Type_0
List: (T: Type) -> Type = { ... }      # List : Type_0 -> Type_0
```

### 4.6 Propositions and proof terms

- A proposition = a type; a proof = a term of that type; this is RFC-027's existing mental model,
  which 011c implements in the kernel.
- The following connectives are provided by the prelude, while the keyword set remains unchanged:

```yaoxiang
# Void/Never are respectively the carriers of True/False (the “Never and Void” section of RFC-011)
And: (P: Type, Q: Type) -> Type = { pair: (P, Q) -> Self }
Or: (P: Type, Q: Type) -> Type = { inl: (P) -> Self, inr: (Q) -> Self }
Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }
```

`And`/`Or`/`Exists`/`ExistsI` are prelude types; user-defined Proof inductive families are
registered within Q3's v1 scope.

- The usage readings of `And`/`Or`/`Exists` are instantiated from arguments according to the **space
  template** registered by the declaration (§5.1): `And`/`Or` are registered as the “join of the
  argument spaces”; when `P` and `Q` are both Proof, they are Proof; when either is Data, `And` is a
  data product and `Or` is a data sum; `Exists` is registered as Proof (the witness field is
  erased).
- **Two formulations of existence propositions (division of labor)**:

  ```yaoxiang
  # Hidden witness: proofs only; rec may eliminate only into Proof
  Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }

  # Witness in index position: the constructor field is only p : P(w) (P(w) is Proof) ⇒ singleton-elimination criterion passes ⇒ rec may eliminate largely into Type
  ExistsI: (T: Type, P: (T) -> Type, w: T) -> Type = { mk: (p: P(w)) -> Self }
  ```

  - `Exists`: the witness is hidden in a field and erased; the index cannot recover the witness, so
    `rec` may eliminate only into `Proof` (the singleton-elimination criterion in §5.7); this is
    suitable when only a proof is needed and a type will never be extracted.
  - `ExistsI`: the witness is moved into index position; when `P(w)` is Proof, all fields of `mk`
    are in Proof space, the family satisfies the singleton-elimination criterion, and `rec` may
    eliminate largely into `Type`; this is suitable when a type must be computed from an existence
    proposition (type-level existence, existence of lengths/dimensions).
  - The cost: the witness must be written into the type and signature, and specifications must state
    it explicitly; in exchange, proof irrelevance and large elimination coexist.

- `Eq` is an inductive family in Proof space; `refl` is its sole constructor; `J` is provided by a
  recursor (§5.3).
- `Assert`/`IsTrue` retain the semantics of RFC-011 §4.3: `true → Void`, `false → Never`; they are
  in Proof space; when a Boolean condition is unknown at runtime, RFC-027 §11 applies: no runtime
  check is inserted automatically, and failure to prove the condition is a compile-time error.
- `Void`/`Never` are degenerate types: `Never` has no constructors and permits elimination into any
  space (ex falso); `Void` has exactly one constructor with no fields and likewise permits
  elimination into any space. Both satisfy the elimination restriction in §5.7. The subtype reading
  `Never <: T` (RFC-011) is borne by this elimination rule in the core and is synchronized on the
  SPEC side.
- **Propositions and data share `Type_i` (adjudicated)**: there is only one universe, and `space` is
  a usage reading; erasure and elimination restrictions rely on `space` (Proof/TypeLevel) and the
  discipline in §5.7. The `Prop` wording in design-outline items A-08, §10.2a, §10.2b, and §13.1 is
  changed to `space` in the same submission.

### 4.7 Specification surface: the three rules remain

The specification surface still consists of only three rules + two conventions (design-outline
§5.1a):

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function returning a proposition type;
3. Precondition = parameter types; postcondition = return type.

The keyword set of the specification surface is the same as 011/010/027
(`theorem`/`requires`/`ensures`/`invariant`/`by`/`Prop` are all absent). The compile-time singleton
semantics of `n: N` is preserved: when `N` is a compile-time value, `n: N` remains a singleton type
(the pinning mandated by RFC-011 §4.1); when `N` is a runtime value, write an ordinary dependent
type (`(n: Nat) -> ...`) or `n: Nat` + an equality proposition; singleton types remain restricted to
compile time. This boundary is a v1 compatibility commitment; runtime singletons are the open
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
a proof function; the relation between the implementation and the reference implementation is
defined by 027c. 011c guarantees only that the type can be expressed and that the proof term can be
checked.

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    total_eq: Eq(total(cart), total_ref(cart)),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = ...
```

**Data structure (`Vec/append`)**: types are specifications—the return type of `append` carries
`add(n, m)`; preservation of length is borne by a proof term (structural induction on `n`, using the
recursor's induction hypothesis), and the kernel checks that proof term.

```yaoxiang
append: (T: Type, n: Nat, m: Nat) ->
    ((xs: Vec(T, n), ys: Vec(T, m)) -> Vec(T, add(n, m))) = ...
```

`add`/`mul` are provided by the prelude (`add: (Nat, Nat) -> Nat`, structurally recursive,
transparent), and their reductions participate in index unification (§5.3).

**Physics (projectile horizontal momentum)**: the state record carries refinement fields; the
postcondition of `step` is a momentum-conservation proposition; numerical/unit libraries are in P7,
while 011c provides only dependent types and proof terms.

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

| Existing form                                                                                                                             | After 011c                                                                                                                                                                    |
| ----------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Point: Type = { x: Float, y: Float }`                                                                                                    | Preserved (record)                                                                                                                                                            |
| `Option: (T: Type) -> Type = { some: (T) -> Self, none: () -> Self }`                                                                     | Preserved (variant; returning `Self` is a special case)                                                                                                                       |
| `Array(T, N)`, `Matrix(T, Rows, Cols)`                                                                                                    | Preserved (compile-time value dependency is a special case)                                                                                                                   |
| `factorial: (N: Int) -> (k: N) -> Int`                                                                                                    | Preserved (`n: N` compile-time singleton; q=0)                                                                                                                                |
| `f: (N: Int) -> (n: N) -> Int = (n) => n + N`                                                                                             | v1 still requires `N` to be known at compile time (`n: N` is a singleton); runtime dependency is written as `(n: Nat) -> ...` (Q4)                                            |
| `replicate: (T: Type, n: Nat, x: T) -> Vec(T, n)`                                                                                         | New capability: `n` is used at runtime and appears in a type position, q=1/ω (class-D relaxation)                                                                             |
| `Vec: (T: Type, n: Nat) -> Type = { ... }`                                                                                                | New capability: constructors return different indices; the old syntax is preserved                                                                                            |
| `map2(Int, Int)(numbers, f)`, `List(Int)()`                                                                                               | Preserved (explicit type arguments = explicit Π application, RFC-011 §1.4)                                                                                                    |
| Existing declarations where “a field's return type contains an unbound free variable” or “returns a family application other than `Self`” | Classification may change from record/rejection to inductive family/acceptance; matches are registered as class D and baselines are regenerated in the same submission (§8.3) |

### 4.10 Home of existing type features: GATs, conditional types, type families, and Σ

The current specification (`reference/language-spec/type-system.md`) already specifies GATs (§6.2),
conditional types (§8.1), type families (§8.2), and dependent-record Σ (§8.3). This section maps
each of the four to 011c's core representation and gives its implementation/acceptance destination;
no feature remains in the state “present in the specification but without a destination in the
core.”

| Feature               | Core representation in 011c                                                                                                                                                                                  | Existing implementation evidence                                                                                                                                                                                       | Destination and acceptance                                                                                                                                                                                                                                                     |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Type family           | A definition or inductive family returning `Type` (§4.4): `Name: (params) -> Type = body` is a definition whose body is a type expression; recursion is constrained by the kernel's termination check        | `DependentTypeEnv`/`TypeFamily` cover the restricted subset used by `Assert`/evidence; core A-02/A-07 provide general definitions and inductive families                                                               | B: retain the existing subset; full type-level matching/normalization is accepted in the P4 specification slice; no new keywords are added                                                                                                                                     |
| Conditional type `If` | A type family over `Bool`: `If(C, T, E) = Bool.rec (\lambda_. Type) T E C`; `Bool` is Data and may eliminate largely into `Type`                                                                             | The source-level form in specification §8.1, `match C { true => T, false => E }`, is not currently evaluated in type position by the parser/elaborator                                                                 | B: define `If` as a derived type family (a prelude definition, not a built-in type); elaboration of source-level type-position `match` is accepted in P4; until then, the specification example is read in the target form                                                     |
| GAT                   | **Type-level fields** of a dependent-record Σ: a record field has space `TypeLevel`, and later fields may refer to it (§4.3); a parameterized associated type is such a field whose type is `\Pi ... . Type` | Existing interface associated types use the interface type parameters of RFC-011a/b (implemented); parameterized GATs have no surface implementation, and the record model currently classifies only Data/Proof fields | B: extend the record model with `TypeLevel` fields and references from later fields; accept with the `Container` example in P4. Portions that cannot be absorbed (field-projection/instantiation rules) are explicitly deferred and are not written back into the body of 011c |
| Σ                     | The core record `RecordType` (§4.3): later fields may depend on earlier fields; Proof fields are erased under §5.7                                                                                           | `record_model`/`EvidenceSlot`/`FieldPath` already cover non-generic/generic evidence fields and type-level `b.w` reads; complete dependent data fields and TypeLevel fields have not landed                            | B/P2: retain existing evidence semantics; construction/projection of complete Σ fields proceed through P2 (kernel wiring) and P3 (path states); the example slice is in P4                                                                                                     |

**Conclusion**:

1. All four features have core representations and require no new keywords: type
   families/conditional types are definitions returning `Type`, GATs are TypeLevel fields of Σ, and
   Σ is a record;
2. The gap between implementation status and specification status is explicitly registered as phased
   work (B/P2/P3/P4), so no feature is left as “promised by the specification but with no
   implementation destination”;
3. Until the corresponding phases land, the examples in specification §6.2/§8.1/§8.2 are read in
   their **target form** and do not constitute an implementation promise; 011c introduces no new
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

A propositional assumption is simply a variable of Proof type; Γ has only one form of binding
(variable binding), and assumptions are the Proof-typed subset. This eliminates the channel through
which RFC-027 §4.2's `ProofStep.context` fabricated assumptions: a proof term may refer only to
variables in Γ, so `Assumption` is a variable reference.

**Two readings of Γ**: In 027 §3.3/§12, Γ is the “set of path-condition assumptions at the current
program point”; in 011c, Γ is the “type-checking context.” At each program point, elaboration
materializes the former into Proof variable bindings (`h : P`) of the latter, and the kernel accepts
only variable references from Γ (§5.8).

**Judgments**:

| Judgment         | Meaning                                       |
| ---------------- | --------------------------------------------- |
| `Γ ⊢ t : T`      | The type of t is T                            |
| `Γ ⊢ T : Type_i` | T is in universe level i                      |
| `Γ ⊢ T : σ`      | The usage reading of T (Data/Proof/TypeLevel) |
| `Γ ⊢ t ≡ u : T`  | Definitional equality                         |
| `Γ ⊢ D ok`       | The inductive-family declaration is valid     |

**`space` judgments** (usage readings, three kinds):

- `Data`: runtime data (`Nat`, `Int`, `Float`, `Array`, `Vec`, `Sigma`, ordinary runtime records);
- `Proof`: proofs/proposition values (`Never`, `Void`, `Assert`, `Eq`, `Le`, `Exists`, `ExistsI`,
  `Acc`, as well as `And`/`Or` whose arguments are all Proof); proof irrelevance applies (§5.4);
- `TypeLevel`: types and type constructors (`Type` itself, functions such as `Vec` that return
  `Type`, type-level records/terms); erased wholesale; proof irrelevance applies only to `Proof`;
- The `space` of `Π (x:A).B` = the `space` of `B` (`TypeLevel` when `B = Type`);
- The `space` of a family application `F(args)` = the result of instantiating the **space template**
  registered for `F` with the arguments. There are two kinds of template: **constant** (`Vec` is
  registered as Data, `Eq` as Proof) and **parameterized** (`And`/`Or` are registered as the “join
  of the argument spaces”: `Proof ⊔ Proof = Proof`, `Proof ⊔ TypeLevel = TypeLevel`,
  `TypeLevel ⊔ TypeLevel = TypeLevel`, and any Data makes the result Data). `F` itself is
  `TypeLevel`. `space` describes the usage of the **inhabitants**: the inhabitants of `Vec` are
  types (TypeLevel), those of `Vec(T,n)` are data (Data), and those of `Eq(T,a,b)` are proofs
  (Proof);
- The `space` of a record: any Data field ⇒ Data; no Data but a TypeLevel field ⇒ TypeLevel; all
  Proof ⇒ Proof; Proof records carrying a data witness, such as `Exists`, are registered by the
  prelude/proof library (registration takes precedence over the structural default, §5.11);
- The `space` of an inductive family: determined by the declaration (prelude/proof library); Data by
  default; Proof registration must pass the kernel's elimination check (the singleton-elimination
  criterion in §5.7);
- **Unknown space** (type variables, uninstantiated generic parameters): `Unknown` is used as a
  placeholder during elaboration; all space variables must be solved by the end of elaboration, and
  an unsolved variable reports “cannot determine space.” The kernel accepts only
  `Data`/`Proof`/`TypeLevel`; `Unknown` never enters the kernel;
- `space` is a reading used by the kernel/erasure pass; source-level type positions contain only
  types. The implementation currently uses the binary `SortSpace = {Data, Proof}`
  (`src/frontend/core/types/eval/dependent_types.rs`); the three-valued model and template
  registration points are migrated during the implementation rounds under §5.10, with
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
Π/records/inductive families are upper bounds of the parameter and field levels (`Type_max`).

**Records/Σ**:

```text
Γ ⊢ A_0 : Type_i    Γ, f_0:A_0 ⊢ A_1 : Type_j    ...
──────────────────────────────────────────────────
Γ ⊢ { f_0: A_0, f_1: A_1, ... } : Type_max(...)
```

- Field types form a **telescope**: `A_k` may refer to `f_0..f_{k-1}`;
- Constructor arguments follow the data-field order; proof fields and type-level fields are absent
  from source-level constructor arguments (the rule from RFC-027 §14.2 is preserved);
- Projection `p.f_k : A_k[p.f_0..p.f_{k-1}]`;
- η (record): optional; v1 supports η only for single-field records/Σ, while η for multi-field
  records is deferred (§5.4);
- A record may be Data, Proof, or TypeLevel; all fields of a Proof record are erased, and its
  elimination target is restricted to Proof/TypeLevel; TypeLevel records are erased wholesale; proof
  irrelevance applies only to Proof.

**Σ elimination restriction**: `Sigma` is Data and may be projected; `Exists` is Proof, and its
witness may be eliminated only within Proof space (it may be bound, but projecting it as data is
rejected). Both have the same payload shape but different usage readings, distinguished by the space
template registered for the declaration.

### 5.3 Inductive families

**Declaration**:

```text
D : (p_0 : P_0) -> ... -> (p_n : P_n) -> Type
D = { c_0 : (a_0_0 : A_0_0) -> ... -> D(indices_0),
      c_1 : ... }
```

- All head parameters `p_i` are treated as **indices** (a uniform index is what is usually called a
  parameter); authors need not distinguish parameters from indices; the cost is that the motive must
  abstract over all head parameters (see “Recursors”). The recursor instantiates uniform parameters
  as parameters (see the uniform-parameter item under “Recursors”);
- Every field `c_j` is a constructor: its return type is an application of `D` at some index
  expression; the index expression may refer to head parameters, constructor free variables, and
  constructor arguments;
- Free variables not bound in constructor fields (such as `k`) are implicitly universally
  quantified; they are inferred uniformly when the constructor is applied;
- A non-constructor field (a return type that is not an application of `D`) ⇒ the entire declaration
  is a record (all-or-nothing, preserving RFC-010's decision);
- Constructor names are type-qualified (`Vec(Int,3).cons`), preserving RFC-010's type-qualified
  form;
- Proof fields and type-level fields of constructors are absent from source-level constructor
  arguments (as with records, §5.2).

**Validity** (`Γ ⊢ D ok`):

1. **Universe**: the level of each field type is ≤ the level of D; the level of D is the upper bound
   of the levels of the head/constructor arguments;
2. **Strict positivity**: `D` must not occur in a **negative position** in the type of a constructor
   argument; the v1 acceptance surface is: a direct construction of `D(...)` as an argument type, or
   occurrence in a strictly positive container (the codomain of a Π or a strictly positive field of
   a record/inductive family); `D` must not occur in its own index expressions; nested/higher-order
   occurrences are deferred (conservatively rejected, a completeness cost);
3. **Constructor return**: the return type must be an application of `D`; free variables in an index
   expression must be head parameters, constructor arguments, or constructor free index variables
   (`k` in `Fin.fzero` belongs to the last category);
4. **Distinguishability**: constructors are distinguished by name/ordinal; index unification is
   limited to first-order constructor form (`0`, `Nat.succ(k)`, variables, reducible `add`/`mul`).

**Recursors**: Each inductive family generates `D.rec`. Given constructor
`c_j : (a_0 : A_0) -> ... -> (a_m : A_m) -> D(idx_j)`, where `R_j = { k | A_k = D(args_k) }` is the
set of recursive-field indices:

```text
D.rec : (motive : (i_0 : I_0) -> ... -> (i_n : I_n) -> D(i_0..i_n) -> Type)
      -> (case_c0 : (a_0 : A_0) -> ... -> (a_m : A_m)
                    -> (ih_k : motive(args_k) a_k)_{k ∈ R_0}
                    -> motive(idx_0[a/x]) (c_0 a_0..a_m))
      -> ...
      -> (d : D(i_0..i_n)) -> motive(i_0..i_n) d
```

- **The arguments of a case = the constructor arguments + one induction hypothesis for each
  recursive field** (`ih_k`); proofs such as preservation of length by `append` rely on `ih_k` to
  perform induction on `n`; without it, induction on `n` is impossible;
- **Uniform-parameter instantiation**: If each constructor's p-th result index is exactly its p-th
  binding, then head parameter p is uniquely determined by the index of the eliminated term; the
  recursor first instantiates these bindings from that index, then abstracts over the remaining
  indices and the eliminated value. Without this step, the `nil` branch of `Vec.append` would have
  to use `ys : Vec(T,m)` as `Vec(T′,m)`, and the dependent-parameter proof could not pass the
  kernel;
- **ι**:
  `D.rec motive case_0.. (c_j a_0..a_m) ≡ case_j a_0..a_m (D.rec motive case_0.. a_k)_{k ∈ R_j}`—the
  induction-hypothesis positions are filled by recursive calls;
- **Result level of the motive**: `Type_k` is arbitrary (predicative MLTT permits large elimination
  from small inductive families); the level of `D` is the upper bound of the levels of the head and
  constructor arguments (§4.5); unsolvable level constraints report “universe inconsistency”;
- **Elimination target**: When `D` is Data, the motive result may be any space; when `D` is Proof or
  TypeLevel, the motive result is restricted to Proof or TypeLevel; when `D` is Proof, **large
  elimination (motive result `Type`) is permitted only for families satisfying the
  singleton-elimination criterion** (§5.7);
- Both `Never` (zero constructors) and `Void` (one constructor with no fields) satisfy the
  singleton-elimination criterion and permit elimination into any space;
- Coverage checking is performed by elaboration; the kernel checks only the type of the recursor
  term. The coverage checker is outside the TCB: if it misses a case, the generated recursor term
  lacks an argument or has the wrong type, and the kernel rejects it (§5.11).

**Pattern matching**: Source-level `match` is compiled by elaboration into a recursor; index
refinement (`n = Nat.succ(k)`) is produced by unification; impossible cases (such as `cons` for
`Vec(T,0)`) are generated through index disjointness/`Never` elimination, so the source level needs
no `absurd`/`impossible` keyword.

**Examples of inductive families** (type-checking points):

- `Vec(T,3).cons(h, t)`: result index `Nat.succ(k)=3` ⇒ `k=2`; `t: Vec(T,2)`; constructor arguments
  `head:T, tail:Vec(T,2)`; accepted.
- `Vec(T,0).cons(h, t)`: `Nat.succ(k)=0` has no solution ⇒ the constructor is unavailable; report
  “index inconsistency” + the two indices.
- `head(v: Vec(T, Nat.succ(n)))`: the index `0` of `nil` is disjoint from `Nat.succ(n)` ⇒
  impossible; `cons` is available; only the cons case is generated for the motive.
- `refl` of `Eq`: `Eq(T,a,a)`; it can be constructed for `Eq(T,a,b)` only when `b=a`; the motive of
  `J` reduces in the `refl` case to `motive(a, refl)`.
- The `rec` for `Exists`/`Or`/`Le` may eliminate only into Proof: when the motive result is `Type`,
  the kernel rejects it under the singleton-elimination criterion (the witness of `Exists` is a
  field, while `Or`/`Le` have two constructors, §5.7);
- When P/Q are Proof, all fields of `And(P,Q)` are in Proof space, there is a single constructor
  `pair`, and the singleton-elimination criterion permits large elimination; when P/Q are Data,
  `And` is a Data family and the criterion does not apply.

### 5.4 Definitional equality

```text
t ≡ u  ::=  α | β | δ | ι | η | proof-irrelevance
```

- **β**: λ application;
- **δ**: unfolding of **total/transparent** definitions; partial/opaque definitions remain opaque
  (§5.5);
- **ι**: computation of a recursor on a constructor;
- **η**: function extensionality; optional for Σ/single-field records; η for multi-field records is
  deferred;
- **proof irrelevance** (adjudicated, Q2): if `Γ ⊢ T : Proof`, any two terms of that type are
  definitionally equal; `TypeLevel` is excluded (`Nat` and `Bool` remain distinguishable as type
  values). This is the basis for erasure and commutation of record proof fields; the guard is the
  `space` reading;
- **Proof irrelevance and large elimination are complementary**: proof irrelevance makes inhabitants
  of Proof types indistinguishable; large elimination of a Proof family (motive result `Type`)
  additionally requires the **singleton-elimination criterion** (§5.7). Under proof irrelevance,
  `Or` is semantically singleton, but it has two constructors, so the criterion rejects large
  elimination; the witness of `Exists` is a field and cannot be recovered from the index, so the
  criterion rejects it; when P/Q are Proof, all fields of `And(P,Q)` are in Proof space, so the
  criterion permits it. Without this rule, the two `pack` terms of `Exists(Nat, P)` being
  definitionally equal would imply `Bool ≡ Nat`;
- **K** (uniqueness/reflection elimination for `Eq`) follows the registered-axiom route (Q11).

**Normalization**:

- The kernel uses NBE/WHNF + lazy δ; fuel is used only defensively;
- Strong normalization of transparent fragments is expected to follow the standard MLTT/CoC results,
  provided this document's rule set (proof irrelevance + singleton-elimination criterion +
  cumulative universes + inductive-family ι) remains self-consistent; this property is deferred to
  subsequent formalization and auditing;
- Exhausted fuel causes type checking to fail/`Unproven`;
- Partial definitions remain opaque; their equalities may be used only through axioms/contracts
  (§5.5).

### 5.5 Termination and partiality

**The core accepts only structural recursion**:

- The recursor `D.rec` is the sole recursive construct; it descends into constructors;
- `fix` occurs only on the program side and is opaque to the kernel; the core syntax for proof/type
  contains only recursors;
- The termination checker therefore remains outside the TCB: if elaboration passes non-structural
  recursion off as a recursor, the generated term has the wrong type (the case signature does not
  match the motive instance), and the kernel rejects it; elaboration's termination heuristic
  determines only **which source programs are accepted**, while kernel reliability is guaranteed by
  “accept only recursors + kernel positivity checking” (§5.11).

**Source-level total functions**:

- Structural recursion, descending `match`, and explicit measures (RFC-027a) are attempted by
  elaboration for compilation into recursors;
- Successful compilation ⇒ total/transparent and expandable by the kernel;
- Failed compilation ⇒ the definition is partial/opaque; the kernel keeps it opaque, and
  specifications may use it only through contracts/axioms;
- This is a **conservative** acceptance criterion: rejecting a legal total function is a
  completeness problem.

**Partiality**:

- General recursion remains on the program side; the proof/type core accepts only structural
  recursion;
- The equations of a `partial` definition remain opaque; to use it in a proof, it must be registered
  as an axiom/contract (a trust surface, §5.11);
- **An opaque constant is an axiom**: partial/opaque definitions are unproved axioms in the kernel's
  view; when entering the `signature`, they must register an id, proposition, and hash, and use the
  same audit path as user axioms; an unregistered opaque constant cannot be referenced in a proof
  term, and the kernel reports “unregistered constant”;
- The semantics/resources of runtime `fix` are the responsibility of RFC-039's execution layer.

**Mutual recursion/well-founded recursion**: v1 supports only structural recursion + single-family
recursors; mutual-recursion SCCs, `Acc` well-founded recursion, and measure composition are deferred
(Q7).

### 5.6 Elaboration

**Bidirectional checking**: `check(Γ, t, T)` / `infer(Γ, t)`; metavariables, unification, and the
occurs check; type parameters are inserted implicitly, explicit type arguments are explicit Π
applications, and ordinary value parameters are explicit.

**Universes**:

- `Type` expands to a fresh level metavariable; level constraints (`i ≤ j`) are collected, solved,
  and generalized;
- If unsolvable ⇒ “universe inconsistency” + the minimal cycle; `Type: Type` is rejected at the same
  level;
- Level syntax remains implicit (Q1); when needed, internal attributes/library annotations are used,
  while the source level remains clean.

**Index unification**:

- First-order and constructor-form; `Nat.succ`/`0`/variables/reducible `add`/`mul`;
- The unification scope is limited to constructor form; `k + 1` is written as `Nat.succ(k)`;
- If undecidable/ambiguous ⇒ report “cannot infer index” + expected/actual + a suggestion to write
  the constructor form explicitly;
- Index-unification failure becomes a type error (the E1002 family); `Unproven` is used only for
  failed proof obligations.

**The core representation of integers is undecided** (Q13). The current prototype's natural numbers
are unary (`Nat.succ` constructors; see `src/middle/dep_core/`), and the cost of reduction and defeq
grows linearly with the value; indices in the `Int64` range cannot be represented this way.
Restricting index unification to first-order constructor form avoids depending on arithmetic
decision procedures; the core representation of integer literals, `Int(w)` indices, and their
operations (binary natural numbers / kernel literals + big-integer implementation / machine
integers + bit vectors) requires a separate adjudication, and arithmetic decision procedures do not
enter the core (D2 boundary in §9.8 of the verification-core design outline).

**Implicit parameters**:

- Type parameters (kind `Type`) are implicit;
- Constructor free index variables are implicit;
- Ordinary function value parameters are explicit by default; the old q=0 “call-site evidence” is
  replaced by the kernel's proof obligations (the q amendment in this section);
- On inference failure, report “cannot infer implicit parameter” + candidates + an explicit
  spelling;

**Amendment to q** (relative to RFC-011 §4.1):

- q is an **erasure/ownership reading**: `q=0` means the binding is erased from the runtime layout;
  `q=1/ω` means it is retained (Move/Dup are specified in RFC-009);
- q is determined by use analysis/the erasure pass; the condition for `q=0` is that neither runtime
  computation nor layout requires the value; otherwise `q=1/ω` is used;
- The old strength declaration “type-position reference ⇒ q=0” is **retired**; a type-position
  reference only indicates type dependency;
- The old “four sources of call-site evidence” obligation for q=0 **type checking** is retired; the
  proof obligations for `Assert`/propositions are handled by the kernel's compile-time decisions
  under RFC-027 §11;
- The singleton/pinning rules for `n: N` are independent of q: it is a singleton type and is still
  checked under RFC-011 §4.1; the scope of this retirement is limited to “an ordinary value
  parameter was forced to q=0 because of a type-position reference + four sources of evidence”;
- **Registration point and cross-module propagation**: the registration point for q moves from the
  strength declaration in the signature (currently `ast::Param.quantity`) to the result of
  erasure/use analysis; exported function signatures must carry the q of every parameter, because
  otherwise the caller's argument view cannot be derived from the implementation-head binding view
  (RFC-011 §4.1);
- **Pending adjudication (Q14)**: q is determined by use analysis, while exported signatures must
  carry q—if an implementation changes from “using a parameter only in a type position” to “using it
  at runtime as well,” the exported signature and runtime layout change, and callers must be
  recompiled. The alternative is to declare q in the signature and use analysis only to verify it
  (reporting an error on a mismatch); the trade-off is discussed in Q14;
- **Derived views and diagnostic codes**: the “call-site argument view / implementation-head binding
  view” in RFC-011 §4.1 and the counting rules for E1011 and E1112 now take the erased q as input;
- **Wiring for RFC-009**: the sentence “q=0 is driven by the strength declaration in RFC-011 §4.1”
  is amended in the same submission (§8.2, §10.3);
- Existing accepted programs remain valid: they already use q=0 values only in type positions or
  have compile-time evidence; the new rule turns “type-position reference plus runtime use” from an
  error into legal code (class-D relaxation).

**Boundary of `n: N`**:

- When `N` is a compile-time value, `n: N` remains a singleton type (pinned); the value may exist at
  runtime and be erasable/constant-folded;
- When `N` is a runtime value, v1 keeps `n: N` restricted to compile time: report an error and
  suggest `(n: Nat)` + an equality proposition; runtime singletons are Q4;
- This boundary preserves the compatibility surface of the issue #529 adjudication, while ordinary
  dependent types remain available as usual.

**Errors**: §5.12.

### 5.7 Erasure and runtime representation

**Objects erased**:

| Object                                     | Compile time           | Runtime                                                             |
| ------------------------------------------ | ---------------------- | ------------------------------------------------------------------- |
| Types/universes/indices                    | Checking/normalization | Erased                                                              |
| Proof terms (space=Proof)                  | Kernel checking        | Completely erased                                                   |
| Type-level terms (space=TypeLevel)         | Checking/normalization | Completely erased (proof irrelevance applies only to Proof)         |
| Proof fields (records/constructors)        | Proposition/evidence   | Erased; source-level constructor arguments contain only data fields |
| `q=0` bindings                             | Type/evidence          | Erased                                                              |
| Data fields/data constructors              | Type/layout            | Retained                                                            |
| Dependent data fields (`snd: B(fst)` in Σ) | Type dependency        | Witness/data retained as needed                                     |

**Discipline**:

- **Elimination matrix**: `Data` may eliminate into any space (data may be used in proofs);
  `TypeLevel` may eliminate into `TypeLevel` or `Proof`; `Proof` may eliminate into `Proof`, while
  large elimination into `TypeLevel` is constrained by the singleton-elimination criterion below;
  elimination of `Proof`/`TypeLevel` must not produce `Data` (except `Never` and `Void`);
- **Singleton-elimination criterion (large elimination from Proof families)**: When `D` is in Proof
  space, a recursor whose motive result is `Type` is available only if `D` satisfies the following
  conditions—**at most one constructor, and every non-Proof field can be recovered from the index
  (elimination introduces no new information)**. Satisfying examples: `Eq` (the sole constructor
  `refl` has no fields), `Void`, `Never`, `Acc` (the constructor field is a function returning
  `Acc`, and `x` is an index), as well as `And` when P/Q are Proof (the sole constructor `pair` has
  only Proof-space fields) and `ExistsI` (the witness is in index position, and the constructor
  field `p` is in Proof space); non-satisfying examples: `Exists` (the witness is a field and cannot
  be recovered from the index), `Or` (two constructors), and `Le` (two constructors); they may
  eliminate only into `Proof`;
- **Why this must be tightened**: Proof irrelevance makes any two `pack` terms of `Exists(Nat, P)`
  definitionally equal. If large elimination into `Type` were also allowed, then
  `F (pack 0 _) ≡ F (pack 1 _)` would yield `Bool ≡ Nat` (§5.4). Downgrading proof irrelevance to a
  propositional axiom does not close the hole: `cong F` yields `Eq(Type, Bool, Nat)`, while
  `Bool = Nat` is refutable in MLTT (take the inverse function `e⁻¹ : Nat -> Bool`; the three terms
  `0`/`succ 0`/`succ (succ 0)` fall into two values, so the pigeonhole principle gives `i ≠ j`, yet
  `e⁻¹ i = e⁻¹ j`, and the injectivity of `e` then gives `i = j`). Lean 4 and Coq similarly permit
  large elimination from `Prop` only when the singleton-elimination criterion holds;
- **The precise form of the criterion and `Acc`**: The criterion is “elimination introduces no new
  information.” The standard `Acc` constructor is `acc : (∀ y, r y x -> Acc r y) -> Acc r x`; `x` is
  an index, and the constructor field is a function returning `Acc` (Proof), so elimination
  introduces no new data information, and large elimination of `Acc.rec` is safe (Lean 4 uses it to
  support well-founded recursion). The `w` of `Exists` is a field and cannot be recovered from the
  index, so elimination would extract data from an irrelevant proof. `Or`/`Le` are semantically
  singleton under proof irrelevance, but they have two constructors, so the singleton-elimination
  criterion rejects them; the criterion examines constructor shape and index recoverability. v1
  supports only structural recursion (Q7), but the criterion is written in its precise form to leave
  room for well-founded recursion in Q7;
- **Fields of records/constructors**: Proof fields and type-level fields are erased field by field
  according to `space`; proof fields in Data records are absent from the runtime layout (preserved
  from RFC-027 §14.6);
- **Singletons/indices**: The runtime representation of `Vec` is a tagged list, with the length
  index erased; if the `n` of `Array(T,n)` is used for layout, it takes `q=1/ω`; if used only in the
  type, it is erased;
- **Singletons/`n: N`**: v1 retains the existing representation for compile-time singleton types
  (the value is a literal/constant);
- **Code generation**: core → erased IR; constructor tag + data fields; index refinement in `match`
  is completed at compile time, and the runtime dispatches only on the tag; proof arguments are
  erased at call sites;
- **Trust boundary**: The erasure pass is a trust surface of code generation; an erasure error
  manifests as incorrect runtime behavior and does not affect the kernel's logical conclusions;
  erasure correctness relies on testing and auditing.

### 5.8 Interface with the RFC-027 kernel, certificates, and SMT

**Kernel entry point**:

```text
Kernel::check(Γ, term, type, signature) -> Result<(), CheckError>
```

- `Γ` is the real type context; assumptions are variables; Γ comes only from the real type context
  (path conditions are materialized by elaboration into Proof variables in Γ, §5.1); `Assumption` is
  a variable reference;
- `signature` supplies axioms/external lemmas/rules/libraries; axioms and opaque constants must be
  registered, hashed, and auditable (§5.5);
- `check` is a pure function that performs only rule checking; exhausted fuel causes
  failure/`Unproven`;
- Design-outline §4.9 initially used `Kernel::check(signature, proof_term, proposition, Γ)`; that
  section states that the parameter order follows RFC-011c, so this document uses
  `(Γ, term, type, signature)`.

**Relationship to `Certificate`**:

- Internal proofs use proof terms; `Certificate`/`ProofStep` are retained for external lemma/axiom
  libraries (SMT adapters and lemmas produced by tactics);
- An external lemma is a `lemma(id)` constant; its proposition is in the `signature`; its evidence
  is either a core proof term (checked recursively) or an external certificate (replayed under
  registered rules);
- The sole exit for `Proved` is successful `check`; the three-valued `CheckVerdict` remains in the
  orchestration layer (the implementation-side `ProofResult = Result<(), ProofFailure>` is binary;
  the risk of coexistence is unified by an RFC-027 amendment, as registered in §9.2 of the design
  outline);
- `unsat` supplies only candidates; a `sat` model must be converted into a kernel-decidable
  counterexample/certificate before it becomes `Disproved` (preserved from RFC-027 §8);
- SMT adapters produce proof terms/lemmas/certificates; `unsat` for an unregistered theory must not
  enter `Proved` (preserved from RFC-027 §8.3).

**Amendments to existing RFCs** (the authoritative table of clause correspondences; §10.3 lists only
rules newly added or removed by this document):

| Clause                              | Current state                                                                                            | 011c                                                                                                                                                                                                                                              |
| ----------------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check`                  | Three arguments + certificate steps                                                                      | Four arguments `(Γ, term, type, signature)`; proof terms are primary, while certificates are used for external lemmas; this is the same set of arguments as in design-outline §4.9                                                                |
| §4.1 `SortSpace`                    | Per-family `space` in the signature                                                                      | `space` becomes a type judgment + a declaration-registered space template; records/Π are computed structurally, and inductive families are instantiated from templates; the value domain expands from binary to three-valued (adding `TypeLevel`) |
| §4.2 `ProofStep.context`            | The certificate carries Γ                                                                                | Removed; assumptions may come only from the real Γ, and path conditions are materialized by elaboration into Proof variables in Γ                                                                                                                 |
| §4.3 Proof function                 | `ExplicitProof(AstNodeId)`                                                                               | Proof term; checked directly by the kernel                                                                                                                                                                                                        |
| §13 Erasure                         | Certificate erasure + witness erasure                                                                    | The same discipline, extended to type/index/Proof elimination restrictions (including the singleton-elimination criterion)                                                                                                                        |
| §14 Σ                               | Restricted Σ of evidence fields                                                                          | Complete dependent records; data/proof fields are erased according to space                                                                                                                                                                       |
| RFC-010 Variant decision            | All fields return `Self`                                                                                 | Generalized to “return any instance of the family”; `Self` is a special case                                                                                                                                                                      |
| RFC-010 Inference discipline        | Types are self-contained, no new inference rules are added, and expected positions flow in one direction | Adds first-order index unification; expected types/argument types may infer index variables backward; the self-contained typing of type-qualified constructors is preserved (§4.4)                                                                |
| RFC-010 Bare constructor names      | Type-qualified, with no bare names                                                                       | The type-qualified form is preserved                                                                                                                                                                                                              |
| RFC-011 §4.1 q                      | Type-position reference ⇒ q=0 + four sources of call-site evidence                                       | q becomes an erasure/ownership reading; evidence obligations are borne by the kernel; the `n: N` pinning rule is preserved                                                                                                                        |
| RFC-011 §4.1 Derived views          | Two views + E1011/E1112 counted by q                                                                     | Now use the erased q as input (§5.6)                                                                                                                                                                                                              |
| RFC-011 §1.4 Explicit instantiation | Explicit type arguments                                                                                  | Preserved: explicit type arguments = explicit Π application                                                                                                                                                                                       |
| RFC-009 §Quantifier wiring          | q=0 is driven by the strength declaration in RFC-011 §4.1                                                | Now driven by erasure/use analysis (§5.6)                                                                                                                                                                                                         |
| RFC-039 Stage contract              | Exhaustive enumeration of 12 stages                                                                      | Adds candidate stages `CoreElaboration`/`CoreCheck`; equivalence criteria take the union of C1–C6 from 03                                                                                                                                         |
| issue #529 adjudication             | Type positions accept only compile-time values                                                           | Overturned (ordinary bindings and type families); compile-time semantics of `n: N` are preserved                                                                                                                                                  |

### 5.9 Interface with 027c program logic

011c provides only the **meta-logic**: Π/Σ/inductive families/universes/proof terms/erasure. 027c
provides the **program logic**:

- States, heaps, resources, observational equivalence/trace equivalence, Hoare triples, and the
  semantics of `impl ≡ ref`;
- The representation of programs as terms (deep embedding or semantic functions) is determined by
  027c;
- 011c guarantees that the types required by 027c can be written: `State` records, `Hoare` type
  families, `forall`/`exists`, equality/induction;
- 027c's proof obligations enter the same kernel; the kernel remains the only proof checker.

**Boundary**: The concrete types of `State`/`Hoare`/`Program` are defined by 027c; 011c guarantees
only that they can be expressed over Π/Σ/inductive families. The 027c draft is at
`rfc/draft/027c-relation-specs.md` (delivered as design-outline P0-02), and this document's
value-dependent quantifier capability uses 027c's semantic objects as its acceptance premise.

### 5.10 Migration from HM/`MonoType`/monomorphization

**Target architecture**: one core, one semantics.

- Add a core layer: `Term`/`Type`/`Context`/`Kernel`/`Elab`; place it between the frontend and IR
  according to RFC-039's four layers;
- Source level → core: elaboration; core → IR: erasure/monomorphization/lowering;
- Existing HM/`MonoType` are an **elaboration strategy and fallback representation**, with core as
  the sole semantics; there is one criterion (when HM accepts but core rejects, report according to
  core);
- `DepFn` is a dormant seed; the core's `Π` is the authoritative representation; `MonoType::DepFn`
  is only an erased fallback signature;
- `Refined` becomes a refinement layer (predicate + proof field); `Struct` is extended to dependent
  records; `Enum` is extended to inductive families;
- Monomorphization: erase type parameters/indices; specialize q=0; determine data layout from the
  erased type; preserve core semantics;
- **Migration period**: declarations not yet moved to the core use the legacy path and are
  explicitly marked; a given set of declarations uses only one path; verification-related
  declarations must be moved to the core; the goal is to remove the legacy path after all
  declarations have moved to the core; the steps for connecting the core to production are A-11
  through A-13 in §10.0 of the verification-core design outline.
- **The core and runtime code share a source**: the core doubles as the language for verification
  and execution; a “second, verification-only language” would cause accepted code and runtime code
  to diverge.
- **Equivalence criteria**: Introducing the core layer uses the union of C1–C6 from
  [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md)—old accepted programs not
  reclassified as inductive families retain zero drift in normalized IR snapshots and corpus
  differentials; matches are registered as class D and baselines are regenerated in the same
  submission, and the core → IR erasure path is included in the criteria surface for C4 (IR shape)
  and C2 (orchestration).

### 5.11 Trust base (TCB)

**Trust structure**:

| Layer                         | Contents                                                                                                                       | Reason for trust                                                | Consequence of failure                                                   |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------- | ------------------------------------------------------------------------ |
| TCB-0 Kernel                  | Type checking, defeq, universes, positivity, space, elimination restrictions                                                   | Small, pure, auditable; rule tests/mutation testing             | A false proof is accepted (logic becomes unreliable)                     |
| TCB-1 Signature/axioms        | Prelude, `Eq`/`Le`/`Acc`, classical axioms, SMT lemmas, external certificate rules                                             | Explicitly registered, hashed, audited; fewer axioms are better | A false axiom makes the logic unreliable                                 |
| TCB-2 Elaborator              | Translation from source level to core (including implicit parameters, index unification, coverage, and termination heuristics) | Audited/tested; the kernel checks the core terms it produces    | The source-level meaning is mistranslated (not detectable by the kernel) |
| TCB-3 Erasure/code generation | Core → IR/machine code                                                                                                         | Tested/audited; affects only runtime behavior                   | Runtime behavior is incorrect; the `Proved` exit remains in the kernel   |

Producers (SMT/tactics/proof search) are outside the TCB: they submit only candidates; a certificate
affects `Proved` only after passing the kernel.

**Honest statement**:

- The numbering is TCB-0..TCB-3; producers are outside the TCB, and the numbering is unrelated to
  RFC-039's four layers L1–L4 (compiler-stage divisions);
- Kernel consistency, strong normalization, and correctness are deferred to subsequent formalization
  and auditing; this document follows the standard MLTT/CoC rules and additionally introduces the
  combination of “proof irrelevance + singleton-elimination criterion”;
- The kernel's `space` registrations, prelude axioms, and positivity/universe checks are trust
  surfaces: the correctness of registrations and rule implementations determines reliability;
- The elaborator is the trust surface for **source-level meaning**: the kernel guarantees that “a
  generated core term has that core type”; the correspondence between core terms and authors' source
  programs is the responsibility of elaborator auditing, which is a trust assumption similar to
  Lean's;
- Erasure/code generation is the trust surface for runtime correctness; logical reliability and
  compilation correctness are distinct;
- The scope of “similar to Lean 4” is the trust structure: a small kernel, proof terms, and
  automation outside the kernel. Certificates are a representation added by this repository for
  untrusted producers such as SMT; Lean has no direct counterpart—its automation directly produces
  proof terms and the kernel does not replay certificates; maturity, performance, and the ecosystem
  are deferred to subsequent work.

**Measures for reducing the trust surface**:

- Test each kernel rule; conduct adversarial testing (false proofs, universe paradoxes, negative
  induction, non-termination proofs, forged certificates, `unsat` without certificates, large
  elimination from Proof families such as `Exists`/`Or`/`Le` → `Type`);
- Mutation testing: removing any check must make the corresponding test case fail;
- Register/hash/audit axioms; separate the prelude from user libraries;
- Separate the elaborator from the kernel; the kernel can independently run hand-written core terms;
- Review each phase against the rule budget (X-06 in §10.0 of the design outline).

### 5.12 Diagnostics

Every error category provides a “violated general rule + minimal counterexample + remedy.”
Categories:

| Category                          | Shape                                         | Example                                                       |
| --------------------------------- | --------------------------------------------- | ------------------------------------------------------------- |
| Type mismatch                     | Expected/actual + location                    | `Expected Vec(Int, 2), found Vec(Int, 1)`                     |
| Index inconsistency               | Two indices + unification failure point       | `Nat.succ(k) = 0 has no solution`                             |
| Cannot infer implicit             | Candidates + explicit spelling                | `Cannot infer k; write Nat.succ(...)`                         |
| Universe inconsistency            | Level constraints + minimal cycle             | `i ≤ j ≤ i on Type_i`                                         |
| Positivity violation              | Constructor/field + negative position         | `Vec occurs to the left of an arrow`                          |
| Non-termination/opacity retention | Definition + reason                           | `partial definition cannot be unfolded in a proof`            |
| Proof failure                     | Proposition + reason + supplementary evidence | `Unproven: ...; provide a proof function`                     |
| Erasure restriction               | Proof elimination into Data                   | `cannot eliminate Eq into Int`                                |
| Large-elimination violation       | Family + constructor count/field space        | `Exists witness is a field; cannot recover it from the index` |
| Cannot determine space            | Type variable + expected reading              | `cannot determine space of P; instantiate or annotate`        |

Code table: Type mismatches reuse E1002, refinement violations reuse E4018, and general `Unproven`
reuses E4023. Dedicated codes for index inconsistency, inability to infer an implicit, universe
inconsistency, positivity violation, non-termination/opacity retention, large-elimination violation,
erasure restriction, and inability to determine space are to be registered during the implementation
rounds according to RFC-013's §Code allocation rules (new codes are allocated according to the
actual trigger surface and registered before use); this document does not reserve code numbers in
advance.

## 6. Trade-offs

### 6.1 Advantages

- **Expressiveness**: value-dependent quantifiers in 027c relation specifications,
  `Vec`/`Eq`/`Fin`/`Le`, and program relations can all be expressed;
- **Trustworthiness**: a small kernel + proof terms + producers outside the TCB; the sole exit for
  `Proved` is the kernel's `check`;
- **Unity**: types/propositions/proofs/programs use one set of terms; the keyword and
  specification-syntax sets are preserved; Σ/inductive families reuse the existing record/variant
  rules;
- **Compatibility**: the old q=0 subset is a special case; `n: N` is preserved; old accepted
  programs not reclassified as inductive families retain their behavior;
- **Evolvability**: elaboration/coverage/termination/SMT are replaceable producers; the kernel rules
  are stable.

### 6.2 Disadvantages

- **Research-grade engineering**: elaboration, defeq, universes, inductive families, erasure,
  performance, and error messages;
- **A larger kernel**: dependent type checker + universes/positivity/erasure + axiom library; high
  auditing cost;
- **Migration risk**: coexistence of HM/`MonoType`/monomorphization and the core creates dual
  semantics; the constraint is “a given set of declarations uses only one path”;
- **Learning cost**: inductive families/index unification/universes are advanced rules; the basic
  specification surface is preserved, but library authors must master them;
- **Maturity gap**: formal proofs and Lean's ecosystem/performance remain future work; this document
  completes only the alignment of trust structure.
- **Restricted large elimination**: Large elimination from Proof families is permitted only for
  families satisfying the singleton-elimination criterion (§5.7); type-level elimination of
  `Exists`/`Or`/`Le` must instead use an index + `Eq` constraint, or the indexed formulation of
  `ExistsI` (§4.6); it is permitted for `And(P,Q)` when P/Q are Proof;

### 6.3 Risk mitigation

- Separate the kernel from the elaborator; the kernel can be tested independently;
- Start with a small core (Π/Σ/Nat/Eq/`Vec`) + a prototype, then expand;
- Explicitly mark `legacy` during migration; verification declarations must use the core;
- Review against the rule budget; prioritize error messages;
- Audit axiom/space registrations; use mutation testing; include the singleton-elimination criterion
  in kernel rule tests;
- Defer performance work until correctness is established.

## 7. Alternatives

| Option                          | Approach                                                                        | Boundary                                                                                                      |
| ------------------------------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Preserve the #529 adjudication  | Types depend only on compile-time values + shallow verification-layer embedding | The expressive range is limited to type families with compile-time constants; proofs remain certificate steps |
| Singleton types (route 1)       | `n: N` singleton + value-level witness                                          | The expressive range is limited to singleton dependency; `Vec(n)`/inductive families are out of scope         |
| Existential packaging (route 2) | Package length into a `Vec` value                                               | Length enters the value; length guarantees are lost at the type level                                         |
| New top-level RFC-040           | Start a separate core RFC                                                       | It overlaps authoritatively with 011; design-outline D9 has adjudicated in favor of 011c                      |
| External proof assistant        | Export to Coq/Lean                                                              | Two languages/toolchains; accepted code and proofs diverge                                                    |
| Library encoding only           | Simulate dependent types with records/functions                                 | No inductive families/universes/erasure discipline; the kernel cannot check proof terms                       |

## 8. Implementation Strategy

### 8.1 Phases

| Phase | Contents                                                                                                               | Deliverables                                                             |
| ----- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| A0    | Core terms/judgments/context; kernel prototype for hand-written core terms (Π/Σ/Nat/Eq)                                | Independently runnable kernel + rule tests                               |
| A1    | Inductive families/recursors/positivity/index unification/coverage                                                     | `Vec`/`Fin`/`Le` pass                                                    |
| A2    | Elaboration (bidirectional/metavariables/universes/implicit parameters/q amendment)                                    | Existing surface subset → core                                           |
| A3    | Erasure/code generation/runtime representation                                                                         | End-to-end `Vec`/`append` (including the length-preservation proof term) |
| A4    | Migrate HM/`MonoType`/monomorphization; isolate legacy                                                                 | One path per declaration                                                 |
| B     | Basic usability (generic constraints/record patterns); destinations for GATs/conditionals/type families/Σ are in §4.10 | B-01..B-05 (design-outline §10.0)                                        |
| C     | Verification prototype (obligations/kernel skeleton/three rules/type-leak)                                             | C-01..C-04 (design-outline §10.0)                                        |

A0–A4 correspond to A-01..A-10 in §10.0 of the design outline (P0.5/P0.6): A0 ≈ A-01..A-03, A1 ≈
A-07/A-09, A2 ≈ A-04, A3 ≈ A-08, A4 ≈ A-05. The identifiers B-01..B-05, C-01..C-04, and X-06
likewise come from §10.0 of the design outline.

### 8.2 Dependencies

- Depends on RFC-010's declaration/variant/pattern syntax; 011c requires an **extensible amendment**
  to RFC-010: `Self` → family instance (`Self` is preserved as a special case); constructor
  application adds first-order index unification, allowing index variables to be inferred backward
  from expected types/argument types; the self-contained typing of type-qualified constructors is
  preserved, while the remaining one-way inference rules are amended according to the table in §5.8
  (§4.4);
- Depends on RFC-011's q/value dependency/generics; 011c requires an amendment to the q in RFC-011
  §4.1 and to the derived-view/E1011/E1112 counting rules (§5.6); the explicit instantiation in §1.4
  is preserved;
- Depends on RFC-027's kernel/signature/certificate/`Assert`; 011c requires amendments to the
  `check` signature, `space` (binary to three-valued + templates), removal of `ProofStep.context`,
  and the `CheckVerdict` naming (§5.8);
- Depends on RFC-039's stages/obligation ledger/cache; adds the candidate stages
  `CoreElaboration`/`CoreCheck`, with equivalence criteria taking the union of C1–C6 from 03
  (§5.10);
- Same batch as 027c: 011c provides the core, while 027c provides program logic; the 027c draft has
  been written (design-outline P0-02), and both drafts are reviewed together;
- With RFC-009/009a: q/ownership/resources are wired into the erasure and borrowing layers, while
  the core type rules retain only the q reading; the sentence in RFC-009 §Quantifier wiring is
  amended in the same submission (§5.6).

### 8.3 Risks

| Risk                                                              | Impact                                               | Mitigation                                                                                                                                                                 |
| ----------------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dual semantics (HM vs core)                                       | Two sets of conclusions for one program              | One path per declaration; explicit legacy marking; verification must use the core                                                                                          |
| Elaborator complexity                                             | Error messages/performance/acceptance rate           | Start with a small core; bidirectional + metavariables; test corpus; errors first                                                                                          |
| Index unification/coverage                                        | Incorrect rejection/undecidability                   | First-order constructor form; conservative rejection; kernel backstop                                                                                                      |
| Universe inference                                                | Unsolvability/performance                            | Level metavariables + constraints; conservative generalization; report cycles                                                                                              |
| Erasure errors                                                    | Runtime errors                                       | Erasure-pass testing/auditing; separation from logical trust                                                                                                               |
| Compatibility-breaking migration                                  | Old program behavior changes                         | Old accepted programs not reclassified as inductive families retain their behavior; matches are registered as class D and baselines are regenerated in the same submission |
| Performance                                                       | Slow compilation                                     | NBE/caching/incremental work deferred; prioritize correctness                                                                                                              |
| Drift in inductive-family classification of existing declarations | Record/rejection becomes inductive family/acceptance | Scan the entire repository and std before implementation; register each class-D behavior change; regenerate baselines in the same submission                               |
| Restricted large elimination from Proof families                  | Type-level existence/disjunction must be rewritten   | Singleton-elimination criterion; alternative index + `Eq` constraint formulation enters the prelude                                                                        |

### 8.4 Acceptance and metrics

- Kernel soundness: zero false acceptances under adversarial/mutation testing; every rule has
  positive/negative examples; the adversarial list is in design-outline §11.1, with large
  elimination from Proof families and unknown space added here;
- Type precision: classification failures in the type-leak audit are eliminated or registered;
- End-to-end: `Vec/append`, `head`, symmetry/transitivity of `Eq`, and the `Money` specification;
  kernel checking succeeds;
- Gates: `cargo fmt`/`clippy`/tests/docs; baselines in the same submission;
- Metrics: specification line count, automatic proof rate, verification time, and error rate;
  acceptance metrics are those in this section, and expression complexity is not among them.

## 9. Open Questions

| #   | Question                                          | Options                                                                                                | Recommendation                                                                                                         | Requires adjudication |
| --- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------- | --------------------- |
| Q1  | Whether universe levels are exposed in the syntax | Implicit/explicit `Type n`                                                                             | Implicit; preserve the keyword set                                                                                     | No (implementation)   |
| Q2  | Proof irrelevance                                 | Kernel rule/axiom/defer                                                                                | **Adjudicated**: kernel rule + `space` guard + singleton-elimination criterion (§5.4, §5.7)                            | No (adjudicated)      |
| Q3  | User-defined Proof inductive families             | Allow/prelude only                                                                                     | Prelude only in v1 (`And`/`Or`/`Exists`/`ExistsI` in §4.6 are part of the prelude); users use records/`Assert`         | Yes (scope)           |
| Q4  | Runtime singleton `n: N`                          | Compile-time restriction/runtime singleton                                                             | Compile-time restriction in v1; runtime singleton deferred                                                             | Yes (compatibility)   |
| Q5  | q polymorphism                                    | Declaration-level q/call-site q                                                                        | Declaration-level in v1; q polymorphism deferred                                                                       | No (implementation)   |
| Q6  | Scope of index unification                        | First-order/arithmetic                                                                                 | First-order constructor form                                                                                           | No (implementation)   |
| Q7  | Mutual recursion/well-founded recursion           | Structural/`Acc`/measure                                                                               | Structural in v1; the singleton-elimination criterion already covers `Acc` (§5.7); the rest deferred                   | Yes (scope)           |
| Q8  | Coinduction/quotients/classical logic             | Core/axioms                                                                                            | Outside core scope; register axioms                                                                                    | Yes (scope)           |
| Q9  | Elaborator trust                                  | Audit/LCF certificate                                                                                  | Audit + kernel checking of core; LCF deferred                                                                          | Yes (trust surface)   |
| Q10 | SMT proof format                                  | Alethe/registered rules                                                                                | Registered rules + adapter; determined by the RFC-027 amendment                                                        | Yes (027 scope)       |
| Q11 | K/reflection for `Eq`                             | Axiom route                                                                                            | K follows the registered-axiom route; introduce it when needed                                                         | Yes (logic)           |
| Q12 | Code generation/performance targets               | Interpreter/IR/LLVM                                                                                    | IR/interpreter first; LLVM later                                                                                       | No (implementation)   |
| Q13 | Core integer representation                       | Binary natural numbers / kernel literals + big-integer implementation / machine integers + bit vectors | Pending adjudication (§5.6); arithmetic decision procedures do not enter the core                                      | Yes (scope)           |
| Q14 | How q is determined                               | Implementation-body use analysis / signature declaration with use-analysis verification                | Pending adjudication (§5.6): the former makes exported signatures and runtime layout depend on the implementation body | Yes (compatibility)   |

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
| space                           | Usage reading Data/Proof/TypeLevel; controls erasure and elimination; templates are instantiated with arguments                                    |
| space template                  | The space rule registered by an inductive-family declaration: constant (`Vec`/`Eq`) or parameterized (`And`/`Or`)                                  |
| Singleton-elimination criterion | At most one constructor, and every non-Proof field can be recovered from the index; the condition permitting large elimination from a Proof family |
| Large elimination               | A recursor whose motive result is `Type` (large elimination)                                                                                       |
| Recursor                        | The eliminator `D.rec` of an inductive family; cases carry induction hypotheses for recursive fields; ι reduction                                  |
| Index unification               | Solving free index variables from the expected type/argument type when applying a constructor; first-order constructor form                        |
| Constructor free variable       | A variable not bound in a constructor field type (such as `k` in `Vec.cons`); implicitly universally quantified                                    |
| Opaque constant                 | A definition kept opaque by the kernel; equivalent to an axiom and referencable only after registration                                            |
| TCB-0..TCB-3                    | Trust-base layers: kernel / signature / elaborator / erasure; producers are outside the TCB                                                        |

Definitions of Π, Σ, inductive families, proof terms, defeq, erasure, and elaboration are in
design-outline §13.1; this document registers only new terminology.

### 10.3 Clause correspondence with existing RFCs

The clause correspondences for issue `#529` and RFC-010/011/027/039/009 are all in the amendment
table in §5.8; this appendix lists only rules newly added or removed by this document:

| Category            | Contents                                                                                                                                          |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Added rules         | Implicit universal quantification of constructor free index variables (§4.4); space templates and three-valued readings (§5.1)                    |
| Removed restriction | Type positions accept only compile-time values (the issue #529 adjudication, §2.3)                                                                |
| Superseded clauses  | RFC-010 variant decision, RFC-010 inference discipline, RFC-011 §4.1 q and derived views, RFC-027 §4/§4.1/§4.2, RFC-009 §Quantifier wiring (§5.8) |
| Preserved clauses   | `n: N` singleton pinning, explicit type arguments, `Assert`/`IsTrue`, RFC-010 type-qualified constructors (§4.7, §5.6, §5.8)                      |

### 10.4 Example index

- `Vec`/`append`/`head`: §4.4, §4.8, §5.3;
- `Eq`/`refl`/`J`: §4.4, §5.3;
- `Fin`/`Le`: §4.4;
- `Sigma`/`Exists`/`And`/`Or`: §4.3, §4.6;
- `Money`/`TotalOptEquiv`: §4.7, §4.8;
- Projectile momentum: §4.8;
- `n: N`: §4.7, §5.6.

## 11. Lifecycle and Destination

This document is a **draft**. After review is approved:

- Move it to `rfc/review/`, and update the RFC index and `TRACKING.md` (script-generated);
- Review it together with 027c (the 027c draft has been written); amendments to the dependent
  RFC-010/011/027/009 are landed directly in the corresponding documents;
- This document states design rules in the present tense; after implementation is complete, add the
  implementation status and PR;
- The clauses take effect after the RFC is accepted; SPEC is synchronized afterward; this document's
  rationale chain points only upward (RFC → SPEC).

## 12. References

- Lean 4: _Theorem Proving in Lean 4_; Lean 4 kernel (dependent type checker, `Prop`, universes,
  singleton elimination).
- Coq: _Certified Programming with Dependent Types_ (CPDT); `Prop`/`Set`/`Type`, proof irrelevance,
  singleton elimination.
- Agda: _Programming Language Foundations in Agda_; inductive families, GADTs, coverage.
- Idris 2: quantitative type theory (QTT); q=0/1/ω and erasure references.
- A. Chlipala, _Formal Reasoning About Programs_; Hoare/relational semantics (027c background).
- [RFC-010 Unified Type Syntax](../accepted/010-unified-type-syntax.md),
  [RFC-011 Generic Type System](../accepted/011-generic-type-system.md),
  [RFC-027 Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md),
  [RFC-039 Compiler Architecture](../accepted/039-compiler-architecture.md).
- [RFC-009 Ownership Model](../accepted/009-ownership-model.md),
  [RFC-009a Borrow Proof Pipeline](../accepted/009a-borrow-proof-pipeline.md) (q/ownership wiring).
- [RFC-013 Error Code Specification](../accepted/013-error-code-specification.md) (§Code allocation
  rules),
  [RFC-027a Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md),
  [RFC-010b Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md).
- [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md) (equivalence criteria C1–C6 and
  semantic-correction routing).
- [Design outline verification.md](../../dev/design/verification.md) (§2.0 core, §2.8 domain
  examples, §4.9 kernel form, §5.1a rule budget, §9.9 carriers, §10.0 WBS identifiers, §11.1
  adversarial list, §13.1 terminology).
- issue #529 (three routes for dependent types and the “type positions accept only compile-time
  values” adjudication), #535 (defeq kernel), #536 (Σ records), #603 (this document).
