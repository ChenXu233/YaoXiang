---
title: 'RFC-011c: Complete Π/Σ Core (Dependent Types, Inductive Families, and Proof Terms)'
status: 'Draft'
author: 'Chen Xu'
created: '2026-12-06'
updated: '2026-12-10'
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
> labor is: 011c provides the core type theory for the language and proof terms, while 027c provides
> program logic and relational semantics.
>
> **Status**: Draft. This document defines the core rules and trust boundary; consistency, strong
> normalization, and kernel correctness are deferred to subsequent formalization and auditing.
> Implementation proceeds along Tracks A/B/C of the design blueprint.

## 1. Summary

This document extends YaoXiang's type core from “HM inference + compile-time value dependence” to a
**complete Π/Σ**: dependent functions, dependent records (Σ), inductive families, universes,
definitional equality, proof terms, elaboration, termination/positivity checking, and erasure.

The extension retains the existing keywords and specification surface. The three existing
specification rules (`Name: Type = { ... }` for named types/type families; a proof is a function
returning a proposition type; preconditions = parameter types and postconditions = return types)
remain unchanged; what changes is their **interpretation**:

- The type of an ordinary function parameter may depend on a runtime value
  (`(n: Nat) -> Vec(T, n)`), provided the value is known at runtime;
- Later fields of a record may depend on earlier fields; Σ is this form of record and retains the
  record syntax;
- Function fields in a variant declaration may return **any instance of a family**; this is an
  inductive family and retains the variant syntax;
- Propositions remain types, and proofs remain terms; the kernel changes from a “step replayer” into
  a dependent type checker;
- `q ∈ {0, 1, ω}` is downgraded to an **erasure/ownership reading**; compile-time evidence
  obligations are replaced by the kernel's proof obligations.

The **trust structure** is similar to Lean 4: a small kernel checks core terms; elaboration,
coverage checking, termination heuristics, and SMT/tactics are producers outside the TCB. The sole
exit for `Proved` is the kernel's `check`. This document fixes that structure; maturity parity is
deferred to subsequent work.

## 2. Motivation

### 2.1 Three limitations of the existing system

**Limitation one: types can depend only on values known at compile time.** RFC-011 §4.1 treats a
“type-position reference” as a strength declaration, yielding `q=0` (a compile-time value erased at
runtime), after which call sites perform a four-source evidence check. This design makes
`Array(T, N)` and `Matrix(T, Rows, Cols)` available while excluding “types depending on runtime
values”: when `y` in `f(y)` is a runtime value, the old rules can only reject it (the ruling on
issue #529; see RFC-011 §4.1 and RFC-027 §3.4), or require the author to turn `y` into a
compile-time constant.

**Limitation two: Σ is only a restricted form of “record + evidence field.”** RFC-027 §14 already
permits record fields to reference preceding fields and uses the `space=Proof` criterion to erase
evidence fields. However, the `P` in `w: P(v)` is restricted to registered proof families, so field
types are not yet arbitrary dependent types; the **data** portion of Σ (`snd: B(fst)`, where `B` is
a runtime-indexed type family) is not yet a first-class type.

**Limitation three: proofs are certificate steps or Bool executions and have not yet become proof
terms.** `Certificate` in RFC-027 §4 is a transitional form: an external producer submits steps and
the kernel replays them. Its expressive range is limited to first-order derivations; dependent-type
proofs such as “for every `n`, `append` preserves the length of `Vec(T, n)`” remain outside that
range. Bool proof functions are merely interpreter executions during migration, and their trust
assumptions have not yet been written into the type system.

### 2.2 Why a complete Π/Σ is necessary

The verification layer aims to **accept AI/LLM/human-written code**, using the criterion that
**proofs can be checked independently**. This requires:

1. **Value-dependent quantifiers**: 027c's relational specifications need to express
   `forall n: Nat, Vec(T, n) -> ...` and `forall s: State, {P(s)} c {Q(s)}`. These quantifiers
   exceed the expressive range of type families containing only compile-time constants.
2. **Proof terms**: propositions = types and proofs = terms, with the kernel checking proofs under
   the same rules used to check `add(a, b): Int`. Certificates remain reserved for external
   lemma/axiom libraries.
3. **Inductive families**: `Vec`, `Eq`, `Fin`, `List`, and `Le` are everyday vocabulary for
   specifications and proofs; enums/records are proper subsets of these, while “length,” “index,”
   and “induction hypothesis” remain outside the expressive range.
4. **Erasure discipline**: proofs, types, and indices are erased from the runtime layout; otherwise
   “verification” would alter program behavior and make acceptance results untrustworthy.
5. **A unified term world**: types, propositions, proofs, programs, and resources share one set of
   terms; otherwise every new verification feature requires a second language (the discipline of
   RFC-027 §4).

### 2.3 Relationship to existing rulings

- **The ruling on issue #529** (see RFC-011 §4.1 and RFC-027 §3.4): its conclusion was “types do not
  depend on runtime values”; this document overturns that conclusion. The reason is that the
  verification layer needs a complete Π/Σ, with ordinary bindings and type families able to depend
  on runtime values. #529 deferred Π/Σ to the endgame, and this document follows that path. The
  compile-time singleton semantics of `n: N` are retained (§4.7).
- **#529** presents three approaches to dependent types (singleton/existential packaging/complete
  Π/Σ); this document takes the third, and §7 explains the boundaries of the first two.
- **#535 / #536**: the `defeq` kernel and the restricted implementation of Σ records have landed;
  this document extends them to the complete form.
- **RFC-011**: 011 retains the **surface** and examples of generics/value dependence; 011c carries
  the core. The q=0 call-site evidence in 011 §4.1 is superseded in 011c by proof obligations
  (§5.6), requiring an amendment to RFC-011.
- **RFC-027**: 027 retains the three-valued `CheckVerdict`, `LogicSignature`, and the producer trust
  model; 011c expands the object checked by the kernel from `Certificate` steps to proof terms,
  while certificates remain in use for external lemma/axiom libraries (§5.8).

### 2.4 Non-goals

- The set of specification keywords remains unchanged (`theorem`/`requires`/`ensures`/`Prop`/`by`
  and others remain absent);
- The verification layer and programs share the same terms and file suffixes; the export pipeline to
  Coq/Lean is subsequent work;
- Program logic and relational semantics are carried by 027c;
- Numerical theories, arithmetic decision procedures, units, and physics libraries: the core
  provides only `Nat`/`Int` and the reduction of `add`/`mul` for indexing; widening, overflow,
  arithmetic lemmas, and domain-library proofs move to `LibraryRef`/P7;
- The tactic language, SMT proof producers, and the IDE belong to a later implementation round;
- Formal verification of the kernel and parity with Lean 4's maturity are subsequent work.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                               |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressivity    | Can express `Vec`, `Eq`, `Fin`, `Le`, `Sigma`, and `Exists`; can prove that `append` preserves length and that `head` requires non-emptiness            |
| Trustworthiness | The kernel is small, pure, and auditable; the sole exit for `Proved` is the kernel; `unsat`/tactics are outside the TCB                                 |
| Checkability    | Proofs are core terms checked by the kernel against the rules; the criterion uses only core terms                                                       |
| Compatibility   | Existing valid programs not classified as inductive families retain their behavior; the old q=0 subset is a special case; `n: N` semantics are retained |
| Diagnosability  | Errors provide “general rule + minimal counterexample + fix”; the shape is specified in §5.12                                                           |
| Evolvability    | Core rules are separated from elaboration; rule changes go through RFCs; heuristics remain in elaboration                                               |

### 3.2 Rule Budget

**The set of syntax rules in this document remains unchanged.** Two changes are made to the syntax
surface, and two elaboration/kernel rules are added:

1. **Generalize one existing declaration rule**: a variant field's return type is generalized from
   “must be `Self`” to “any instance of the family”; this is the inductive family from §4.4. `Self`
   is a special case.
2. **Remove one restriction**: type positions allow only compile-time values (the ruling on issue
   #529). After removal, ordinary bindings may depend on runtime values; the compile-time singleton
   semantics of `n: N` are retained.
3. **Add an implicit-quantification rule for index variables**: free variables not bound in
   constructor field types are implicitly universally quantified as index variables, and are unified
   from the indices when the constructor is applied (§4.4, §5.6).
4. **Add a space template rule**: the usage reading of a family application is instantiated from the
   template registered by its declaration; the `space` readings expand to `Data`/`Proof`/`TypeLevel`
   (§5.1).

The rule-budget gate is answered item by item below:

| Question                                                                            | Answer                                                                                                                                                                                                                                                                              |
| ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added, and which old rule was removed?                               | Two rules were added (implicit quantification of index variables, space templates); the syntax-rule set remains unchanged; the restriction “type positions allow only compile-time values” was removed; q=0 call-site evidence obligations are replaced by kernel proof obligations |
| Is this a local desugaring of existing rules?                                       | Yes: Σ = dependent records; inductive families = a generalization of the variant rule; Π = the dependent interpretation of the existing function type; the term language remains unique                                                                                             |
| Can three cross-domain examples be written?                                         | Yes: §4.8 gives shopping carts (business), `Vec/append` (data structures), and projectiles (physics); the four examples in §2.8 of the design blueprint use the current syntax and provide background only                                                                          |
| What is the prediction cost for new users/AI?                                       | The basic specification surface remains (3 rules + 2 conventions); advanced rules (inductive families, universes, q) are isolated, so users writing business specifications need not memorize them                                                                                  |
| Can errors be explained in one sentence with the general rule and a counterexample? | Yes: §5.12 gives the shape for every error category                                                                                                                                                                                                                                 |

**Known costs**:

- Core type theory is a research-grade engineering effort: elaboration, definitional equality,
  universes, inductive families, erasure, performance, and error messages are long-term work;
- The kernel grows larger: dependent type checker + definitional equality +
  universes/positivity/erasure + axiom library;
- Existing HM/`MonoType`/monomorphization must migrate; coexistence of two semantics is the largest
  risk (§8.3);
- “Complete” and “mature” are different: Lean 4's kernel has undergone years of auditing and formal
  research, whereas this document aligns only the trust structure.

## 4. Proposal

### 4.1 A Unified Term World

The core has only one term language. Types, propositions, proofs, and programs are all terms; `Type`
is the universe of terms; `space` is a term's **usage reading** (Data/Proof/TypeLevel). There is
only one universe hierarchy, `Type_i`.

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
variable of Proof type; Γ has only one channel for variable bindings (an amendment to RFC-027 §4.2,
§5.8).

### 4.2 Π: Dependent Functions

The existing function type `(x: A) -> B` is already in the syntax; this document changes only its
interpretation:

- When `B` does not reference `x`, it is an ordinary function type;
- When `B` references `x`, `x` may also be a runtime value; `B(x)` is a dependent type;
- Type parameters `(T: Type)` remain implicit and erased; ordinary value parameters are explicit;
  explicit type arguments remain valid (`f(Int)(x)` is an explicit Π application, i.e. RFC-011 §1.4
  explicit filling);
- The result type of an application `f(a)` is `B(a)`; `a` may be a runtime term;
- β/η are rules of definitional equality (§5.4).

```yaoxiang
# Existing form: return type does not depend on the parameter
add: (a: Int, b: Int) -> Int = a + b

# New interpretation: return type depends on the parameter
replicate: (T: Type, n: Nat, x: T) -> Vec(T, n) = ...
```

`n` is a runtime parameter; the type of `replicate(3, x)` is `Vec(T, 3)`. The old system required
`n` to be a compile-time constant because it appeared in a type position; 011c removes that
requirement.

### 4.3 Σ: Dependent Records

Σ is the dependent form of a record and retains the record syntax:

```yaoxiang
Sigma: (A: Type, B: (A) -> Type) -> Type = {
    fst: A,
    snd: B(fst),
}
```

- Later fields may reference earlier fields; this generalizes the existing rule from RFC-027 §14:
  the type of `snd` is `B(fst)`, and `fst` may also be a runtime field;
- Construction: `Sigma(A, B)(a, b)`; projection: `p.fst`, `p.snd`;
- Pairing retains the record construction syntax; the `Σ` keyword remains absent;
- The tuple `(T, U)` remains unchanged;
- If `B(a)` is in Proof space, `snd` is a proof field and is erased under §5.7; if `B(a)` is Data,
  `snd` is a runtime field.

`Sigma` is Data (it carries a witness); logical existence uses the prelude's `Exists` (Proof;
witness erased):

```yaoxiang
Exists: (T: Type, P: (T) -> Type) -> Type = {
    pack: (w: T, p: P(w)) -> Self,
}
```

The two have the same payload shape (witness + proof), but different usage readings: values of
`Sigma` can be projected as data; values of `Exists` are used only for proofs, and the witness may
only be eliminated within Proof space (the elimination restriction in §5.7). The sole v1 user-side
path for expressing existential propositions is the prelude's `Exists`; user-defined Proof records
with witnesses must be registered (Q3).

### 4.4 Inductive Families: Generalization of the Variant Rule

The existing variant rule (RFC-010) requires every field in the type body to be a function type
whose return type, after substitution, is `Self`. 011c generalizes it to:

> **All fields in the type body are function types; each field's return type is an application of
> this family at some index expression. If so, all fields are promoted to constructors; otherwise,
> the entire declaration is a record.**

`Self` is a special case of “an application of the family to the head parameters.” There is only one
new elaboration rule:

> **Free variables not bound in a constructor field type are implicitly universally quantified as
> index variables; when a constructor is applied, they are unified from the indices.**

This rule is part of the variant rule; GADT forms retain the existing syntax, while
`forall`/`where`/`data` remain absent.

```yaoxiang
# Natural numbers: no indices, constructor returns Self
Nat: Type = {
    zero: () -> Self,
    succ: (pred: Nat) -> Self,
}

# Length-indexed vectors: constructors return different instances of the family
Vec: (T: Type, n: Nat) -> Type = {
    nil: () -> Vec(T, 0),
    cons: (head: T, tail: Vec(T, k)) -> Vec(T, Nat.succ(k)),
}

# Bounded natural numbers: Fin(0) has no constructors, Fin(succ(k)) has two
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

`k` is a free index variable in `Vec.cons`, `Fin.fzero`, and `Le.le_s`; when a constructor is
applied, it is unified from the expected type/argument types. In `Vec(Int, 3).cons(head, tail)`,
`k=2` is inferred from `tail: Vec(Int, 2)` and the result index `Nat.succ(k)=3`.

**Scope of index unification** (§5.3): first-order and constructor-form. `Nat.succ(k)`, `0`,
variables, and the **reduction** of `add`/`mul` may participate; `k + 1` is written as `Nat.succ(k)`
to preserve constructor form. This keeps unification decidable and errors explainable.

### 4.5 Universes

`Type` remains the only visible universe name:

- Internally, there is `Type_0 : Type_1 : Type_2 : ...`, with cumulativity (`Type_i ⊆ Type_j`,
  `i ≤ j`);
- Source-level `Type` expands to a fresh level variable (universe metavariable); `Type: Type` is
  rejected at the same level;
- Source-level code writes only `Type`; levels are inferred/generalized by elaboration;
- The levels of Π/Σ/inductive families are upper bounds over parameter and field levels; the system
  is predicative;
- When level constraints cannot be solved, report “universe inconsistency” + a minimal
  counterexample; `Type: Type` is rejected at the same level.

```yaoxiang
Point: Type = { x: Float, y: Float }   # Point : Type_0
List: (T: Type) -> Type = { ... }      # List : Type_0 -> Type_0
```

### 4.6 Propositions and Proof Terms

- A proposition = a type; a proof = a term of that type. This is RFC-027's existing mental model,
  which 011c implements in the kernel.
- The following connectives are provided by the prelude; the keyword set remains unchanged:

```yaoxiang
# Void/Never are the carriers of True/False, respectively (RFC-011 “Never 与 Void” subsection)
And: (P: Type, Q: Type) -> Type = { pair: (P, Q) -> Self }
Or: (P: Type, Q: Type) -> Type = { inl: (P) -> Self, inr: (Q) -> Self }
Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }
```

`And`/`Or`/`Exists`/`ExistsI` are prelude types; user-defined Proof inductive families are
registered within Q3's v1 scope.

- The usage readings of `And`/`Or`/`Exists` are instantiated from the **space template** registered
  by their declarations (§5.1): `And`/`Or` are registered as the “join of argument spaces”; when `P`
  and `Q` are both Proof, they are Proof; when either is Data, `And` is a data product and `Or` is a
  data sum; `Exists` is registered as Proof (the witness field is erased).
- **Two forms of existential proposition (division of labor)**:

  ```yaoxiang
  # Hidden witness: for proofs only; rec may eliminate only into Proof
  Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }

  # Witness in index position: constructor field is only p : P(w) (P(w) is Proof) ⇒ singleton elimination criterion permits large elimination into Type
  ExistsI: (T: Type, P: (T) -> Type, w: T) -> Type = { mk: (p: P(w)) -> Self }
  ```

  - `Exists`: the witness is hidden in a field and erased; the index cannot recover the witness, and
    `rec` may eliminate only into `Proof` (the singleton-elimination criterion in §5.7); this suits
    cases that need only a proof and never extract a type.
  - `ExistsI`: the witness is moved into the index; when `P(w)` is Proof, all fields of `mk` are in
    Proof space, the family satisfies the singleton-elimination criterion, and `rec` may perform
    large elimination into `Type`; this suits cases that need to compute a type from an existential
    proposition (type-level existence, length/dimension existence).
  - The cost: the witness must be written into the type and signature and must be explicit in
    specifications; in exchange, proof irrelevance and large elimination hold simultaneously.

- `Eq` is an inductive family in Proof space; `refl` is its sole constructor; `J` is supplied by the
  recursor (§5.3).
- `Assert`/`IsTrue` retain the semantics of RFC-011 §4.3: `true → Void`, `false → Never`; they are
  in Proof space; when a Boolean condition is unknown at runtime, RFC-027 §11's dispatch applies
  (compile-time decision/runtime check/proof obligation).
- `Void`/`Never` are degenerate types: `Never` has no constructors and permits elimination into any
  space (the principle of explosion); `Void` has exactly one constructor with no fields and likewise
  permits elimination into any space. Both satisfy the elimination restrictions in §5.7. The core
  implements the `Never <: T` subtype reading from RFC-011 through this elimination rule, and SPEC
  is synchronized accordingly.
- **Propositions and data share `Type_i` (already ruled)**: there is only one universe, and `space`
  is a usage reading; erasure and elimination restrictions rely on `space` (Proof/TypeLevel) and the
  discipline in §5.7. References to `Prop` in design blueprint A-08, §10.2a, §10.2b, and §13.1 are
  changed to `space` in the same commit.

### 4.7 Specification Surface: The Three Rules Remain

The specification surface still consists of only three rules + two conventions (design blueprint
§5.1a):

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function returning a proposition type;
3. Preconditions = parameter types; postconditions = return types.

The specification-surface keyword set is the same as 011/010/027
(`theorem`/`requires`/`ensures`/`invariant`/`by`/`Prop` are all absent). The compile-time singleton
semantics of `n: N` are retained: when `N` is a compile-time value, `n: N` remains a singleton type
(the pin established by RFC-011 §4.1); when `N` is a runtime value, write an ordinary dependent type
(`(n: Nat) -> ...`) or `n: Nat` plus an equality proposition, since singleton types remain
restricted to compile time. This boundary is the v1 compatibility commitment; runtime singletons are
the open question Q4.

```yaoxiang
Money: Type = { amount: Int, currency: Currency }
TotalOptEquiv: (cart: Cart) -> Type = { ... }
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }

# Preconditions = parameter types; postconditions = return types
g: (x: Positive(x)) -> Int = ...
f: (x: Int) -> (r: NonNegative(r)) = ...
```

### 4.8 Three Cross-Domain Examples

**Business (shopping-cart total)**: `TotalOptEquiv` is a proposition type, and `total_opt_equiv` is
a proof function; the relationship between the implementation and the reference implementation is
defined by 027c. 011c only guarantees that the types can express the relationship and that the proof
term can be checked.

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    total_eq: Eq(total(cart), total_ref(cart)),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = ...
```

**Data structures (`Vec/append`)**: type is specification—the return type of `append` carries
`add(n, m)`; length preservation is carried by a proof term (structural induction on `n`, using the
recursor's induction hypothesis), and the kernel checks that proof term.

```yaoxiang
append: (T: Type, n: Nat, m: Nat) ->
    ((xs: Vec(T, n), ys: Vec(T, m)) -> Vec(T, add(n, m))) = ...
```

`add`/`mul` are supplied by the prelude (`add: (Nat, Nat) -> Nat`, structurally recursive and
transparent), and their reduction participates in index unification (§5.3).

**Physics (projectile horizontal momentum)**: the state record has refinement fields; the
postcondition of `step` is a momentum-conservation proposition; numerical/unit libraries belong to
P7, and 011c provides only dependent types and proof terms.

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

All three examples use only the three specification rules; the keyword set is identical to
011/010/027.

### 4.9 Compatibility with Existing Syntax

| Existing form                                                                                                                           | After 011c                                                                                                                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Point: Type = { x: Float, y: Float }`                                                                                                  | Retained (record)                                                                                                                                                                                 |
| `Option: (T: Type) -> Type = { some: (T) -> Self, none: () -> Self }`                                                                   | Retained (variant; returning `Self` is a special case)                                                                                                                                            |
| `Array(T, N)`, `Matrix(T, Rows, Cols)`                                                                                                  | Retained (compile-time value dependence is a special case)                                                                                                                                        |
| `factorial: (N: Int) -> (k: N) -> Int`                                                                                                  | Retained (`n: N` compile-time singleton; q=0)                                                                                                                                                     |
| `f: (N: Int) -> (n: N) -> Int = (n) => n + N`                                                                                           | v1 still requires `N` to be known at compile time (`n: N` singleton); runtime dependence is written as `(n: Nat) -> ...` (Q4)                                                                     |
| `replicate: (T: Type, n: Nat, x: T) -> Vec(T, n)`                                                                                       | New capability: `n` is used at runtime and appears in a type position, q=1/ω (Class D relaxation)                                                                                                 |
| `Vec: (T: Type, n: Nat) -> Type = { ... }`                                                                                              | New capability: constructors return different indices; the old syntax is retained                                                                                                                 |
| `map2(Int, Int)(numbers, f)`, `List(Int)()`                                                                                             | Retained (explicit type argument = explicit Π application, RFC-011 §1.4)                                                                                                                          |
| An existing declaration whose “field return type contains an unbound free variable” or “returns a family application other than `Self`” | The classification may change from record/rejection to inductive family/acceptance; affected declarations are registered as Class D and their baselines are regenerated in the same commit (§8.3) |

### 4.10 Placement of Existing Type Features: GATs, Conditional Types, Type Families, and Σ

The current specification (`reference/language-spec/type-system.md`) already defines GATs (§6.2),
conditional types (§8.1), type families (§8.2), and dependent-record Σ (§8.3). This section maps
each of the four to its core representation in 011c and identifies its implementation/acceptance
destination. None remains in the state of “present in the specification but absent from the core.”

| Feature               | Core representation in 011c                                                                                                                                                                                      | Existing implementation evidence                                                                                                                                                                      | Destination and acceptance                                                                                                                                                                                                                                              |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Type family           | A definition or inductive family returning `Type` (§4.4): `Name: (params) -> Type = body` is a definition whose body is a type expression; recursion is constrained by the kernel's termination check            | `DependentTypeEnv`/`TypeFamily` cover the restricted subset used by `Assert`/evidence; core A-02/A-07 provide general definitions and inductive families                                              | B: retain the existing subset; complete type-level matching/normalization is accepted in the P4 specification slice; no new keywords                                                                                                                                    |
| Conditional type `If` | A type family over `Bool`: `If(C, T, E) = Bool.rec (\lambda_. Type) T E C`; `Bool` is Data and permits large elimination into `Type`                                                                             | The specification's `match C { true => T, false => E }` in §8.1 is the source-level form; the current parser/elaborator does not evaluate `match` in type position                                    | B: define `If` as a derived type family (a prelude definition, not a built-in type); source-level type-position `match` elaboration is accepted in P4; until then, specification examples are read in their target form                                                 |
| GAT                   | **Type-level fields** of a dependent-record Σ: the record field's space is `TypeLevel`, and later fields may reference it (§4.3); a parameterized associated type is such a field whose type is `\Pi ... . Type` | Existing associated types use RFC-011a/b interface type parameters (implemented); parameterized GATs have no surface implementation, and the record model currently classifies only Data/Proof fields | B: extend the record model with TypeLevel fields and references from later fields; accept the `Container` example in P4. Portions that cannot be absorbed (field projection/instantiation rules) are explicitly deferred and are not written back into the body of 011c |
| Σ                     | The core `RecordType` (§4.3): later fields may depend on earlier fields; Proof fields are erased under §5.7                                                                                                      | `record_model`/`EvidenceSlot`/`FieldPath` cover non-generic/generic evidence fields and the type-level `b.w` reading; complete dependent data fields and TypeLevel fields are not implemented         | B/P2: retain existing evidence semantics; construction/projection for complete Σ fields proceeds through P2 (kernel wiring) and P3 (path state); the example slice is accepted in P4                                                                                    |

**Conclusion**:

1. All four features have core representations and require no new keywords: type
   families/conditional types are definitions returning `Type`, a GAT is a TypeLevel field of Σ, and
   Σ is a record;
2. The gap between implementation status and specification status is explicitly registered as staged
   work (B/P2/P3/P4); no feature remains in the state of “promised by the specification but with no
   implementation destination”;
3. Before the corresponding stage lands, examples in specification §6.2/§8.1/§8.2 are read in their
   **target form** and do not constitute an implementation commitment; 011c introduces no spec-only
   features.

## 5. Detailed Design

### 5.1 Core Terms, Contexts, and Judgments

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

A propositional assumption is a variable of Proof type; Γ has only one kind of binding (variable
binding), with assumptions forming the Proof-typed subset. This eliminates RFC-027 §4.2's channel
for fabricating assumptions through `ProofStep.context`: proof terms may reference only variables in
Γ, and `Assumption` is a variable reference.

**Two readings of Γ**: Γ in 027 §3.3/§12 is the “set of path-condition assumptions at the current
program point”; Γ in 011c is the “type-checking context.” At each program point, elaboration
materializes the former as Proof variable bindings (`h : P`) in the latter, while the kernel accepts
only variable references from Γ (§5.8).

**Judgments**:

| Judgment         | Meaning                                       |
| ---------------- | --------------------------------------------- |
| `Γ ⊢ t : T`      | The type of t is T                            |
| `Γ ⊢ T : Type_i` | T is in the i-th universe                     |
| `Γ ⊢ T : σ`      | The usage reading of T (Data/Proof/TypeLevel) |
| `Γ ⊢ t ≡ u : T`  | Definitional equality                         |
| `Γ ⊢ D ok`       | The inductive-family declaration is valid     |

**`space` judgments** (usage readings, three kinds):

- `Data`: runtime data (`Nat`, `Int`, `Float`, `Array`, `Vec`, `Sigma`, ordinary runtime records);
- `Proof`: proof/proposition values (`Never`, `Void`, `Assert`, `Eq`, `Le`, `Exists`, `ExistsI`,
  `Acc`, and `And`/`Or` whose arguments are all Proof); proof irrelevance applies (§5.4);
- `TypeLevel`: types and type constructors (`Type` itself, functions such as `Vec` returning `Type`,
  type-level records/items); erased entirely; proof irrelevance applies only to `Proof`;
- The `space` of `Π (x:A).B` is the `space` of `B` (when `B = Type`, it is `TypeLevel`);
- The `space` of a family application `F(args)` is the result of instantiating the **space
  template** registered by the declaration of `F` with the arguments. There are two kinds of
  templates: **constant** (`Vec` is registered as Data, `Eq` as Proof) and **parameterized**
  (`And`/`Or` are registered as the “join of argument spaces”: `Proof ⊔ Proof = Proof`,
  `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and any Data makes the
  result Data). `F` itself is `TypeLevel`. `space` describes the use of **residents**: the residents
  of `Vec` are types (TypeLevel), the residents of `Vec(T,n)` are data (Data), and the residents of
  `Eq(T,a,b)` are proofs (Proof);
- The `space` of a record: any Data field ⇒ Data; no Data field but a TypeLevel field ⇒ TypeLevel;
  all fields Proof ⇒ Proof; Proof records with data witnesses such as `Exists` are registered by the
  prelude/proof library (registration takes precedence over the structural default, §5.11);
- The `space` of an inductive family: registered by the declaration (prelude/proof library); Data by
  default; Proof registration must pass the kernel's elimination check (the singleton-elimination
  criterion in §5.7);
- **Unknown space** (type variables and uninstantiated generic parameters): elaboration uses an
  `Unknown` placeholder; all space variables must be solved by the end of elaboration, and any
  unsolved variable produces “cannot determine space.” The kernel accepts only the three readings
  `Data`/`Proof`/`TypeLevel`; `Unknown` never enters the kernel;
- `space` is a reading used by the kernel/erasure pass; source-level type positions contain only
  types. The implementation currently uses the binary `SortSpace = {Data, Proof}`
  (`src/frontend/core/types/eval/dependent_types.rs`); the three-valued reading and template
  registration points migrate in the implementation round under §5.10, with `TypeFamilyExport`
  remaining the sole registration point.

### 5.2 Π/Σ Rules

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
Π/records/inductive families are upper bounds over parameter and field levels (`Type_max`).

**Records/Σ**:

```text
Γ ⊢ A_0 : Type_i    Γ, f_0:A_0 ⊢ A_1 : Type_j    ...
──────────────────────────────────────────────────
Γ ⊢ { f_0: A_0, f_1: A_1, ... } : Type_max(...)
```

- Field types form a **telescope**: `A_k` may reference `f_0..f_{k-1}`;
- Constructor arguments follow data-field order; proof fields and type-level fields are omitted from
  source-level constructor arguments (the rule from RFC-027 §14.2 is retained);
- Projection `p.f_k : A_k[p.f_0..p.f_{k-1}]`;
- η (record): optional; v1 supports η only for single-field records/Σ, while η for multi-field
  records is deferred (§5.4);
- A record may be Data, Proof, or TypeLevel; all fields of a Proof record are erased, and its
  elimination target is limited to Proof/TypeLevel; a TypeLevel record is erased entirely; proof
  irrelevance applies only to Proof.

**Σ elimination restrictions**: `Sigma` is Data and may be projected; `Exists` is Proof, and the
witness may only be eliminated within Proof space (it may be bound, but projecting it as data is
rejected). The two have the same payload shape but different usage readings, distinguished by the
declaration's registered space template.

### 5.3 Inductive Families

**Declaration**:

```text
D : (p_0 : P_0) -> ... -> (p_n : P_n) -> Type
D = { c_0 : (a_0_0 : A_0_0) -> ... -> D(indices_0),
      c_1 : ... }
```

- All head parameters `p_i` are treated as **indices** (a uniform index is what is usually called a
  parameter); authors need not distinguish parameters from indices; the cost is that the motive must
  abstract all head parameters (see “Recursor”). The recursor instantiates uniform parameters as
  parameters; see the uniform-parameter item under “Recursor”;
- Each field `c_j` is a constructor: its return type is an application of `D` at some index
  expression; the index expression may reference head parameters, constructor free variables, and
  constructor arguments;
- Free variables not bound in constructor fields (such as `k`) are implicitly universally
  quantified; when a constructor is applied, they are unified from the indices;
- A non-constructor field (a return type that is not an application of `D`) ⇒ the entire declaration
  is a record (all-or-nothing, retaining RFC-010's decision);
- Constructor names are type-qualified (`Vec(Int,3).cons`), retaining RFC-010's type-qualified form;
- Proof fields and type-level fields of constructors are omitted from source-level constructor
  arguments, consistent with records (§5.2).

**Validity** (`Γ ⊢ D ok`):

1. **Universe**: the level of every field type is ≤ the level of D; D's level is the upper bound
   over head-parameter/constructor-argument levels;
2. **Strict positivity**: `D` must not occur in a **negative position** in a constructor argument
   type; v1 accepts `D` as a direct construction in an argument type (`D(...)`), or in a strictly
   positive container (the codomain of a Π, a strictly positive record/inductive-family field); `D`
   must not occur in its own index expressions; nested/higher-order occurrences are deferred and
   conservatively rejected, at the cost of completeness;
3. **Constructor return**: the return type must be an application of `D`; free variables in an index
   expression must be head parameters, constructor arguments, or constructor free index variables
   (the `k` in `Fin.fzero` is the latter);
4. **Distinguishability**: constructors are distinguished by name/index; index unification is
   limited to first-order constructor forms (`0`, `Nat.succ(k)`, variables, and reducible
   `add`/`mul`).

**Recursor**: every inductive family generates `D.rec`. Given constructor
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

- **Case arguments = constructor arguments + one induction hypothesis per recursive field**
  (`ih_k`); proofs such as `append` preserving length rely on `ih_k` to induct over `n`, and without
  it there is no way to induct over `n`;
- **Uniform-parameter instantiation**: if every constructor's p-th result index is exactly its p-th
  binding, then head parameter p is uniquely determined by the eliminated term's index; the recursor
  first instantiates these bindings from that index and then abstracts over the remaining indices
  and the eliminated value. Without this step, the `nil` branch of `Vec.append` would have to use
  `ys : Vec(T,m)` as `Vec(T′,m)`, and proofs depending on parameters could not pass the kernel;
- **ι**:
  `D.rec motive case_0.. (c_j a_0..a_m) ≡ case_j a_0..a_m (D.rec motive case_0.. a_k)_{k ∈ R_j}`—the
  induction-hypothesis positions are filled by recursive calls;
- **Motive result level**: `Type_k` is arbitrary (predicative MLTT permits large elimination from
  small inductive families); D's level is the upper bound over head-parameter and
  constructor-argument levels (§4.5); an unsolvable level constraint produces “universe
  inconsistency”;
- **Elimination target**: when `D` is Data, the motive result may have any space; when `D` is Proof
  or TypeLevel, the motive result is limited to Proof or TypeLevel; when `D` is Proof, **large
  elimination (motive result `Type`) is permitted only for families satisfying the
  singleton-elimination criterion** (§5.7);
- `Never` (zero constructors) and `Void` (one constructor with no fields) both satisfy the
  singleton-elimination criterion and permit elimination into any space;
- Coverage checking is performed by elaboration; the kernel checks only the types of recursor terms.
  The coverage checker is outside the TCB: if it misses a case, the generated recursor term lacks an
  argument or has the wrong type, and the kernel rejects it (§5.11).

**Pattern matching**: source-level `match` is compiled by elaboration into a recursor; index
refinement (`n = Nat.succ(k)`) is produced by unification; impossible cases (such as `cons` for
`Vec(T,0)`) are generated through index disjointness/`Never` elimination, so the source needs no
`absurd`/`impossible` keyword.

**Inductive-family examples** (type-checking points):

- `Vec(T,3).cons(h, t)`: the result index `Nat.succ(k)=3` ⇒ `k=2`; `t: Vec(T,2)`; the constructor
  arguments are `head:T, tail:Vec(T,2)`; it passes.
- `Vec(T,0).cons(h, t)`: `Nat.succ(k)=0` has no solution ⇒ the constructor is unavailable; report
  “index mismatch” + both indices.
- `head(v: Vec(T, Nat.succ(n)))`: the index `0` of `nil` is disjoint from `Nat.succ(n)` ⇒
  impossible; `cons` is available; the motive generates only the cons case.
- `refl` for `Eq`: `Eq(T,a,a)`; it can be constructed for `Eq(T,a,b)` only when `b=a`; the motive of
  `J` reduces to `motive(a, refl)` in the `refl` case.
- The `rec` for `Exists`/`Or`/`Le` may eliminate only into Proof: when the motive result is `Type`,
  the kernel rejects it under the singleton-elimination criterion (the witness of `Exists` is a
  field; `Or`/`Le` have two constructors; §5.7);
- When P/Q are Proof, all fields of `And(P,Q)` are in Proof space, its sole constructor is `pair`,
  and the singleton-elimination criterion permits it; when P/Q are Data, `And` is a Data family and
  the criterion does not apply.

### 5.4 Definitional Equality

```text
t ≡ u  ::=  α | β | δ | ι | η | proof-irrelevance
```

- **β**: lambda application;
- **δ**: unfolding **total/transparent** definitions; partial/opaque definitions remain opaque
  (§5.5);
- **ι**: recursor computation on constructors;
- **η**: function extensionality; optional for Σ/single-field records; η for multi-field records is
  deferred;
- **proof irrelevance** (already ruled, Q2): if `Γ ⊢ T : Proof`, any two terms of that type are
  definitionally equal; `TypeLevel` is excluded (`Nat` and `Bool` remain distinguishable as type
  values). The guard condition is the `space` reading;
- **Proof irrelevance paired with large elimination**: proof irrelevance makes residents of Proof
  types indistinguishable; large elimination of a Proof family (motive result `Type`) additionally
  requires the **singleton-elimination criterion** (§5.7). Under proof irrelevance, `Or` is
  semantically a singleton but has two constructors, so the criterion rejects large elimination; the
  witness of `Exists` is a field and cannot be recovered from the index, so the criterion rejects
  it; when P/Q are Proof, all fields of `And(P,Q)` are Proof, so the criterion permits it. Without
  this rule, definitional equality of two `pack` terms in `Exists(Nat, P)` would imply `Bool ≡ Nat`;
- **K** (the uniqueness/reflection elimination for `Eq`) follows the registered-axiom route (Q11).

**Normalization**:

- The kernel uses NBE/WHNF + lazy δ; fuel is only a defensive mechanism;
- Strong normalization of transparent fragments is expected to follow the standard MLTT/CoC results,
  provided this rule set (proof irrelevance + singleton-elimination criterion + cumulative
  universes + inductive-family ι) remains self-consistent; this property is deferred to subsequent
  formalization and auditing;
- Exhausting fuel causes type checking to fail with `Unproven`;
- Partial definitions remain opaque; their equalities may be used only through axioms/contracts
  (§5.5).

### 5.5 Termination and Partiality

**The core accepts only structural recursion**:

- The recursor `D.rec` is the sole recursive construct; it descends by constructors;
- `fix` occurs only on the program side and is opaque to the kernel; the core syntax for
  proofs/types contains only recursors;
- The termination checker therefore remains outside the TCB: if elaboration passes non-structural
  recursion off as a recursor, the generated term has the wrong type (the case signature does not
  match the motive instance), and the kernel rejects it; elaboration's termination heuristics
  determine only **which source programs are accepted**, while kernel reliability follows from
  “accept only recursors + kernel positivity checks” (§5.11).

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
- Equations of `partial` definitions remain opaque; using one in a proof requires registering it as
  an axiom/contract (trust surface, §5.11);
- **Opaque constants are axioms**: partial/opaque definitions are unproved axioms to the kernel;
  entering `signature` requires registering an id, proposition, and hash, and they use the same
  audit path as user axioms; an unregistered opaque constant cannot be referenced in a proof term,
  and the kernel reports “unregistered constant”;
- The semantics/resources of runtime `fix` are handled by RFC-039's execution layer.

**Mutual recursion/well-founded recursion**: v1 supports only structural recursion + a single-family
recursor; mutual-recursion SCCs, `Acc`-based well-founded recursion, and measure composition are
deferred (Q7).

### 5.6 Elaboration

**Bidirectional checking**: `check(Γ, t, T)` / `infer(Γ, t)`; metavariables, unification, and occurs
checks; type parameters are inserted implicitly, explicit type arguments are explicit Π
applications; ordinary value parameters are explicit.

**Universes**:

- `Type` expands to a fresh level metavar; level constraints (`i ≤ j`) are collected, solved, and
  generalized;
- If unsolvable ⇒ “universe inconsistency” + a minimal cycle; `Type: Type` is rejected at the same
  level;
- Level syntax remains implicit (Q1); when needed, internal attributes/library annotations are used,
  while the source remains clean.

**Index unification**:

- First-order and constructor-form; `Nat.succ`/`0`/variables/reducible `add`/`mul`;
- The unification scope is limited to constructor forms; `k + 1` is written as `Nat.succ(k)`;
- If undecidable/ambiguous ⇒ report “cannot infer index” + expected/actual + a suggestion to write
  the constructor form explicitly;
- Index-unification failure is a type error (the E1002 family); `Unproven` is used only for failed
  proof obligations.

**Implicit parameters**:

- Type parameters (kind `Type`) are implicit;
- Constructor free index variables are implicit;
- Ordinary function value parameters are explicit by default; the old q=0 “call-site evidence” is
  replaced by the kernel's proof obligations (the q amendment in this section);
- On inference failure, report “cannot infer implicit parameter” + candidates + an explicit form;

**Amendment to q** (relative to RFC-011 §4.1):

- q is an **erasure/ownership reading**: `q=0` means the binding is erased from the runtime layout;
  `q=1/ω` means it is retained (Move/Dup are specified in RFC-009);
- q is determined by use analysis/the erasure pass; the condition for `q=0` is that neither runtime
  computation nor layout needs the value; otherwise `q=1/ω` is used;
- The old “type-position reference ⇒ q=0” strength declaration is **retired**; a type-position
  reference now indicates only type dependence;
- The old “four-source call-site evidence” requirement for the **type-checking** obligation of q=0
  is retired; proof obligations for `Assert`/propositions are handled by the kernel/027's dispatch;
- The singleton/pinning rule for `n: N` is independent of q: it remains a singleton type and is
  checked under RFC-011 §4.1; this amendment retires only the requirement that “an ordinary value
  parameter must have q=0 because it is referenced in a type position, together with four-source
  evidence”;
- **Registration point and cross-module propagation**: q's registration point moves from the
  strength declaration in the signature (currently `ast::Param.quantity`) to the result of
  erasure/use analysis; exported function signatures must carry q for every parameter, otherwise the
  call site's argument view and the implementation header's binding view cannot be derived (RFC-011
  §4.1);
- **Derived views and diagnostic codes**: the “call-site argument view / implementation-header
  binding view” and the counting rules for E1011 and E1112 in RFC-011 §4.1 now take erased q as
  input;
- **RFC-009 wiring**: the statement “q=0 is driven by RFC-011 §4.1's strength declaration” is
  amended in the same commit (§8.2, §10.3);
- Existing accepted programs remain valid: they already used q=0 values only in type positions or
  had compile-time evidence; the new rule turns “type-position reference plus runtime use” from an
  error into a legal case (Class D relaxation).

**Boundary of `n: N`**:

- When `N` is a compile-time value, `n: N` remains a singleton type (pinned); the value may be used
  at runtime and may be erased/constant-folded;
- When `N` is a runtime value, v1 keeps `n: N` restricted to compile time: report an error and
  suggest `(n: Nat)` + an equality proposition; runtime singletons are Q4;
- This boundary preserves the compatibility surface of the ruling on issue #529, while ordinary
  dependent types remain available.

**Errors**: §5.12.

### 5.7 Erasure and Runtime Representation

**Objects erased**:

| Object                                     | Compile time           | Runtime                                                             |
| ------------------------------------------ | ---------------------- | ------------------------------------------------------------------- |
| Types/universes/indices                    | Checking/normalization | Erased                                                              |
| Proof terms (space=Proof)                  | Kernel checking        | Completely erased                                                   |
| Type-level terms (space=TypeLevel)         | Checking/normalization | Completely erased (proof irrelevance applies only to Proof)         |
| Proof fields (records/constructors)        | Proposition/evidence   | Erased; source-level constructor arguments contain only data fields |
| `q=0` bindings                             | Type/evidence          | Erased                                                              |
| Data fields/data constructors              | Type/layout            | Retained                                                            |
| Dependent data fields (`snd: B(fst)` in Σ) | Type dependence        | The witness/data is retained as needed                              |

**Discipline**:

- **Elimination matrix**: `Data` may eliminate into any space (data may be used in proofs);
  `TypeLevel` may eliminate into `TypeLevel` or `Proof`; `Proof` may eliminate into `Proof`, while
  large elimination into `TypeLevel` is constrained by the singleton-elimination criterion below;
  elimination of `Proof`/`TypeLevel` must not generate `Data` (except `Never` and `Void`);
- **Singleton-elimination criterion (large elimination of Proof families)**: when `D` is in Proof
  space, a recursor whose motive result is `Type` is available only if `D` satisfies the following
  condition—**at most one constructor, and every non-Proof field can be recovered from the index
  (elimination introduces no new information)**. Satisfying families include `Eq` (sole constructor
  `refl`, no fields), `Void`, `Never`, `Acc` (the constructor field is a function returning `Acc`,
  and `x` is an index), `And` when P/Q are Proof (sole constructor `pair`, with all fields in Proof
  space), and `ExistsI` (the witness is in the index, and constructor field `p` is in Proof space).
  Families that do not satisfy it include `Exists` (the witness is a field and cannot be recovered
  from the index), `Or` (two constructors), and `Le` (two constructors); these may eliminate only
  into `Proof`;
- **Why this must be tightened**: proof irrelevance makes any two `pack` terms in `Exists(Nat, P)`
  definitionally equal. If large elimination into `Type` were also permitted, then
  `F (pack 0 _) ≡ F (pack 1 _)` would yield `Bool ≡ Nat` (§5.4). Downgrading proof irrelevance to a
  propositional axiom does not close the hole either: `cong F` yields `Eq(Type, Bool, Nat)`, while
  `Bool = Nat` is refutable in MLTT (take the inverse function `e⁻¹ : Nat -> Bool`;
  `0`/`succ 0`/`succ (succ 0)` map into two different values, the pigeonhole principle gives `i ≠ j`
  but `e⁻¹ i = e⁻¹ j`, and injectivity of `e` then gives `i = j`). Lean 4 and Coq likewise permit
  large elimination from `Prop` only under a singleton-elimination criterion;
- **Precise form of the criterion and `Acc`**: the criterion is “elimination introduces no new
  information.” The standard constructor of `Acc` is `acc : (∀ y, r y x -> Acc r y) -> Acc r x`; `x`
  is an index, and the constructor field is a function returning `Acc` (Proof), so elimination
  introduces no new data information and `Acc.rec` may perform large elimination safely (Lean 4 uses
  it to support well-founded recursion). The `w` of `Exists` is a field and cannot be recovered from
  the index, so elimination extracts data from an irrelevant proof. Under proof irrelevance,
  `Or`/`Le` are semantically singletons, but they have two constructors and therefore fail the
  singleton-elimination criterion; the criterion examines constructor shape and index
  recoverability. v1 implements only structural recursion (Q7), but the criterion is written
  precisely to leave room for Q7's well-founded recursion;
- **Record/constructor fields**: proof fields and type-level fields are erased field by field
  according to `space`; proof fields in Data records are absent from the runtime layout (RFC-027
  §14.6 is retained);
- **Singletons/indices**: the runtime representation of `Vec` is a tagged list, and its length index
  is erased; if the `n` of `Array(T,n)` is used for layout, it takes `q=1/ω`; if used only for
  types, it is erased;
- **Singletons/`n: N`**: v1's compile-time singleton types retain the existing representation (the
  value is a literal/constant);
- **Code generation**: core → erased IR; constructor tags + data fields; index refinement in `match`
  is completed at compile time, while runtime dispatch is by tag only; proof arguments are erased at
  call sites;
- **Trust boundary**: the erasure pass is a trust surface for code generation; an erasure error
  causes incorrect runtime behavior but does not affect the kernel's logical conclusions; erasure
  correctness relies on testing and auditing.

### 5.8 Interface with the RFC-027 Kernel, Certificates, and SMT

**Kernel entry point**:

```text
Kernel::check(Γ, term, type, signature) -> Result<(), CheckError>
```

- `Γ` is the real type context; assumptions are variables; Γ comes only from the real type context
  (path conditions are materialized by elaboration into Proof variables in Γ, §5.1); `Assumption` is
  a variable reference;
- `signature` provides axioms/external lemmas/rules/libraries; axioms and opaque constants must be
  registered, hashed, and auditable (§5.5);
- `check` is a pure function that performs only rule checking; exhausting fuel causes
  failure/`Unproven`;
- Design blueprint §4.9 originally wrote `Kernel::check(signature, proof_term, proposition, Γ)`;
  that section notes that the parameter order follows RFC-011c, so this document uses
  `(Γ, term, type, signature)`.

**Relationship with `Certificate`**:

- Internal proofs use proof terms; `Certificate`/`ProofStep` remain for external lemma/axiom
  libraries (SMT adapters and tactic-produced lemmas);
- An external lemma is a `lemma(id)` constant; its proposition is in `signature`; its evidence is
  either a core proof term (checked recursively) or an external certificate (replayed under
  registered rules);
- The sole exit for `Proved` is successful `check`; the three-valued `CheckVerdict` remains in the
  orchestration layer (the implementation-side `ProofResult = Result<(), ProofFailure>` is binary,
  and the risk of coexistence is unified through an RFC-027 amendment; design blueprint §9.2
  registers it);
- `unsat` provides only a candidate; a `sat` model must be converted into a kernel-checkable
  counterexample/certificate before it becomes `Disproved` (RFC-027 §8 is retained);
- SMT adapters produce proof terms/lemmas/certificates; `unsat` for an unregistered theory must not
  enter `Proved` (RFC-027 §8.3 is retained).

**Amendments to existing RFCs** (the sole authoritative table of clauses; §10.3 lists only the rules
added/removed by this document):

| Clause                         | Current state                                                                              | 011c                                                                                                                                                                                                                                           |
| ------------------------------ | ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check`             | Three arguments + certificate steps                                                        | Four arguments `(Γ, term, type, signature)`; proof terms are primary, and certificates are used for external lemmas; this is the same set of parameters as design blueprint §4.9                                                               |
| §4.1 `SortSpace`               | Per-family `space` in signatures                                                           | `space` becomes a type judgment + a declaration-registered space template; records/Π are computed structurally, and inductive families are instantiated from templates; the value domain expands from two values to three (adding `TypeLevel`) |
| §4.2 `ProofStep.context`       | The certificate carries Γ                                                                  | Removed; assumptions may come only from the real Γ, and path conditions are materialized by elaboration into Proof variables in Γ                                                                                                              |
| §4.3 Proof functions           | `ExplicitProof(AstNodeId)`                                                                 | Proof terms; checked directly by the kernel                                                                                                                                                                                                    |
| §13 Erasure                    | Certificate erasure + witness erasure                                                      | Same discipline, extended to type/index/Proof elimination restrictions (including the singleton-elimination criterion)                                                                                                                         |
| §14 Σ                          | Restricted Σ over evidence fields                                                          | Complete dependent records; data/proof fields are erased according to space                                                                                                                                                                    |
| RFC-010 Variant decision       | All fields return `Self`                                                                   | Generalized to “return any instance of the family”; `Self` is a special case                                                                                                                                                                   |
| RFC-010 Inference discipline   | Types are self-contained; no new inference rules; expected positions flow in one direction | Adds first-order index unification, allowing index variables to be inferred backward from expected/argument types; the self-contained typing of type-qualified constructors is retained (§4.4)                                                 |
| RFC-010 Bare-name constructors | Type-qualified; no bare names                                                              | Retains the type-qualified form                                                                                                                                                                                                                |
| RFC-011 §4.1 q                 | Type-position reference ⇒ q=0 + four-source call-site evidence                             | q becomes an erasure/ownership reading; evidence obligations are handled by the kernel; the `n: N` pinning rule is retained                                                                                                                    |
| RFC-011 §4.1 Derived views     | Two views + E1011/E1112 counted by q                                                       | Now take erased q as input (§5.6)                                                                                                                                                                                                              |
| RFC-011 §1.4 Explicit filling  | Explicit type arguments                                                                    | Retained: explicit type argument = explicit Π application                                                                                                                                                                                      |
| RFC-009 §Quantifier wiring     | q=0 is driven by RFC-011 §4.1's strength declaration                                       | Now driven by erasure/use analysis (§5.6)                                                                                                                                                                                                      |
| RFC-039 Stage contract         | Exhaustive enumeration of 12 stages                                                        | Adds candidate stages `CoreElaboration`/`CoreCheck`; equivalence criteria use the union of C1–C6 from 03                                                                                                                                       |
| The ruling on issue #529       | Type positions accept only compile-time values                                             | Overturned (ordinary bindings and type families); compile-time semantics of `n: N` are retained                                                                                                                                                |

### 5.9 Interface with 027c's Program Logic

011c provides only the **meta-logic**: Π/Σ/inductive families/universes/proof terms/erasure. 027c
provides the **program logic**:

- States, heaps, resources, observational/trace equivalence, Hoare triples, and the semantics of
  `impl ≡ ref`;
- The representation of programs as terms (deep embedding or semantic functions) is determined by
  027c;
- 011c guarantees that 027c can express the required types: `State` records, the `Hoare` type
  family, `forall`/`exists`, equality, and induction;
- 027c's proof obligations enter the same kernel; there is only one proof checker, the kernel.

**Boundary**: the concrete types of `State`/`Hoare`/`Program` are defined by 027c; 011c guarantees
only that they can be represented using Π/Σ/inductive families. The 027c draft is pending (design
blueprint P0-02); this document's value-dependent quantifier capability assumes 027c's semantic
objects as its acceptance premise.

### 5.10 Migration from HM/`MonoType`/Monomorphization

**Target architecture**: one core, one semantics.

- Add a core layer: `Term`/`Type`/`Context`/`Kernel`/`Elab`; place it between the frontend and IR
  according to RFC-039's four layers;
- Source → core: elaboration; core → IR: erasure/monomorphization/lowering;
- Existing HM/`MonoType` becomes an **elaboration strategy and degraded representation**, while core
  provides the sole semantics; there is a single criterion (when HM accepts but core rejects, report
  according to core);
- `DepFn` is a dormant seed; core's `Π` is the authoritative representation; `MonoType::DepFn` is
  only a degraded signature after erasure;
- `Refined` becomes a refinement layer (predicate + proof fields); `Struct` is extended to dependent
  records; `Enum` is extended to inductive families;
- Monomorphization: type parameters/indices are erased; q=0 is specialized; data layout uses the
  erased type; core semantics are retained;
- **Migration period**: declarations not yet moved to core use the legacy path and are explicitly
  marked; a given set of declarations uses only one path; verification-related declarations must use
  core; the goal is to remove the legacy path in P2/P3;
- **Core and runtime code share one source**: core serves as the language for both verification and
  execution; a “second verification-only language” would cause accepted code and runtime code to
  diverge;
- **Equivalence criterion**: introduction of the core layer uses the union of C1–C6 from
  [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md)—existing accepted programs not
  classified as inductive families retain a zero-drift normalized-IR snapshot and corpus
  differential; affected programs are registered as Class D and their baselines regenerated in the
  same commit, and the core → IR erasure path enters the C4 (IR shape) and C2 (orchestration)
  criterion surfaces.

### 5.11 Trusted Computing Base (TCB)

**Trust structure**:

| Layer                         | Contents                                                                                                           | Rationale for trust                                               | Failure consequence                                                  |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------- | -------------------------------------------------------------------- |
| TCB-0 Kernel                  | Type checking, definitional equality, universes, positivity, space, elimination restrictions                       | Small, pure, auditable; rule tests/mutation testing               | A false proof is accepted (logical unreliability)                    |
| TCB-1 Signatures/Axioms       | Prelude, `Eq`/`Le`/`Acc`, classical axioms, SMT lemmas, external certificate rules                                 | Explicit registration, hashing, auditing; fewer axioms are better | A false axiom makes the logic unreliable                             |
| TCB-2 Elaborator              | Source → core translation (including implicit parameters, index unification, coverage, and termination heuristics) | Auditing/testing; the kernel checks the core terms it produces    | Source-level meaning is mistranslated (not detectable by the kernel) |
| TCB-3 Erasure/Code generation | Core → IR/machine code                                                                                             | Testing/auditing; affects runtime behavior only                   | Incorrect runtime behavior; `Proved` still exits through the kernel  |

Producers (SMT/tactics/proof search) are outside the TCB: they submit only candidates; a certificate
affects `Proved` only after passing the kernel.

**Honest declaration**:

- The numbering uses TCB-0..TCB-3; producers are outside the TCB, and this numbering is independent
  of RFC-039's four layers L1–L4 (compiler-stage divisions);
- Kernel consistency, strong normalization, and correctness are deferred to subsequent formalization
  and auditing; this document follows standard MLTT/CoC rules and additionally introduces the
  combination of “proof irrelevance + singleton-elimination criterion”;
- The kernel's `space` registrations, prelude axioms, and positivity/universe checks are trust
  surfaces: the correctness of registration and rule implementation determines reliability;
- The elaborator is a trust surface for **source-level meaning**: what the kernel guarantees is that
  “the produced core term has that core type”; correspondence between the core term and the author's
  source program is the elaborator's audited responsibility, an assumption of trust similar to Lean;
- Erasure/code generation is a trust surface for runtime correctness; logical reliability and
  compiler correctness are separate;
- The scope of “similar to Lean 4” is the trust structure (small kernel + proof term +
  certificates + producers outside the TCB); maturity, performance, and ecosystem remain subsequent
  work.

**Measures to reduce the trust surface**:

- Test every kernel rule; conduct adversarial testing (false proofs, universe paradoxes, negative
  induction, nonterminating proofs, forged certificates, `unsat` without a certificate, large
  elimination from Proof families such as `Exists`/`Or`/`Le` into `Type`);
- Mutation testing: removing any check must make the corresponding test fail;
- Register/hash/audit axioms; separate the prelude from user libraries;
- Separate the elaborator from the kernel; the kernel can independently execute hand-written core
  terms;
- Review the rule budget after every stage (X-06 in design blueprint §10.0).

### 5.12 Diagnostics

Every error category provides “the general rule violated + a minimal counterexample + a fix.”
Categories:

| Category                    | Shape                                   | Example                                                       |
| --------------------------- | --------------------------------------- | ------------------------------------------------------------- |
| Type mismatch               | Expected/actual + location              | `Expected Vec(Int, 2), found Vec(Int, 1)`                     |
| Index mismatch              | Two indices + unification failure point | `Nat.succ(k) = 0 has no solution`                             |
| Cannot infer implicit       | Candidates + explicit form              | `Cannot infer k; write Nat.succ(...)`                         |
| Universe inconsistency      | Level constraints + minimal cycle       | `i ≤ j ≤ i on Type_i`                                         |
| Positivity violation        | Constructor/field + negative position   | `Vec occurs to the left of an arrow`                          |
| Nontermination/opacity      | Definition + reason                     | `partial definition cannot be unfolded in a proof`            |
| Proof failure               | Proposition + reason + missing evidence | `Unproven: ...; provide a proof function`                     |
| Erasure restriction         | Proof elimination into Data             | `cannot eliminate Eq into Int`                                |
| Large-elimination violation | Family + constructor count/field space  | `Exists witness is a field; cannot recover it from the index` |
| Cannot determine space      | Type variable + expected reading        | `cannot determine space of P; instantiate or annotate`        |

Code table: type mismatch reuses E1002, refinement violation reuses E4018, and the general
`Unproven` reuses E4023. Dedicated codes for index mismatch, cannot-infer-implicit, universe
inconsistency, positivity violation, nontermination/opacity, large-elimination violation, erasure
restriction, and cannot-determine-space are registered during the implementation round under
RFC-013's code-allocation rules (new codes are allocated according to their actual trigger surface
and registered before use). This document does not reserve code numbers.

## 6. Trade-offs

### 6.1 Advantages

- **Expressivity**: 027c's value-dependent quantifiers, `Vec`/`Eq`/`Fin`/`Le`, and program relations
  can all be expressed;
- **Trustworthiness**: small kernel + proof terms + producers outside the TCB; the sole exit for
  `Proved` is the kernel's `check`;
- **Unification**: types/propositions/proofs/programs use one set of terms; keywords and the
  specification syntax set remain unchanged; Σ/inductive families reuse existing record/variant
  rules;
- **Compatibility**: the old q=0 subset is a special case; `n: N` is retained; existing accepted
  programs not classified as inductive families retain their behavior;
- **Evolvability**: elaboration/coverage/termination/SMT are replaceable producers; kernel rules
  remain stable.

### 6.2 Disadvantages

- **Research-grade engineering**: elaboration, definitional equality, universes, inductive families,
  erasure, performance, and error messages;
- **Larger kernel**: dependent type checker + universes/positivity/erasure + axiom library; high
  audit cost;
- **Migration risk**: coexistence of HM/`MonoType`/monomorphization and core creates dual semantics
  during migration; the constraint is that “a given set of declarations uses only one path”;
- **Learning cost**: inductive families/index unification/universes are advanced rules; the basic
  specification surface remains unchanged, but library authors must master them;
- **Maturity gap**: formal proofs and Lean's ecosystem/performance remain future work; this document
  completes only the alignment of trust structures.
- **Restricted large elimination**: large elimination of Proof families is permitted only for
  families satisfying the singleton-elimination criterion (§5.7); type-level elimination of
  `Exists`/`Or`/`Le` must instead use indices + `Eq` constraints or the indexed form `ExistsI`
  (§4.6); `And(P,Q)` is permitted when P/Q are Proof;

### 6.3 Risk Mitigation

- Separate the kernel from the elaborator; test the kernel independently;
- Start with a small core (Π/Σ/Nat/Eq/`Vec`) + a prototype, then expand;
- Explicitly mark `legacy` during migration; verification declarations must use core;
- Review the rule budget; prioritize error messages;
- Audit axioms/space registrations; use mutation testing; include the singleton-elimination
  criterion in kernel rule tests;
- Defer performance work until correctness is established.

## 7. Alternatives

| Alternative                     | Approach                                                                        | Boundary                                                                                                  |
| ------------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Retain the ruling on #529       | Types depend only on compile-time values + shallow verification-layer embedding | Expressive range is limited to type families over compile-time constants; proofs remain certificate steps |
| Singleton types (route 1)       | `n: N` singleton + value-level witness                                          | Expressive range is limited to singleton dependence; `Vec(n)`/inductive families are outside the range    |
| Existential packaging (route 2) | `Vec` packages length into a value                                              | Length enters the value; the type layer loses its length guarantee                                        |
| New top-level RFC-040           | Start a separate core RFC                                                       | Overlaps authoritatively with 011; design blueprint D9 has ruled in favor of 011c                         |
| External proof assistants       | Export to Coq/Lean                                                              | Two languages/toolchains; accepted code and proofs diverge                                                |
| Library encoding only           | Simulate dependent types with records/functions                                 | Lacks inductive families/universes/erasure discipline; the kernel has no way to check proof terms         |

## 8. Implementation Strategy

### 8.1 Stages

| Stage | Contents                                                                                                                      | Deliverables                                                          |
| ----- | ----------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| A0    | Core terms/judgments/contexts; kernel prototype for hand-written core terms (Π/Σ/Nat/Eq)                                      | Independently executable kernel + rule tests                          |
| A1    | Inductive families/recursors/positivity/index unification/coverage                                                            | `Vec`/`Fin`/`Le` pass                                                 |
| A2    | Elaboration (bidirectional/metavariables/universes/implicit parameters/q amendment)                                           | Existing surface subset → core                                        |
| A3    | Erasure/code generation/runtime representation                                                                                | End-to-end `Vec`/`append` (including length-preservation proof terms) |
| A4    | Migration of HM/`MonoType`/monomorphization; legacy isolation                                                                 | One path per declaration                                              |
| B     | Basic usability (generic constraints/record patterns); placement of GAT/conditional types/type families/Σ is covered in §4.10 | B-01..B-05 (design blueprint §10.0)                                   |
| C     | Verification prototype (obligations/kernel skeleton/three rules/type-leak)                                                    | C-01..C-04 (design blueprint §10.0)                                   |

A0–A4 correspond to A-01..A-10 in design blueprint §10.0 (P0.5/P0.6): A0 ≈ A-01..A-03, A1 ≈
A-07/A-09, A2 ≈ A-04, A3 ≈ A-08, A4 ≈ A-05. The identifiers B-01..B-05, C-01..C-04, and X-06
likewise come from design blueprint §10.0.

### 8.2 Dependencies

- Depends on RFC-010's declarations/variants/pattern syntax; 011c requires an **extensible
  amendment** to RFC-010: `Self` → family instances (`Self` remains a special case); constructor
  applications add first-order index unification, allowing index variables to be inferred backward
  from expected/argument types; the self-contained typing of type-qualified constructors is
  retained, and the remaining one-directional inference rules are amended as listed in the table in
  §5.8 (§4.4);
- Depends on RFC-011's q/value dependence/generics; 011c requires amendments to RFC-011 §4.1's q
  rules and derived-view/E1011/E1112 counting rules (§5.6); §1.4 explicit filling is retained;
- Depends on RFC-027's kernel/signatures/certificates/`Assert`; 011c requires amendments to 027's
  `check` signature, `space` (two values to three + templates), `ProofStep.context`, and the naming
  of `CheckVerdict` (§5.8);
- Depends on RFC-039's stages/obligation ledger/caching; adds candidate stages
  `CoreElaboration`/`CoreCheck`, with equivalence criteria using the union of C1–C6 from 03 (§5.10);
- Same batch as 027c: 011c provides the core and 027c provides program logic; the 027c draft is
  pending (design blueprint P0-02), and review of this document is prerequisite to drafting 027c;
- With RFC-009/009a: q/ownership/resources are wired into the erasure and borrowing layers, while
  the core type rules retain only the q reading; the statement in RFC-009 §Quantifier wiring is
  amended in the same commit (§5.6).

### 8.3 Risks

| Risk                                                              | Impact                                               | Mitigation                                                                                                                                                                            |
| ----------------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dual semantics (HM vs core)                                       | Two sets of conclusions for the same program         | One path per declaration; explicit legacy marking; verification must use core                                                                                                         |
| Elaborator complexity                                             | Error messages/performance/acceptance rate           | Start with a small core; bidirectional checking + metavariables; test corpus; errors first                                                                                            |
| Index unification/coverage                                        | False rejection/undecidability                       | First-order constructor forms; conservative rejection; kernel backstop                                                                                                                |
| Universe inference                                                | Unsolvability/performance                            | Level metavars + constraints; conservative generalization; report cycles                                                                                                              |
| Erasure errors                                                    | Runtime errors                                       | Erasure-pass testing/auditing; separate logical trust                                                                                                                                 |
| Compatibility breakage                                            | Existing code behavior changes                       | Existing accepted programs not classified as inductive families retain their behavior; affected programs are registered as Class D and their baselines regenerated in the same commit |
| Performance                                                       | Slow compilation                                     | NBE/caching/incremental work deferred; prioritize correctness                                                                                                                         |
| Drift in inductive-family classification of existing declarations | Record/rejection becomes inductive family/acceptance | Scan the entire repository and std before implementation; register each Class D behavior change; regenerate baselines in the same commit                                              |
| Restricted large elimination of Proof families                    | Type-level existence/disjunction must be rewritten   | Singleton-elimination criterion; add index + `Eq` constraint alternatives to the prelude                                                                                              |

### 8.4 Acceptance and Metrics

- Kernel soundness: zero false accepts under adversarial/mutation testing; every rule has positive
  and negative examples; the adversarial list is in design blueprint §11.1, with this document
  adding the large-elimination-of-Proof-family and unknown-space categories;
- Type precision: classification failures in the type-leak audit are eliminated or registered;
- End-to-end: `Vec/append`, `head`, `Eq` symmetry/transitivity, and `Money` specifications pass
  kernel checking;
- Gates: `cargo fmt`/`clippy`/tests/docs; baselines regenerated in the same commit;
- Metrics: specification line count, automatic proof rate, verification time, and error rate; this
  section defines the acceptance metrics, and expression complexity is not among them.

## 9. Open Questions

| #   | Question                                          | Options                                    | Recommendation                                                                                                 | Decision required   |
| --- | ------------------------------------------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------------------------- | ------------------- |
| Q1  | Whether universe levels are exposed in the syntax | Implicit/explicit `Type n`                 | Implicit; retain the keyword set                                                                               | No (implementation) |
| Q2  | Proof irrelevance                                 | Kernel rule/axiom/defer                    | **Already ruled**: kernel rule + `space` guard + singleton-elimination criterion (§5.4, §5.7)                  | No (already ruled)  |
| Q3  | User-defined Proof inductive families             | Allow/prelude only                         | v1 prelude only (`And`/`Or`/`Exists`/`ExistsI` in §4.6 are prelude types); users use records/`Assert`          | Yes (scope)         |
| Q4  | Runtime singleton `n: N`                          | Compile-time restriction/runtime singleton | Compile-time restriction in v1; runtime singleton later                                                        | Yes (compatibility) |
| Q5  | q polymorphism                                    | Declaration-level q/call-site q            | Declaration-level in v1; q polymorphism later                                                                  | No (implementation) |
| Q6  | Scope of index unification                        | First order/arithmetic                     | First-order constructor forms                                                                                  | No (implementation) |
| Q7  | Mutual recursion/well-founded recursion           | Structural/`Acc`/measure                   | Structural in v1; the singleton-elimination criterion already covers `Acc` (§5.7), with the remainder deferred | Yes (scope)         |
| Q8  | Coinduction/quotients/classical logic             | Core/axiom                                 | Outside the core; register axioms                                                                              | Yes (scope)         |
| Q9  | Elaborator trust                                  | Auditing/LCF certificate                   | Auditing + kernel checking of core; LCF later                                                                  | Yes (trust surface) |
| Q10 | SMT proof format                                  | Alethe/registered rules                    | Registered rules + adapter; defined by the 027 amendment                                                       | Yes (027 scope)     |
| Q11 | K/reflection for `Eq`                             | Axiom route                                | K follows the registered-axiom route; introduce it when needed                                                 | Yes (logic)         |
| Q12 | Code generation/performance targets               | Interpreter/IR/LLVM                        | IR/interpreter first; LLVM later                                                                               | No (implementation) |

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

| Term                            | Meaning                                                                                                                                      |
| ------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| space                           | Usage reading Data/Proof/TypeLevel; controls erasure and elimination; templates are instantiated by arguments                                |
| Space template                  | Space rule registered by an inductive-family declaration: constant (`Vec`/`Eq`) or parameterized (`And`/`Or`)                                |
| Singleton-elimination criterion | At most one constructor, with every non-Proof field recoverable from the index; the condition permitting large elimination of Proof families |
| Large elimination               | A recursor whose motive result is `Type` (large elimination)                                                                                 |
| Recursor                        | An inductive family's eliminator `D.rec`; cases carry induction hypotheses for recursive fields; ι reduction                                 |
| Index unification               | Solving free index variables from the expected/argument types when applying a constructor; first-order constructor forms                     |
| Constructor free variable       | A variable not bound in a constructor field type (such as `k` in `Vec.cons`); implicitly universally quantified                              |
| Opaque constant                 | A definition kept opaque by the kernel; equivalent to an axiom and referenceable only after registration                                     |
| TCB-0..TCB-3                    | Trusted-computing-base layers: kernel / signatures / elaborator / erasure; producers are outside the TCB                                     |

The definitions of Π, Σ, inductive families, proof terms, definitional equality, erasure, and
elaboration are in design blueprint §13.1; this document registers only new terms.

### 10.3 Clause Cross-Reference with Existing RFCs

The cross-reference for the ruling on issue `#529` and the clauses of RFC-010/011/027/039/009 is in
the amendment table in §5.8; this appendix lists only the rules added and removed by this document:

| Category            | Contents                                                                                                                                          |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Added rules         | Implicit universal quantification of constructor free index variables (§4.4); space templates and three-valued readings (§5.1)                    |
| Removed restriction | Type positions accept only compile-time values (the ruling on issue #529, §2.3)                                                                   |
| Superseded clauses  | RFC-010 variant decision, RFC-010 inference discipline, RFC-011 §4.1 q and derived views, RFC-027 §4/§4.1/§4.2, RFC-009 §Quantifier wiring (§5.8) |
| Retained clauses    | `n: N` singleton pinning, explicit type arguments, `Assert`/`IsTrue`, RFC-010 type-qualified constructors (§4.7, §5.6, §5.8)                      |

### 10.4 Example Index

- `Vec`/`append`/`head`: §4.4, §4.8, §5.3;
- `Eq`/`refl`/`J`: §4.4, §5.3;
- `Fin`/`Le`: §4.4;
- `Sigma`/`Exists`/`And`/`Or`: §4.3, §4.6;
- `Money`/`TotalOptEquiv`: §4.7, §4.8;
- Projectile momentum: §4.8;
- `n: N`: §4.7, §5.6.

## 11. Lifecycle and Destination

This document is a **draft**. After review approval:

- Move it to `rfc/review/`, update the RFC index and `TRACKING.md` (generated by script);
- Review it in the same batch as 027c (the 027c draft is pending); amendments to dependent
  RFC-010/011/027/009 are applied directly in their respective bodies;
- This document states design rules in the present tense; after implementation completes, add
  implementation status and the PR;
- Clauses take effect when the RFC is accepted; SPEC is synchronized afterward; the basis chain
  points only upward (RFC → SPEC).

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
- [RFC-013 Error Code Specification](../accepted/013-error-code-specification.md) (§Code Allocation
  Rules),
  [RFC-027a Explicit Measure for Termination Checking](../accepted/027a-termination-explicit-measure.md),
  [RFC-010b Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md).
- [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md) (equivalence criteria C1–C6 and
  semantic-correction routing).
- [Design Blueprint verification.md](../../dev/design/verification.md) (§2.0 Core, §2.8 Domain
  Examples, §4.9 Kernel Form, §5.1a Rule Budget, §9.9 Carrier, §10.0 WBS Identifiers, §11.1
  Adversarial Checklist, §13.1 Terminology).
- issue #529 (three approaches to dependent types and the ruling that “type positions accept only
  compile-time values”), #535 (defeq kernel), #536 (Σ records), #603 (this document).
