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
> **Same-batch review**: Sub-RFC-027c (relational specifications, draft pending). Their division of
> labor is: 011c provides the core type theory for the language/proof terms, while 027c provides
> program logic and relational semantics.
>
> **Status**: Draft. This document defines the core rules and trust boundaries; consistency, strong
> normalization, and kernel correctness are deferred to subsequent formalization and auditing.
> Implementation proceeds along the A/B/C tracks of the design outline.

## 1. Summary

This document extends YaoXiang's type core from “HM inference + compile-time value dependencies” to
a **complete Π/Σ**: dependent functions, dependent records (Σ), inductive families, universes,
definitional equality, proof terms, elaboration, termination/positivity checking, and erasure.

The extension reuses the existing keywords and specification surface. The three existing
specification rules (`Name: Type = { ... }` for named types/type families; proofs are functions
returning proposition types; preconditions = parameter types, postconditions = return types) remain
unchanged; what changes is the **interpretation** of those rules:

- The type of an ordinary function parameter may depend on a runtime value
  (`(n: Nat) -> Vec(T, n)`), provided the value is known at runtime;
- Later fields of a record may depend on earlier fields; Σ is such a record and reuses record
  syntax;
- Function fields in variant declarations may return **any instance of a family**; this is an
  inductive family and reuses variant syntax;
- Propositions remain types and proofs remain terms; the kernel changes from a “step replayer” into
  a dependent type checker;
- `q ∈ {0, 1, ω}` is downgraded to an **erasure/ownership reading**; compile-time evidence
  obligations are replaced by the kernel's proof obligations.

The **trust structure** is similar to Lean 4: a small kernel checks core terms; elaboration,
coverage checking, termination heuristics, and SMT/tactics are producers outside the TCB; the sole
exit for `Proved` is the kernel's `check`. This document fixes that structure; maturity alignment is
deferred to subsequent work.

## 2. Motivation

### 2.1 Three limitations of the existing system

**Limitation one: types can depend only on values known at compile time.** RFC-011 §4.1 treats a
“type-position reference” as a strength declaration, yielding `q=0` (a compile-time value, erased at
runtime), after which call sites check against four sources of evidence. This design makes
`Array(T, N)` and `Matrix(T, Rows, Cols)` available, while excluding “types depending on runtime
values”: in `f(y)`, when `y` is a runtime value, the old rules can only reject the program (the
ruling in issue #529, with clauses in RFC-011 §4.1 and RFC-027 §3.4), or require the author to turn
`y` into a compile-time constant.

**Limitation two: Σ is only a restricted form of “record + evidence field.”** RFC-027 §14 already
permits record fields to reference preceding fields and uses the `space=Proof` criterion to erase
evidence fields. However, the `P` in `w: P(v)` is limited to registered proof families, and the
field type is not yet an arbitrary dependent type; the **data** portion of Σ (`snd: B(fst)`, where
`B` is a type family indexed by a runtime value) is not yet a first-class type.

**Limitation three: proofs are certificate steps or Bool executions and have not become proof
terms.** The `Certificate` in RFC-027 §4 is a transitional form: an external producer submits steps
and the kernel replays them. Its expressive range is limited to first-order derivations;
dependent-type proofs such as “for any `n`, `append` on `Vec(T, n)` preserves length” remain outside
that range; Bool proof functions are merely interpreter executions during migration, and their trust
assumptions have not been encoded in types.

### 2.2 Why a complete Π/Σ is necessary

The verification layer aims to **accept code written by AI/LLMs/humans**, using the criterion that
**the proof must be independently checkable**. This requires:

1. **Value-dependent quantifiers**: 027c's relational specifications must express
   `forall n: Nat, Vec(T, n) -> ...` and `forall s: State, {P(s)} c {Q(s)}`. These quantifiers
   exceed the expressive range of type families with only compile-time constant parameters.
2. **Proof terms**: propositions = types and proofs = terms; the kernel checks proofs by the same
   rules it uses to check `add(a, b): Int`. Certificates remain reserved for external lemma/axiom
   libraries.
3. **Inductive families**: `Vec`, `Eq`, `Fin`, `List`, and `Le` are everyday vocabulary in
   specifications and proofs; enums/records are strict subsets of them, and “length”, “index”, and
   “inductive hypothesis” remain outside their expressive range.
4. **Erasure discipline**: proofs, types, and indices are erased from the runtime layout; otherwise
   “verification” would change program behavior and make acceptance results untrustworthy.
5. **A unified term world**: types, propositions, proofs, programs, and resources share one set of
   terms; otherwise every new verification feature requires a second language (the discipline of
   RFC-027 §4).

### 2.3 Relationship to prior rulings

- **The ruling in issue #529** (clauses in RFC-011 §4.1 and RFC-027 §3.4) concluded that “types do
  not depend on runtime values”; this document overturns that conclusion. The reason is that the
  verification layer needs a complete Π/Σ, and ordinary bindings and type families must be able to
  depend on runtime values; #529 originally reserved Π/Σ as the endgame, and this document follows
  that path. The compile-time singleton semantics of `n: N` is retained (§4.7).
- **#529**: presented the three routes for dependent types (singleton/existential packaging/complete
  Π/Σ); this document takes the third route, with §7 describing the boundaries of the first two.
- **#535 / #536**: the `defeq` kernel and restricted implementation of Σ records have already
  landed; this document generalizes them to the complete form.
- **RFC-011**: 011 retains the **surface** and examples of generics/value dependencies; 011c carries
  the core. The q=0 call-site evidence in 011 §4.1 is replaced in 011c by proof obligations (§5.6),
  requiring an RFC-011 revision.
- **RFC-027**: 027 retains the three-valued `CheckVerdict`, `LogicSignature`, and producer trust
  model; 011c extends the objects checked by the kernel from `Certificate` steps to proof terms,
  while certificates remain in use for external lemma/axiom libraries (§5.8).

### 2.4 Non-goals

- The specification keyword set remains unchanged (`theorem`/`requires`/`ensures`/`Prop`/`by` and
  others are all absent);
- The verification layer and programs share the same terms and file extensions; the export pipeline
  to Coq/Lean is deferred;
- Program logic and relational semantics are carried by 027c;
- Numerical theories, arithmetic decision procedures, units, and physical libraries: the core
  provides only `Nat`/`Int` and the reductions of `add`/`mul` for indexing; widening, overflow,
  arithmetic lemmas, and field-library proofs move to `LibraryRef`/P7;
- Tactic languages, SMT proof producers, and IDEs belong to the implementation phase;
- Formal verification of the kernel and maturity alignment with Lean 4 are deferred.

## 3. Design Goals and Rule Budget

### 3.1 Goals

| Goal            | Criterion                                                                                                                                               |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Expressivity    | Can express `Vec`, `Eq`, `Fin`, `Le`, `Sigma`, and `Exists`, and prove that `append` preserves length and `head` requires non-emptiness                 |
| Trustworthiness | Small, pure, auditable kernel; the sole exit for `Proved` is the kernel; `unsat`/tactics remain outside the TCB                                         |
| Checkability    | Proofs are core terms and the kernel checks them by the rules; criteria use only core terms                                                             |
| Compatibility   | Existing valid programs not classified as inductive families retain their behavior; the old q=0 subset is a special case; `n: N` semantics are retained |
| Diagnosability  | Errors provide “general rule + minimal counterexample + fix”; see §5.12 for the shape                                                                   |
| Evolvability    | Core rules are separate from elaboration; rule changes go through an RFC; heuristics remain in elaboration                                              |

### 3.2 Rule budget

**The set of syntax rules in this document remains unchanged.** The syntax surface does two things,
and two additional elaboration/kernel rules are introduced:

1. **Generalize one existing declaration rule**: the return type of a variant field is generalized
   from “must be `Self`” to “may be any instance of the family”; this is the inductive family in
   §4.4. `Self` is a special case.
2. **Remove one restriction**: type positions may contain only compile-time values (the ruling in
   issue #529). After removal, ordinary bindings may depend on runtime values; the compile-time
   singleton semantics of `n: N` are retained.
3. **Add implicit quantification of index variables**: free variables not bound in a constructor
   field type are implicitly universally quantified as index variables, and constructor applications
   infer them through index unification (§4.4, §5.6).
4. **Add the space template rule**: the usage reading of a family application is instantiated from
   the template registered in the declaration; the `space` reading expands to
   `Data`/`Proof`/`TypeLevel` (§5.1).

The rule-budget gate is answered point by point below:

| Question                                                                            | Answer                                                                                                                                                                                                                                                                                 |
| ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Which rule was added? Which old rule was removed?                                   | Two rules were added (implicit quantification of index variables, space templates); the syntax rule set remains unchanged; the restriction that type positions allow only compile-time values was removed; q=0 call-site evidence obligations are replaced by kernel proof obligations |
| Is this merely a local desugaring of existing rules?                                | Yes: Σ = dependent record; inductive family = generalized variant rule; Π = dependent interpretation of the existing function type; one term language                                                                                                                                  |
| Can three cross-domain examples be written?                                         | Yes: §4.8 gives shopping carts (business), `Vec/append` (data structures), and projectiles (physics); the four examples in §2.8 of the design outline are written using the current syntax and serve only as background                                                                |
| What is the prediction cost for new users/AI?                                       | The basic specification surface remains stable (3 rules + 2 conventions); advanced rules (inductive families, universes, q) are isolated, so users writing business specifications need not memorize them                                                                              |
| Can errors be explained in one sentence with the general rule and a counterexample? | Yes: §5.12 gives the shape for each error class                                                                                                                                                                                                                                        |

**Known costs**:

- Research-grade engineering of the core type theory: elaboration, defeq, universes, inductive
  families, erasure, performance, and error messages are all long-term work;
- A larger kernel: dependent type checker + defeq + universes/positivity/erasure + axiom library;
- Existing HM/`MonoType`/monomorphization must be migrated; coexistence of two semantics is the
  largest risk (§8.3);
- “Complete” and “mature” are different: Lean 4's kernel has undergone years of auditing and formal
  research; this document aligns only the trust structure.

## 4. Proposal

### 4.1 A unified term world

The core has only one term language. Types, propositions, proofs, and programs are all terms; `Type`
is the universe of terms; `space` is a term's **usage reading** (Data/Proof/TypeLevel), and there is
a single universe hierarchy `Type_i`.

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

The existing function type `(x: A) -> B` is already part of the syntax; this document changes only
its interpretation:

- When `B` does not reference `x`, it is an ordinary function type;
- When `B` references `x`, `x` may also be a runtime value; `B(x)` is a dependent type;
- Type parameters `(T: Type)` remain implicit and erased; ordinary value parameters are explicit;
  explicit type arguments remain legal (`f(Int)(x)` is an explicit Π application, i.e. the explicit
  fill described in RFC-011 §1.4);
- The result type of an application `f(a)` is `B(a)`; `a` may be a runtime term;
- β/η are definitional equality rules (§5.4).

```yaoxiang
# Existing form: return type does not depend on the parameter
add: (a: Int, b: Int) -> Int = a + b

# New interpretation: return type depends on the parameter
replicate: (T: Type, n: Nat, x: T) -> Vec(T, n) = ...
```

`n` is a runtime parameter; the type of `replicate(3, x)` is `Vec(T, 3)`. The old system would
require `n` to be a compile-time constant because it appears in a type position; 011c removes that
requirement.

### 4.3 Σ: dependent records

Σ is the dependent form of a record and reuses record syntax:

```yaoxiang
Sigma: (A: Type, B: (A) -> Type) -> Type = {
    fst: A,
    snd: B(fst),
}
```

- Later fields may reference earlier fields; this generalizes the existing rule from RFC-027 §14:
  the type of `snd` is `B(fst)`, and `fst` may also be a runtime field;
- Construction: `Sigma(A, B)(a, b)`; projection: `p.fst`, `p.snd`;
- Pairing reuses record construction syntax; the `Σ` keyword remains absent;
- The tuple `(T, U)` remains unchanged;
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
be eliminated only within Proof space (the elimination restriction in §5.7). The only user-facing
path for expressing existential propositions in v1 is the prelude's `Exists`; user-defined Proof
records carrying witnesses must be registered (Q3).

### 4.4 Inductive families: generalizing the variant rule

The existing variant rule (RFC-010) requires that all fields of the type body be function types
whose return types, after substitution, are `Self`. 011c generalizes this to:

> **All fields of the type body are function types; every field's return type is an application of
> this family at some index expression. If this holds, all fields are promoted to constructors;
> otherwise, the entire declaration is a record.**

`Self` is a special case of “an application of the family at the head parameters.” There is only one
new elaboration rule:

> **Free variables not bound in a constructor field type are implicitly universally quantified as
> index variables; constructor applications infer them through index unification.**

This rule is part of the variant rule; the GADT form reuses the existing syntax, while
`forall`/`where`/`data` remain absent.

```yaoxiang
# Natural numbers: no index; constructor returns Self
Nat: Type = {
    zero: () -> Self,
    succ: (pred: Nat) -> Self,
}

# Length-indexed vectors: constructors return different instances of the family
Vec: (T: Type, n: Nat) -> Type = {
    nil: () -> Vec(T, 0),
    cons: (head: T, tail: Vec(T, k)) -> Vec(T, Nat.succ(k)),
}

# Bounded natural numbers: Fin(0) has no constructor, Fin(succ(k)) has two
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

In `Vec.cons`, `Fin.fzero`, and `Le.le_s`, `k` is a free index variable; constructor applications
unify it from the expected type/argument types. In `Vec(Int, 3).cons(head, tail)`, `k=2` follows
from `tail: Vec(Int, 2)` and the result index `Nat.succ(k)=3`.

The **scope of index unification** (§5.3) is first-order and constructor-form. `Nat.succ(k)`, `0`,
variables, and the **reduction** of `add`/`mul` may participate; `k + 1` is written as `Nat.succ(k)`
to preserve constructor form. This ensures that unification is decidable and errors are explainable.

### 4.5 Universes

`Type` remains the only visible universe name:

- Internally, there is `Type_0 : Type_1 : Type_2 : ...`, which is cumulative (`Type_i ⊆ Type_j`,
  `i ≤ j`);
- Source-level `Type` expands to a fresh universe metavariable; `Type: Type` is rejected at the same
  level;
- Source code writes only `Type`; levels are inferred/generalized during elaboration;
- The levels of Π/Σ/inductive families are upper bounds of parameter and field levels; the system is
  predicative;
- When level constraints cannot be solved, report “universe inconsistency” + a minimal
  counterexample; `Type: Type` is rejected at the same level.

```yaoxiang
Point: Type = { x: Float, y: Float }   # Point : Type_0
List: (T: Type) -> Type = { ... }      # List : Type_0 -> Type_0
```

### 4.6 Propositions and proof terms

- Proposition = type; proof = term of that type; this is the mental model already used by RFC-027,
  and 011c implements it in the kernel.
- The following connectives are provided by the prelude; the keyword set remains unchanged:

```yaoxiang
# Void/Never are the carriers of True/False, respectively (the RFC-011 "Never and Void" section)
And: (P: Type, Q: Type) -> Type = { pair: (P, Q) -> Self }
Or: (P: Type, Q: Type) -> Type = { inl: (P) -> Self, inr: (Q) -> Self }
Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }
```

`And`/`Or`/`Exists`/`ExistsI` are prelude types; user-defined Proof inductive families are
registered within the v1 scope defined by Q3.

- The usage readings of `And`/`Or`/`Exists` are instantiated from the **space templates** registered
  by their declarations (§5.1): `And`/`Or` are registered as the “join of the argument spaces”; when
  `P` and `Q` are both Proof, they are Proof; if either is Data, `And` is a data product and `Or` is
  a data sum; `Exists` is registered as Proof (witness fields are erased).
- **Two forms of existential proposition (division of labor)**:

  ```yaoxiang
  # Hidden witness: for proofs only; rec can eliminate only into Proof
  Exists: (T: Type, P: (T) -> Type) -> Type = { pack: (w: T, p: P(w)) -> Self }

  # Witness in index position: the constructor field has only p : P(w) (P(w) is Proof) ⇒ the singleton elimination criterion permits rec to perform large elimination into Type
  ExistsI: (T: Type, P: (T) -> Type, w: T) -> Type = { mk: (p: P(w)) -> Self }
  ```

  - `Exists`: the witness is hidden in a field and erased; the index cannot recover the witness, so
    `rec` can eliminate only into `Proof` (the singleton elimination criterion in §5.7); this is
    suitable when only a proof is needed and a type will never be extracted.
  - `ExistsI`: the witness is moved into index position; when `P(w)` is Proof, all fields of `mk`
    are in Proof space, the family satisfies the singleton elimination criterion, and `rec` may
    perform large elimination into `Type`; this is suitable when a type must be computed from an
    existential proposition (type-level existence, existence of lengths/dimensions).
  - The cost: the witness must be written into the type and signature and must be explicit in
    specifications; in return, proof irrelevance and large elimination coexist.

- `Eq` is an inductive family in Proof space; `refl` is its sole constructor; `J` is provided by a
  recursive child (§5.3).
- `Assert`/`IsTrue` retain the semantics of RFC-011 §4.3: `true → Void`, `false → Never`; they are
  in Proof space; when a Boolean condition is unknown at runtime, RFC-027 §11's dispatch applies
  (compile-time decision/runtime check/proof obligation).
- `Void`/`Never` are degenerate types: `Never` has no constructors and permits elimination into any
  space (ex falso); `Void` has exactly one constructor with no fields and likewise permits
  elimination into any space. Both satisfy the elimination restrictions in §5.7. The subtype reading
  `Never <: T` from RFC-011 is implemented in the core by this elimination rule, and SPEC is
  synchronized accordingly.
- **Propositions and data share `Type_i` (already ruled)**: there is only one universe, and `space`
  is a usage reading; erasure and elimination restrictions rely on `space` (Proof/TypeLevel) and the
  discipline in §5.7. References to `Prop` in design outline A-08, §10.2a, §10.2b, and §13.1 are
  changed to `space` in the same submission.

### 4.7 Specification surface: three rules remain

The specification surface still consists of only three rules + two conventions (design outline
§5.1a):

1. `Name: Type = { ... }` or `Name: (params) -> Type = { ... }` names a type/type family;
2. A proof is a function returning a proposition type;
3. Preconditions = parameter types; postconditions = return types.

The keyword set of the specification surface is the same as 011/010/027
(`theorem`/`requires`/`ensures`/`invariant`/`by`/`Prop` are all absent). The compile-time singleton
semantics of `n: N` are retained: when `N` is a compile-time value, `n: N` remains a singleton type
(pinned by RFC-011 §4.1); when `N` is a runtime value, write an ordinary dependent type
(`(n: Nat) -> ...`) or `n: Nat` + an equality proposition, and singleton types remain restricted to
compile time. This boundary is a v1 compatibility commitment; runtime singletons are the open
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

**Business (shopping-cart total)**: `TotalOptEquiv` is a proposition type and `total_opt_equiv` is a
proof function; the relation between the implementation and the reference implementation is defined
by 027c. 011c guarantees only that the type can be expressed and the proof term checked.

```yaoxiang
TotalOptEquiv: (cart: Cart) -> Type = {
    total_eq: Eq(total(cart), total_ref(cart)),
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = ...
```

**Data structures (`Vec/append`)**: the type is the specification—the return type of `append`
carries `add(n, m)`; length preservation is carried by a proof term (structural induction on `n`,
using the recursive child's inductive hypothesis), and the kernel checks that proof term.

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

All three examples use only the three specification rules; the keyword set is the same as
011/010/027.

### 4.9 Compatibility with the existing syntax

| Existing form                                                                                                                         | After 011c                                                                                                                                                                       |
| ------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Point: Type = { x: Float, y: Float }`                                                                                                | Retained (record)                                                                                                                                                                |
| `Option: (T: Type) -> Type = { some: (T) -> Self, none: () -> Self }`                                                                 | Retained (variant; returning Self is a special case)                                                                                                                             |
| `Array(T, N)`, `Matrix(T, Rows, Cols)`                                                                                                | Retained (compile-time value dependency is a special case)                                                                                                                       |
| `factorial: (N: Int) -> (k: N) -> Int`                                                                                                | Retained (`n: N` is a compile-time singleton; q=0)                                                                                                                               |
| `f: (N: Int) -> (n: N) -> Int = (n) => n + N`                                                                                         | v1 still requires `N` to be known at compile time (`n: N` is a singleton); runtime dependency is written as `(n: Nat) -> ...` (Q4)                                               |
| `replicate: (T: Type, n: Nat, x: T) -> Vec(T, n)`                                                                                     | New capability: `n` is used at runtime and appears in a type position, q=1/ω (class D relaxation)                                                                                |
| `Vec: (T: Type, n: Nat) -> Type = { ... }`                                                                                            | New capability: constructors return different indices; the old syntax remains valid                                                                                              |
| `map2(Int, Int)(numbers, f)`, `List(Int)()`                                                                                           | Retained (explicit type argument = explicit Π application, RFC-011 §1.4)                                                                                                         |
| Existing declarations whose “field return type contains an unbound free variable” or “returns a family application other than `Self`” | A record/rejection may become an inductive family/acceptance; matching declarations are registered as class D and have their baselines regenerated in the same submission (§8.3) |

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

A propositional assumption is simply a variable of Proof type; Γ has only one kind of binding
(variable binding), and assumptions are the Proof-typed subset. This removes RFC-027 §4.2's
`ProofStep.context` channel for fabricating assumptions: proof terms may reference only variables in
Γ, and `Assumption` is a variable reference.

**Two readings of Γ**: in 027 §3.3/§12, Γ is the “set of path-condition assumptions at the current
program point”; in 011c, Γ is the “type-checking context.” At each program point, elaboration
materializes the former into Proof variable bindings (`h : P`) in the latter, while the kernel
accepts only variable references from Γ (§5.8).

**Judgments**:

| Judgment         | Meaning                                       |
| ---------------- | --------------------------------------------- |
| `Γ ⊢ t : T`      | The type of t is T                            |
| `Γ ⊢ T : Type_i` | T is located in universe i                    |
| `Γ ⊢ T : σ`      | The usage reading of T (Data/Proof/TypeLevel) |
| `Γ ⊢ t ≡ u : T`  | Definitional equality                         |
| `Γ ⊢ D ok`       | The inductive-family declaration is valid     |

**`space` judgments** (usage readings, three kinds):

- `Data`: runtime data (`Nat`, `Int`, `Float`, `Array`, `Vec`, `Sigma`, ordinary runtime records);
- `Proof`: proof/proposition values (`Never`, `Void`, `Assert`, `Eq`, `Le`, `Exists`, `ExistsI`,
  `Acc`, and `And`/`Or` whose arguments are all Proof); proof-irrelevant (§5.4);
- `TypeLevel`: types and type constructors (`Type` itself, functions returning `Type` such as `Vec`,
  type-level records/terms); wholly erased; proof irrelevance applies only to `Proof`;
- The `space` of `Π (x:A).B` = the `space` of `B` (when `B = Type`, it is `TypeLevel`);
- The `space` of a family application `F(args)` = the result of instantiating the **space template**
  registered by the declaration of `F` with the arguments. There are two kinds of templates:
  **constant** (`Vec` is registered as Data, `Eq` as Proof) and **parameterized** (`And`/`Or` are
  registered as the “join of the argument spaces”: `Proof ⊔ Proof = Proof`,
  `Proof ⊔ TypeLevel = TypeLevel`, `TypeLevel ⊔ TypeLevel = TypeLevel`, and any Data makes the
  result Data). `F` itself is `TypeLevel`. `space` describes the purpose of the **inhabitant**: the
  inhabitant of `Vec` is a type (TypeLevel), the inhabitant of `Vec(T,n)` is data (Data), and the
  inhabitant of `Eq(T,a,b)` is a proof (Proof);
- The `space` of a record: any Data field ⇒ Data; no Data field but a TypeLevel field ⇒ TypeLevel;
  all fields Proof ⇒ Proof; Proof records carrying data witnesses, such as `Exists`, are registered
  by the prelude/proof library (registration takes precedence over the structural default, §5.11);
- The `space` of an inductive family is registered by its declaration (prelude/proof library); the
  default is Data; Proof registration must pass the kernel's elimination check (the singleton
  elimination criterion in §5.7);
- **Unknown space** (type variables and uninstantiated generic parameters): elaboration uses an
  `Unknown` placeholder; all space variables must be solved by the end of elaboration, and an
  unsolved one reports “cannot determine space.” The kernel accepts only `Data`/`Proof`/`TypeLevel`;
  `Unknown` never enters the kernel;
- `space` is a reading used by the kernel/erasure pass; source-level type positions contain only
  types. The implementation currently uses the binary `SortSpace = {Data, Proof}`
  (`src/frontend/core/types/eval/dependent_types.rs`); the three-value model and template
  registration point migrate during the implementation phase as specified in §5.10, and the sole
  registration point remains `TypeFamilyExport`.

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
are implicit Πs; elaboration inserts them; explicit type arguments are explicit Π applications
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

Cumulativity (§4.5) is the sole source of the rule `Type_i ⊆ Type_j`; the level of a
Π/record/inductive family is `Type_max` of its parameter and field levels.

**Records/Σ**:

```text
Γ ⊢ A_0 : Type_i    Γ, f_0:A_0 ⊢ A_1 : Type_j    ...
──────────────────────────────────────────────────
Γ ⊢ { f_0: A_0, f_1: A_1, ... } : Type_max(...)
```

- Field types form a **telescope**: `A_k` may reference `f_0..f_{k-1}`;
- Constructor arguments follow the data-field order; proof fields and type-level fields are absent
  from source-level constructor arguments (the rule from RFC-027 §14.2 is retained);
- Projection `p.f_k : A_k[p.f_0..p.f_{k-1}]`;
- η (records) is optional; v1 implements η only for single-field records/Σ, while η for multi-field
  records is deferred (§5.4);
- Records may be Data, Proof, or TypeLevel; all fields of a Proof record are erased and elimination
  targets are limited to Proof/TypeLevel; TypeLevel records are wholly erased; proof irrelevance
  applies only to Proof.

**Σ elimination restrictions**: `Sigma` is Data and can be projected; `Exists` is Proof, and its
witness may be eliminated only within Proof space (it may be bound, but projecting it as data is
rejected). Both have the same payload shape with different usage readings, distinguished by the
space template registered in the declaration.

### 5.3 Inductive families

**Declaration**:

```text
D : (p_0 : P_0) -> ... -> (p_n : P_n) -> Type
D = { c_0 : (a_0_0 : A_0_0) -> ... -> D(indices_0),
      c_1 : ... }
```

- All head parameters `p_i` are treated as **indices** (a uniform index is what is usually called a
  parameter); authors need not distinguish parameters from indices; the cost is that the motive must
  abstract over every head parameter (see “Recursive child” below). The recursive child instantiates
  uniform parameters (see the uniform-parameter entry under “Recursive child”);
- Each field `c_j` is a constructor: its return type is an application of `D` at some index
  expression; the index expression may reference head parameters, free variables of the constructor,
  and constructor parameters;
- Free variables in constructor fields that are not bound (such as `k`) are implicitly universally
  quantified; constructor applications infer them through index unification;
- A non-constructor field (a return type that is not an application of `D`) ⇒ the entire declaration
  is a record (all-or-nothing, preserving the decision from RFC-010);
- Constructor names are type-qualified (`Vec(Int,3).cons`), preserving the type-qualified form from
  RFC-010;
- Proof fields and type-level fields of constructors are absent from source-level constructor
  arguments (as with records, §5.2).

**Validity** (`Γ ⊢ D ok`):

1. **Universe**: the level of every field type is ≤ the level of D; the level of D is the upper
   bound of the levels of its head/constructor parameters;
2. **Strict positivity**: `D` must not occur in a **negative position** of a constructor parameter
   type; the v1 acceptance surface is: `D` occurring directly as a parameter type (`D(...)`), or
   occurring in a strictly positive container (the codomain of a Π, or a strictly positive field of
   a record/inductive family); `D` must not occur in its own index expressions; nested/higher-order
   occurrences are deferred (conservatively rejected, a completeness cost);
3. **Constructor return**: the return type must be an application of `D`; free variables in an index
   expression must be head parameters, constructor parameters, or free index variables of the
   constructor (`Fin.fzero`'s `k` is of the latter kind);
4. **Distinguishability**: constructors are distinguished by name/ordinal; index unification is
   limited to first-order constructor form (`0`, `Nat.succ(k)`, variables, reducible `add`/`mul`).

**Recursive child**: every inductive family generates `D.rec`. Suppose constructor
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

- **A case's arguments = constructor arguments + one inductive hypothesis for each recursive field**
  (`ih_k`); proofs such as length preservation for `append` rely on `ih_k` to perform induction on
  `n`, and without it there is no way to induct on `n`;
- **Uniform-parameter instantiation**: if every constructor's p-th result index is exactly its p-th
  binding, then head parameter p is uniquely determined by the index of the eliminated term; the
  recursive child first instantiates these bindings from that index and then abstracts over the
  remaining indices and the eliminated value. Without this step, the `nil` branch of `Vec.append`
  would have to use `ys : Vec(T,m)` as `Vec(T′,m)`, and the dependent-parameter proof could not pass
  the kernel;
- **ι**:
  `D.rec motive case_0.. (c_j a_0..a_m) ≡ case_j a_0..a_m (D.rec motive case_0.. a_k)_{k ∈ R_j}`—the
  inductive-hypothesis positions are filled by recursive calls;
- **Result level of the motive**: `Type_k` is arbitrary (predicative MLTT permits large elimination
  of small inductive families); the level of `D` is the upper bound of the levels of its head and
  constructor parameters (§4.5); an unsolvable level constraint reports “universe inconsistency”;
- **Elimination target**: when `D` is Data, the motive result may be in any space; when `D` is Proof
  or TypeLevel, the motive result is limited to Proof or TypeLevel; when `D` is Proof, **large
  elimination (motive result `Type`) is permitted only for families satisfying the singleton
  elimination criterion** (§5.7);
- `Never` (zero constructors) and `Void` (one constructor with no fields) both satisfy the singleton
  elimination criterion and permit elimination into any space;
- Coverage checking is performed by elaboration; the kernel checks only the type of the
  recursive-child term. The coverage checker is outside the TCB: if it misses a case, the generated
  recursive-child term lacks an argument or has the wrong type, and the kernel rejects it (§5.11).

**Pattern matching**: source-level `match` is compiled by elaboration into a recursive child; index
refinement (`n = Nat.succ(k)`) arises from unification; impossible cases (such as `cons` for
`Vec(T,0)`) are generated through disjoint indices/`Never` elimination, so source code needs no
`absurd`/`impossible` keyword.

**Examples of inductive families** (type-checking points):

- `Vec(T,3).cons(h, t)`: the result index `Nat.succ(k)=3` ⇒ `k=2`; `t: Vec(T,2)`; constructor
  arguments `head:T, tail:Vec(T,2)`; accepted.
- `Vec(T,0).cons(h, t)`: `Nat.succ(k)=0` has no solution ⇒ the constructor is unavailable; report
  “index inconsistency” + the two indices.
- `head(v: Vec(T, Nat.succ(n)))`: the index of `nil`, `0`, is disjoint from `Nat.succ(n)` ⇒
  impossible; `cons` is available; the motive generates only the cons case.
- `refl` for `Eq`: `Eq(T,a,a)`; it can be constructed for `Eq(T,a,b)` only when `b=a`; the motive of
  `J` reduces to `motive(a, refl)` in the refl case.
- The `rec` of `Exists`/`Or`/`Le` can eliminate only into Proof: when the motive result is `Type`,
  the kernel rejects it under the singleton elimination criterion (`Exists` has the witness as a
  field, while `Or`/`Le` have two constructors, §5.7);
- When P/Q are Proof, all fields of `And(P,Q)` are in Proof space, its sole constructor is `pair`,
  and the singleton elimination criterion permits large elimination; when P/Q are Data, `And` is a
  Data family and the criterion does not apply.

### 5.4 Definitional equality

```text
t ≡ u  ::=  α | β | δ | ι | η | proof-irrelevance
```

- **β**: λ application;
- **δ**: unfold **total/transparent** definitions; partial/opaque definitions remain opaque (§5.5);
- **ι**: computation of a recursive child on a constructor;
- **η**: function extensionality; optional for Σ/single-field records; deferred for multi-field
  records;
- **proof irrelevance** (already ruled, Q2): if `Γ ⊢ T : Proof`, any two terms of the same type are
  definitionally equal; `TypeLevel` is excluded (`Nat` and `Bool` remain distinguishable as type
  values). This is the basis for erasure and interchangeability of record proof fields; the guard
  condition is the `space` reading;
- **Proof irrelevance and large elimination work together**: proof irrelevance makes inhabitants of
  Proof types indistinguishable; large elimination of a Proof family (motive result `Type`) must
  additionally satisfy the **singleton elimination criterion** (§5.7). Under proof irrelevance, `Or`
  is semantically singleton-valued, but it has two constructors, so the criterion rejects large
  elimination; the witness of `Exists` is a field and cannot be recovered from the index, so the
  criterion rejects it; when P/Q are Proof, all fields of `And(P,Q)` are Proof, so the criterion
  permits it. Without this rule, the two `pack`s of `Exists(Nat, P)` being definitionally equal
  would imply `Bool ≡ Nat`;
- **K** (uniqueness/reflection elimination for `Eq`) follows the registered-axiom route (Q11).

**Normalization**:

- The kernel uses NBE/WHNF + lazy δ; fuel is only defensive;
- Strong normalization of transparent fragments is expected to follow the standard MLTT/CoC results,
  provided the rule set in this document (proof irrelevance + singleton elimination criterion +
  cumulative universes + inductive-family ι) remains self-consistent; this property is deferred to
  subsequent formalization and auditing;
- Exhausting fuel causes type-checking failure/`Unproven`;
- Partial definitions remain opaque; their equalities may be used only through axioms/contracts
  (§5.5).

### 5.5 Termination and partiality

**The core accepts only structural recursion**:

- A recursive child `D.rec` is the only recursive construct; it descends by constructors;
- `fix` appears only on the program side and is opaque to the kernel; the core syntax for
  proofs/types contains only recursive children;
- The termination checker therefore remains outside the TCB: if elaboration disguises non-structural
  recursion as a recursive child, the generated term has the wrong type (the case signature does not
  match the motive instance), and the kernel rejects it; elaboration's termination heuristic
  determines only **which source programs are accepted**, while kernel reliability follows from
  “accept only recursive children + kernel positivity checking” (§5.11).

**Source-level total functions**:

- Structural recursion, descending `match`, and explicit measures (RFC-027a) are attempted by
  elaboration and compiled into recursive children;
- Successful compilation ⇒ total/transparent and expandable by the kernel;
- Failed compilation ⇒ the definition is partial/opaque; the kernel keeps it opaque, and
  specifications may use it only through contracts/axioms;
- This is a **conservative** acceptance criterion: rejecting valid total functions is a completeness
  issue.

**Partiality**:

- General recursion remains on the program side; the core for proofs/types accepts only structural
  recursion;
- Equations of `partial` definitions remain opaque; using one in a proof requires registering it as
  an axiom/contract (a trust surface, §5.11);
- **Opaque constants are axioms**: partial/opaque definitions are unproved axioms to the kernel;
  entering a `signature` requires registration of an id, proposition, and hash, and follows the same
  audit path as user axioms; an unregistered opaque constant cannot be referenced in a proof term,
  and the kernel reports “unregistered constant”;
- The semantics/resources of runtime `fix` are the responsibility of the execution layer in RFC-039.

**Mutual recursion/well-founded recursion**: v1 supports only structural recursion + single-family
recursive children; mutually recursive SCCs, `Acc` well-founded recursion, and measure composition
are deferred (Q7).

### 5.6 Elaboration

**Bidirectional checking**: `check(Γ, t, T)` / `infer(Γ, t)`; metavariables, unification, and the
occurs check; type parameters are inserted implicitly, explicit type arguments are explicit Π
applications, and ordinary value parameters are explicit.

**Universes**:

- `Type` expands to a fresh level metavar; level constraints (`i ≤ j`) are collected, solved, and
  generalized;
- If unsolvable ⇒ “universe inconsistency” + a minimal cycle; `Type: Type` is rejected at the same
  level;
- Level syntax remains implicit (Q1); when needed, internal attributes/library annotations are used,
  keeping source code clean.

**Index unification**:

- First-order and constructor-form; `Nat.succ`/`0`/variables/reducible `add`/`mul`;
- The unification scope is limited to constructor form; `k + 1` is written as `Nat.succ(k)`;
- If undecidable or ambiguous ⇒ report “cannot infer index” + expected/actual + a suggestion to
  write explicit constructor form;
- Index-unification failure becomes a type error (the E1002 family); `Unproven` is used only for
  proof-obligation failure.

**Implicit parameters**:

- Type parameters (kind `Type`) are implicit;
- Free index variables of constructors are implicit;
- Ordinary function value parameters are explicit by default; the old q=0 “call-site evidence” is
  replaced by the kernel's proof obligations (the q amendment in this section);
- On inference failure, report “cannot infer implicit parameter” + candidates + an explicit form;

**The q amendment** (to RFC-011 §4.1):

- q is an **erasure/ownership reading**: `q=0` means the binding is erased from the runtime layout;
  `q=1/ω` means it is retained (for Move/Dup, see RFC-009);
- q is determined by usage analysis/the erasure pass; the condition for `q=0` is that neither
  runtime computation nor layout needs the value; otherwise `q=1/ω` is used;
- The old strength declaration “type-position reference ⇒ q=0” is **retired**; a type-position
  reference now indicates only a type dependency;
- The old “four sources of evidence” call-site **type-checking** obligation for q=0 is retired;
  `Assert`/proposition proof obligations are handled by the kernel/027 dispatch;
- The singleton/pinning rule for `n: N` is independent of q: it remains a singleton type and is
  still checked under RFC-011 §4.1; the scope retired here is limited to “an ordinary value
  parameter is forced to q=0 by a type-position reference, together with four-source evidence”;
- **Registration point and cross-module propagation**: q's registration point moves from the
  strength declaration in the signature (currently `ast::Param.quantity`) to the
  erasure/usage-analysis result; exported function signatures must carry the q of every parameter,
  or the call-site argument view and the implementation-header binding view cannot both be derived
  (RFC-011 §4.1);
- **Derived views and diagnostic codes**: the “call-site argument view / implementation-header
  binding view” and the counting rules for E1011 and E1112 in RFC-011 §4.1 take the erased q as
  input;
- **Wiring into RFC-009**: the sentence “q=0 is driven by the strength declaration in RFC-011 §4.1”
  is amended in the same submission (§8.2, §10.3);
- Existing accepted programs remain valid: they already use q=0 values only in type positions or
  have compile-time evidence; the new rules turn “type-position reference plus runtime use” from an
  error into valid code (class D relaxation).

**The boundary of `n: N`**:

- When `N` is a compile-time value, `n: N` remains a singleton type (pinned); the value may exist at
  runtime and may be erased/constant-folded;
- When `N` is a runtime value, v1 keeps `n: N` restricted to compile time: report an error and
  suggest `(n: Nat)` + an equality proposition; runtime singletons are Q4;
- This boundary preserves the compatibility surface of the issue #529 ruling, while ordinary
  dependent types remain available.

**Errors**: §5.12.

### 5.7 Erasure and runtime representation

**Objects erased**:

| Object                                    | Compile time           | Runtime                                                             |
| ----------------------------------------- | ---------------------- | ------------------------------------------------------------------- |
| Types/universes/indices                   | Checking/normalization | Erased                                                              |
| Proof terms (`space=Proof`)               | Kernel checking        | Completely erased                                                   |
| Type-level terms (`space=TypeLevel`)      | Checking/normalization | Completely erased (proof irrelevance applies only to Proof)         |
| Proof fields (records/constructors)       | Proposition/evidence   | Erased; source-level constructor arguments contain only data fields |
| `q=0` bindings                            | Type/evidence          | Erased                                                              |
| Data fields/data constructors             | Type/layout            | Retained                                                            |
| Dependent data fields (Σ's `snd: B(fst)`) | Type dependency        | Witness/data retained as needed                                     |

**Discipline**:

- **Elimination matrix**: `Data` may eliminate into any space (data may be used in proofs);
  `TypeLevel` may eliminate into `TypeLevel` or `Proof`; `Proof` may eliminate into `Proof`, while
  large elimination into `TypeLevel` is constrained by the singleton elimination criterion below;
  elimination of `Proof`/`TypeLevel` must not produce `Data` (except `Never` and `Void`);
- **Singleton elimination criterion (large elimination of Proof families)**: when `D` is in Proof
  space, a recursive child whose motive result is `Type` is available only if `D` satisfies the
  following conditions—**at most one constructor, and every non-Proof field can be recovered from
  the index (elimination introduces no new information)**. Qualifying families are: `Eq` (sole
  constructor `refl`, no fields), `Void`, `Never`, `Acc` (the constructor field is a function
  returning `Acc`, and `x` is an index), `And` when P/Q are Proof (sole constructor `pair` has only
  Proof-space fields), and `ExistsI` (the witness is in index position and constructor field `p` is
  in Proof space); nonqualifying families are: `Exists` (the witness is a field and cannot be
  recovered from the index), `Or` (two constructors), and `Le` (two constructors); they may
  eliminate only into `Proof`;
- **Why this must be tightened**: proof irrelevance makes any two `pack`s of `Exists(Nat, P)`
  definitionally equal; if large elimination into `Type` were also permitted, then
  `F (pack 0 _) ≡ F (pack 1 _)` would yield `Bool ≡ Nat` (§5.4). Downgrading proof irrelevance to a
  propositional axiom does not close the hole either: `cong F` yields `Eq(Type, Bool, Nat)`, and
  `Bool = Nat` is refutable in MLTT (take the inverse `e⁻¹ : Nat -> Bool`; the three terms
  `0`/`succ 0`/`succ (succ 0)` fall into two values, so the pigeonhole principle gives `i ≠ j`, yet
  `e⁻¹ i = e⁻¹ j`, and injectivity of `e` then gives `i = j`). Lean 4 and Coq likewise permit only
  singleton elimination for large elimination into `Prop`;
- **Precise form of the criterion and `Acc`**: the criterion is “elimination introduces no new
  information.” The standard `Acc` constructor is `acc : (∀ y, r y x -> Acc r y) -> Acc r x`; `x` is
  an index, and the constructor field is a function returning `Acc` (Proof), so elimination
  introduces no new data information and large elimination of `Acc.rec` is safe (Lean 4 uses it to
  support well-founded recursion). The `w` of `Exists` is a field and cannot be recovered from the
  index, so elimination would extract data from an irrelevant proof. Under proof irrelevance,
  `Or`/`Le` are semantically singleton-valued, but they have two constructors, so the singleton
  elimination criterion rejects them; the criterion examines constructor shape and index
  recoverability. v1 implements only structural recursion (Q7), but the criterion is written
  precisely to leave room for Q7's well-founded recursion;
- **Record/constructor fields**: proof fields and type-level fields are erased field by field
  according to `space`; proof fields in Data records are absent from the runtime layout (the rule
  from RFC-027 §14.6 is retained);
- **Singletons/indices**: the runtime representation of `Vec` is a tagged list, with the length
  index erased; if the `n` of `Array(T,n)` is used for layout, it takes `q=1/ω`; if used only for
  types, it is erased;
- **Singletons/`n: N`**: v1 retains the existing representation for compile-time singleton types
  (the value is a literal/constant);
- **Code generation**: core → erased IR; constructor tag + data fields; `match` index refinement is
  completed at compile time, and runtime dispatch is by tag only; proof arguments are erased at call
  sites;
- **Trust boundary**: the erasure pass is a code-generation trust surface; an erasure error
  manifests as incorrect runtime behavior, while the kernel's logical conclusions remain unaffected;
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
- `check` is a pure function that performs rule checking only; exhausting fuel causes
  failure/`Unproven`;
- Design outline §4.9 initially used `Kernel::check(signature, proof_term, proposition, Γ)`; that
  section notes that the parameter order follows RFC-011c, and this document uses
  `(Γ, term, type, signature)`.

**Relationship with `Certificate`**:

- Internal proofs use proof terms; `Certificate`/`ProofStep` remain for external lemma/axiom
  libraries (SMT adapters and tactic-produced lemmas);
- An external lemma is a `lemma(id)` constant; its proposition resides in `signature`; its evidence
  is either a core proof term (checked recursively) or an external certificate (replayed under the
  registered rules);
- The sole exit for `Proved` is a successful `check`; the three-valued `CheckVerdict` remains in the
  orchestration layer (the implementation-side `ProofResult = Result<(), ProofFailure>` is binary;
  the risk of coexistence is unified through an RFC-027 revision and is already recorded in design
  outline §9.2);
- `unsat` only provides a candidate; a `sat` model must be converted into a kernel-checkable
  counterexample/certificate before becoming `Disproved` (RFC-027 §8 is retained);
- SMT adapters produce proof terms/lemmas/certificates; `unsat` for an unregistered theory must not
  enter `Proved` (RFC-027 §8.3 is retained).

**Amendments to existing RFCs** (the authoritative clause-by-clause table; §10.3 lists only rules
newly added or removed by this document):

| Clause                         | Current state                                                                                      | 011c                                                                                                                                                                                                                                              |
| ------------------------------ | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §4 `Kernel::check`             | Three arguments + certificate steps                                                                | Four arguments `(Γ, term, type, signature)`; proof terms are primary, certificates are used for external lemmas; this uses the same set of parameters as design outline §4.9                                                                      |
| §4.1 `SortSpace`               | Per-family `space` in signatures                                                                   | `space` becomes a type judgment plus a declaration-registered space template; records/Π are computed structurally, while inductive families are instantiated from templates; the value domain expands from binary to ternary (adding `TypeLevel`) |
| §4.2 `ProofStep.context`       | The certificate carries Γ                                                                          | Removed; assumptions may come only from the real Γ, and path conditions are materialized by elaboration into Proof variables in Γ                                                                                                                 |
| §4.3 Proof functions           | `ExplicitProof(AstNodeId)`                                                                         | Proof terms; checked directly by the kernel                                                                                                                                                                                                       |
| §13 Erasure                    | Certificate erasure + witness erasure                                                              | Same discipline, extended to type/index/Proof elimination restrictions (including the singleton elimination criterion)                                                                                                                            |
| §14 Σ                          | Restricted Σ with evidence fields                                                                  | Complete dependent records; data/proof fields are erased according to space                                                                                                                                                                       |
| RFC-010 Variant decision       | All fields return `Self`                                                                           | Generalized to “may return any instance of the family”; `Self` is a special case                                                                                                                                                                  |
| RFC-010 Inference discipline   | Self-contained types, no new inference rules, expected-position information flows in one direction | Adds first-order index unification, allowing expected/argument types to infer index variables backward; the self-containment of type-qualified constructors is retained (§4.4)                                                                    |
| RFC-010 Bare-name constructors | Type-qualified, no bare names                                                                      | The type-qualified form is retained                                                                                                                                                                                                               |
| RFC-011 §4.1 q                 | Type-position reference ⇒ q=0 + four-source call-site evidence                                     | q becomes an erasure/ownership reading; the kernel assumes the evidence obligation; the `n: N` pinning rule is retained                                                                                                                           |
| RFC-011 §4.1 Derived views     | Two views + E1011/E1112 counted by q                                                               | Takes the erased q as input (§5.6)                                                                                                                                                                                                                |
| RFC-011 §1.4 Explicit fill     | Explicit type argument                                                                             | Retained: an explicit type argument = an explicit Π application                                                                                                                                                                                   |
| RFC-009 §Quantifier wiring     | q=0 is driven by the strength declaration in RFC-011 §4.1                                          | Driven by erasure/usage analysis (§5.6)                                                                                                                                                                                                           |
| RFC-039 Stage contract         | Exhaustive enumeration of 12 stages                                                                | Adds candidate stages `CoreElaboration`/`CoreCheck`; equivalence criteria take the union of C1–C6 from 03                                                                                                                                         |
| The ruling in issue #529       | Type positions accept only compile-time values                                                     | Overturned (ordinary bindings and type families); compile-time semantics of `n: N` are retained                                                                                                                                                   |

### 5.9 Interface with 027c program logic

011c provides only the **meta-logic**: Π/Σ/inductive families/universes/proof terms/erasure. 027c
provides the **program logic**:

- States, heaps, resources, observational/trace equivalence, Hoare triples, and the semantics of
  `impl ≡ ref`;
- The representation of programs as terms (deep embedding or semantic functions) is determined by
  027c;
- 011c guarantees that the types required by 027c can be written: `State` records, `Hoare` type
  families, `forall`/`exists`, and equality/induction;
- 027c's proof obligations enter the same kernel; the kernel remains the only proof checker.

**Boundary**: the concrete types of `State`/`Hoare`/`Program` are defined by 027c; 011c guarantees
only that they can be expressed using Π/Σ/inductive families. The 027c draft is pending (design
outline P0-02), and this document's value-dependent quantifier capability uses 027c's semantic
objects as an acceptance prerequisite.

### 5.10 Migration from HM/`MonoType`/monomorphization

**Target architecture**: one core, one semantics.

- Add a core layer: `Term`/`Type`/`Context`/`Kernel`/`Elab`; under RFC-039's four layers, place it
  between the frontend and IR;
- Source → core: elaboration; core → IR: erasure/monomorphization/lowering;
- Existing HM/`MonoType` is an **elaboration strategy and degraded representation**, with only the
  core semantics authoritative; there is a single criterion (if HM accepts but core rejects, report
  according to core);
- `DepFn` is a dormant seed; the core's `Π` is the authoritative representation; `MonoType::DepFn`
  is only a degraded signature after erasure;
- `Refined` becomes a refinement layer (predicate + proof field); `Struct` is extended to dependent
  records; `Enum` is extended to inductive families;
- Monomorphization: erase type parameters/indices; specialize q=0; lay out data according to erased
  types; preserve core semantics;
- **Migration period**: declarations not yet brought into core follow a legacy path and are
  explicitly marked; a given set of declarations follows only one path; verification-related
  declarations must be brought into core; the goal is to remove the legacy path in P2/P3.
- **Core and runtime code share a source**: core serves as both the verification and runtime
  language; a “second, verification-only language” would cause the code being accepted and the
  runtime code to diverge.
- **Equivalence criteria**: adoption of the core layer takes the union of C1–C6 from
  [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md)—existing accepted programs not
  classified as inductive families retain zero drift in normalized IR snapshots and corpus
  differentials; matching programs are registered as class D and have their baselines regenerated in
  the same submission, and the core → IR erasure path is included in C4 (IR shape) and C2
  (orchestration).

### 5.11 Trusted computing base (TCB)

**Trust structure**:

| Layer                         | Contents                                                                                                           | Reason for trust                                                  | Consequence of failure                                                  |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------- | ----------------------------------------------------------------------- |
| TCB-0 Kernel                  | Type checking, defeq, universes, positivity, space, elimination restrictions                                       | Small, pure, auditable; rule testing/mutation testing             | A false proof is accepted (logical unreliability)                       |
| TCB-1 Signature/axioms        | Prelude, `Eq`/`Le`/`Acc`, classical axioms, SMT lemmas, external-certificate rules                                 | Explicit registration, hashing, auditing; fewer axioms are better | A false axiom makes the logic unreliable                                |
| TCB-2 Elaborator              | Source → core translation (including implicit parameters, index unification, coverage, and termination heuristics) | Auditing/testing; the kernel checks the core terms it produces    | The source-level meaning is mistranslated (the kernel cannot detect it) |
| TCB-3 Erasure/code generation | Core → IR/machine code                                                                                             | Testing/auditing; affects only runtime behavior                   | Incorrect runtime behavior; the `Proved` exit remains in the kernel     |

Producers (SMT/tactics/proof search) are outside the TCB: they submit only candidates; a certificate
affects `Proved` only after the kernel accepts it.

**Honest declarations**:

- The numbering uses TCB-0..TCB-3; producers are outside the TCB, and these numbers are independent
  of RFC-039's four layers L1–L4 (compiler-stage divisions);
- Kernel consistency, strong normalization, and correctness are deferred to subsequent formalization
  and auditing; this document follows the standard MLTT/CoC rules and additionally introduces the
  combination of “proof irrelevance + singleton elimination criterion”;
- The kernel's `space` registrations, prelude axioms, and positivity/universe checks are trust
  surfaces: the correctness of registrations and rule implementations determines reliability;
- The elaborator is a trust surface for **source-level meaning**: the kernel guarantees that “the
  produced core term has that core type”; the correspondence between core terms and the author's
  source program is audited at the elaborator, as in Lean;
- Erasure/code generation is a trust surface for runtime correctness; logical reliability and
  compilation correctness are separate;
- The scope of “similar to Lean 4” is the trust structure (small kernel + proof term + certificate +
  producer outside the TCB); maturity, performance, and ecosystem development are deferred.

**Measures for reducing the trust surface**:

- Test every kernel rule individually; conduct adversarial testing (false proofs, universe
  paradoxes, negative induction, nontermination proofs, forged certificates, `unsat` without a
  certificate, large elimination of Proof families such as `Exists`/`Or`/`Le` into `Type`);
- Mutation testing: deleting any check must turn the corresponding test case red;
- Register/hash/audit axioms; keep the prelude separate from user libraries;
- Separate the elaborator from the kernel; the kernel can independently execute hand-written core
  terms;
- Review every phase against the rule budget (X-06 in design outline §10.0).

### 5.12 Diagnostics

Every error class provides “the general rule violated + a minimal counterexample + a fix.”
Categories:

| Category                    | Shape                                   | Example                                                       |
| --------------------------- | --------------------------------------- | ------------------------------------------------------------- |
| Type mismatch               | Expected/actual + location              | `Expected Vec(Int, 2), found Vec(Int, 1)`                     |
| Index inconsistency         | Two indices + unification failure point | `Nat.succ(k) = 0 has no solution`                             |
| Cannot infer implicit       | Candidates + explicit form              | `Cannot infer k; write Nat.succ(...)`                         |
| Universe inconsistency      | Level constraints + minimal cycle       | `i ≤ j ≤ i on Type_i`                                         |
| Positivity violation        | Constructor/field + negative position   | `Vec occurs to the left of an arrow`                          |
| Nontermination/opacity      | Definition + reason                     | `partial definition cannot be unfolded in a proof`            |
| Proof failure               | Proposition + reason + missing evidence | `Unproven: ...; provide a proof function`                     |
| Erasure restriction         | Proof eliminated into Data              | `cannot eliminate Eq into Int`                                |
| Large-elimination violation | Family + constructor count/field space  | `Exists witness is a field; cannot recover it from the index` |
| Cannot determine space      | Type variable + expected reading        | `cannot determine space of P; instantiate or annotate`        |

Code table: type mismatch reuses E1002, refinement violation reuses E4018, and the generic
`Unproven` reuses E4023; dedicated codes for index inconsistency, implicit inference failure,
universe inconsistency, positivity violation, nontermination/opacity, large-elimination violation,
erasure restriction, and undetermined space are registered during the implementation phase under the
code-allocation rules in RFC-013 §Code Allocation Rules (new codes are allocated according to the
actual trigger surface and registered before use); this document does not reserve code numbers.

## 6. Trade-offs

### 6.1 Advantages

- **Expressiveness**: value-dependent quantifiers in 027c relational specifications,
  `Vec`/`Eq`/`Fin`/`Le`, and program relations can all be written;
- **Trustworthiness**: small kernel + proof term + producer outside the TCB; the sole exit for
  `Proved` is the kernel's `check`;
- **Unity**: types/propositions/proofs/programs use one term language; the keyword and
  specification-syntax sets remain unchanged; Σ/inductive families reuse existing record/variant
  rules;
- **Compatibility**: the old q=0 subset is a special case; `n: N` is retained; existing accepted
  programs not classified as inductive families retain their behavior;
- **Evolvability**: elaboration/coverage/termination/SMT are replaceable producers; the kernel rules
  remain stable.

### 6.2 Drawbacks

- **Research-grade engineering**: elaboration, defeq, universes, inductive families, erasure,
  performance, and error messages;
- **A larger kernel**: dependent type checker + universes/positivity/erasure + axiom library; high
  auditing cost;
- **Migration risk**: coexistence of HM/`MonoType`/monomorphization and core creates dual semantics
  during migration; the constraint is “one path for each set of declarations”;
- **Learning cost**: inductive families/index unification/universes are advanced rules; the basic
  specification surface remains stable, but library authors must master them;
- **Maturity gap**: formal proofs and the Lean ecosystem/performance remain future work; this
  document completes only the alignment of trust structure.
- **Restricted large elimination**: large elimination of Proof families is permitted only for
  families satisfying the singleton elimination criterion (§5.7); type-level elimination of
  `Exists`/`Or`/`Le` must instead use an index + `Eq` constraint, or the indexed form `ExistsI`
  (§4.6); `And(P,Q)` is permitted when P/Q are Proof;

### 6.3 Risk mitigation

- Separate the kernel and elaborator; test the kernel independently;
- Start with a small core (Π/Σ/Nat/Eq/`Vec`) + a prototype, then expand;
- Explicitly mark `legacy` during migration; verification declarations must use core;
- Review the rule budget; prioritize error messages;
- Audit axioms/spaces; perform mutation testing; include the singleton elimination criterion in
  kernel-rule tests;
- Defer performance work; prioritize correctness.

## 7. Alternatives

| Alternative                     | Approach                                                                               | Boundary                                                                                                  |
| ------------------------------- | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Retain the #529 ruling          | Types depend only on compile-time values + shallow embedding of the verification layer | Expressive range is limited to type families over compile-time constants; proofs remain certificate steps |
| Singleton types (route 1)       | `n: N` singleton + value-level witness                                                 | Expressive range is limited to singleton dependency; `Vec(n)`/inductive families are out of scope         |
| Existential packaging (route 2) | Package the length of `Vec` into a value                                               | The length enters the value; type-level length guarantees are lost                                        |
| New top-level RFC-040           | Start a separate core RFC                                                              | Overlaps authoritatively with 011; D9 in the design outline has ruled in favor of 011c                    |
| External proof assistant        | Export to Coq/Lean                                                                     | Two languages/toolchains; the code being accepted and the proofs diverge                                  |
| Encode everything as libraries  | Simulate dependent types using records/functions                                       | No inductive families/universes/erasure discipline; the kernel cannot check proof terms                   |

## 8. Implementation Strategy

### 8.1 Phases

| Phase | Contents                                                                                | Output                                                                |
| ----- | --------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| A0    | Core terms/judgments/context; kernel prototype for hand-written core terms (Π/Σ/Nat/Eq) | Independently runnable kernel + rule tests                            |
| A1    | Inductive families/recursive children/positivity/index unification/coverage             | `Vec`/`Fin`/`Le` pass                                                 |
| A2    | Elaboration (bidirectional/metavariables/universes/implicit/q amendment)                | Existing surface subset → core                                        |
| A3    | Erasure/code generation/runtime representation                                          | End-to-end `Vec`/`append` (including length-preservation proof terms) |
| A4    | Migration from HM/`MonoType`/monomorphization; legacy isolation                         | One declaration, one path                                             |
| B     | Basic usability (generic constraints/record patterns/GADTs/conditional types/Σ)         | B-01..B-05 (design outline §10.0)                                     |
| C     | Verification prototype (obligations/kernel skeleton/three rules/type-leak)              | C-01..C-04 (design outline §10.0)                                     |

A0–A4 correspond to A-01..A-10 (P0.5/P0.6) in design outline §10.0: A0 ≈ A-01..A-03, A1 ≈ A-07/A-09,
A2 ≈ A-04, A3 ≈ A-08, A4 ≈ A-05. The identifiers B-01..B-05, C-01..C-04, and X-06 likewise come from
design outline §10.0.

### 8.2 Dependencies

- Depends on RFC-010's declaration/variant/pattern syntax; 011c requires an **extensional
  amendment** to RFC-010: `Self` → family instance (`Self` is retained as a special case);
  constructor applications gain first-order index unification, allowing expected/argument types to
  infer index variables backward; the self-containment of type-qualified constructors is retained,
  and the remaining one-way inference-flow rules are amended clause by clause in the table in §5.8
  (§4.4);
- Depends on RFC-011's q/value dependency/generics; 011c requires an amendment to q and the
  derived-view/E1011/E1112 counting rules in RFC-011 §4.1 (§5.6); §1.4's explicit fill is retained;
- Depends on RFC-027's kernel/signature/certificate/`Assert`; 011c requires amendments to the
  `check` signature, `space` (binary to ternary + templates), `ProofStep.context`, and the
  `CheckVerdict` naming in 027 (§5.8);
- Depends on RFC-039's stages/obligation ledger/caches; adds candidate stages
  `CoreElaboration`/`CoreCheck`, with equivalence criteria taking the union of C1–C6 from 03
  (§5.10);
- Same batch as 027c: 011c provides the core and 027c provides program logic; the 027c draft is
  pending (design outline P0-02), and review of this document is prerequisite to drafting 027c;
- With RFC-009/009a: q/ownership/resources are wired into the erasure and borrowing layers, while
  core type rules retain only the q reading; the q-wiring sentence in RFC-009 §Quantifier Wiring is
  amended in the same submission (§5.6).

### 8.3 Risks

| Risk                                                              | Impact                                               | Mitigation                                                                                                                                                                               |
| ----------------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Dual semantics (HM vs core)                                       | Two conclusions for one program                      | One path per declaration; explicit legacy markers; verification must use core                                                                                                            |
| Elaboration complexity                                            | Error messages/performance/acceptance rate           | Start with a small core; bidirectional + metavariables; test corpus; errors first                                                                                                        |
| Index unification/coverage                                        | False rejection/undecidability                       | First-order constructor form; conservative rejection; kernel backstop                                                                                                                    |
| Universe inference                                                | Unsolvability/performance                            | Level metavars + constraints; conservative generalization; report cycles in errors                                                                                                       |
| Erasure errors                                                    | Incorrect runtime behavior                           | Erasure-pass testing/auditing; separate from logical trust                                                                                                                               |
| Compatibility-breaking migration                                  | Existing code behavior changes                       | Existing accepted programs not classified as inductive families retain their behavior; matching programs are registered as class D and have baselines regenerated in the same submission |
| Performance                                                       | Slow compilation                                     | Defer NBE/caching/incremental compilation; prioritize correctness                                                                                                                        |
| Drift in inductive-family classification of existing declarations | Record/rejection becomes inductive family/acceptance | Scan the entire repository and std before implementation; register each class-D behavior change; regenerate baselines in the same submission                                             |
| Restricted large elimination of Proof families                    | Type-level existence/disjunction must be rewritten   | Singleton elimination criterion; alternative index + `Eq` constraint form enters the prelude                                                                                             |

### 8.4 Acceptance criteria and metrics

- Kernel soundness: zero false acceptances in adversarial/mutation testing; every rule has positive
  and negative examples; the adversarial list is in design outline §11.1, with this document adding
  the Proof-family large-elimination and unknown-space families;
- Type precision: type-leak audit classification failures are eliminated or registered;
- End-to-end: `Vec/append`, `head`, symmetry/transitivity of `Eq`, and the `Money` specification;
  accepted by the kernel;
- Gates: `cargo fmt`/`clippy`/tests/docs; baselines regenerated in the same submission;
- Metrics: specification line count, automatic proof rate, verification time, and error rate;
  acceptance metrics are those in this section, and expression complexity is not included.

## 9. Open Questions

| #   | Question                                     | Options                                   | Recommendation                                                                                               | Decision required   |
| --- | -------------------------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ------------------- |
| Q1  | Should universe levels be exposed in syntax? | Implicit/explicit `Type n`                | Implicit; retain the keyword set                                                                             | No (implementation) |
| Q2  | Proof irrelevance                            | Kernel rule/axiom/defer                   | **Already ruled**: kernel rule + `space` guard + singleton elimination criterion (§5.4, §5.7)                | No (already ruled)  |
| Q3  | User-defined Proof inductive families        | Allow/prelude only                        | Prelude only in v1 (`And`/`Or`/`Exists`/`ExistsI` in §4.6 belong to the prelude); users use records/`Assert` | Yes (scope)         |
| Q4  | Runtime singletons `n: N`                    | Compile-time restricted/runtime singleton | Compile-time restricted in v1; runtime singletons deferred                                                   | Yes (compatibility) |
| Q5  | q polymorphism                               | Declaration-level q/call-site q           | Declaration-level in v1; q polymorphism deferred                                                             | No (implementation) |
| Q6  | Scope of index unification                   | First-order/arithmetic                    | First-order constructor form                                                                                 | No (implementation) |
| Q7  | Mutual recursion/well-founded recursion      | Structural/`Acc`/measure                  | Structural in v1; the singleton elimination criterion already covers `Acc` (§5.7), with the rest deferred    | Yes (scope)         |
| Q8  | Coinduction/quotients/classical logic        | Core/axioms                               | Outside the core scope; register axioms                                                                      | Yes (scope)         |
| Q9  | Elaborator trust                             | Auditing/LCF certificates                 | Auditing + kernel checking of core; LCF deferred                                                             | Yes (trust surface) |
| Q10 | SMT proof format                             | Alethe/registered rules                   | Registered rules + adapters; determined by the 027 amendment                                                 | Yes (027 scope)     |
| Q11 | K/reflection for `Eq`                        | Axiom route                               | K follows the registered-axiom route; introduce it when needed                                               | Yes (logic)         |
| Q12 | Code-generation/performance goals            | Interpreter/IR/LLVM                       | Start with IR/interpreter; LLVM later                                                                        | No (implementation) |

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
| space                           | Usage reading Data/Proof/TypeLevel; controls erasure and elimination; templates are instantiated by arguments                                    |
| Space template                  | Space rule registered by an inductive-family declaration: constant (`Vec`/`Eq`) or parameterized (`And`/`Or`)                                    |
| Singleton elimination criterion | At most one constructor, and every non-Proof field can be recovered from the index; the condition permitting large elimination of Proof families |
| Large elimination               | A recursive child whose motive result is `Type` (large elimination)                                                                              |
| Recursive child                 | An inductive family's eliminator `D.rec`; cases carry inductive hypotheses for recursive fields; ι reduction                                     |
| Index unification               | Solving free index variables from the expected/argument types during constructor application; first-order constructor form                       |
| Constructor free variable       | A variable not bound in a constructor field type (such as `k` in `Vec.cons`); implicitly universally quantified                                  |
| Opaque constant                 | A definition kept opaque by the kernel; equivalent to an axiom and referenceable only after registration                                         |
| TCB-0..TCB-3                    | Trust-base layers: kernel / signature / elaborator / erasure; producers are outside the TCB                                                      |

Definitions of Π, Σ, inductive families, proof terms, defeq, erasure, and elaboration are in design
outline §13.1; this document registers only new terms.

### 10.3 Clause cross-reference with existing RFCs

The cross-reference between the ruling in issue `#529` and the clauses of RFC-010/011/027/039/009 is
in the amendment table in §5.8; this appendix lists only rules newly added or removed by this
document:

| Category            | Contents                                                                                                                                              |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| Added rules         | Implicit universal quantification of constructor free index variables (§4.4); space templates and three-value readings (§5.1)                         |
| Removed restriction | Type positions accept only compile-time values (the ruling in issue #529, §2.3)                                                                       |
| Superseded clauses  | RFC-010 variant decision, RFC-010 inference discipline, RFC-011 §4.1 q and derived views, RFC-027 §4/§4.1/§4.2, and RFC-009 §Quantifier Wiring (§5.8) |
| Retained clauses    | `n: N` singleton pinning, explicit type arguments, `Assert`/`IsTrue`, and RFC-010 type-qualified constructors (§4.7, §5.6, §5.8)                      |

### 10.4 Example index

- `Vec`/`append`/`head`: §4.4, §4.8, §5.3;
- `Eq`/`refl`/`J`: §4.4, §5.3;
- `Fin`/`Le`: §4.4;
- `Sigma`/`Exists`/`And`/`Or`: §4.3, §4.6;
- `Money`/`TotalOptEquiv`: §4.7, §4.8;
- Projectile momentum: §4.8;
- `n: N`: §4.7, §5.6.

## 11. Lifecycle and disposition

This document is a **draft**. After review is approved:

- Move it to `rfc/review/`, and update the RFC index and `TRACKING.md` (script-generated);
- Review it in the same batch as 027c (027c draft pending); amendments to the dependent
  RFC-010/011/027/009 are landed directly in their respective documents;
- This document states design rules in the present tense; after implementation, add the
  implementation status and PR;
- Clauses take effect when the RFC is accepted; SPEC is synchronized afterward; the basis chain of
  this document points only upward (RFC → SPEC).

## 12. References

- Lean 4: _Theorem Proving in Lean 4_; Lean 4 kernel (dependent type checker, `Prop`, universes,
  singleton elimination).
- Coq: _Certified Programming with Dependent Types_ (CPDT); `Prop`/`Set`/`Type`, proof irrelevance,
  singleton elimination.
- Agda: _Programming Language Foundations in Agda_; inductive families, GADTs, coverage.
- Idris 2: quantitative type theory (QTT); q=0/1/ω and erasure reference.
- A. Chlipala, _Formal Reasoning About Programs_; Hoare/relational semantics (027c background).
- [RFC-010 Unified Type Syntax](../accepted/010-unified-type-syntax.md),
  [RFC-011 Generic Type System](../accepted/011-generic-type-system.md),
  [RFC-027 Compile-Time Predicates and Unified Static Verification](../accepted/027-compile-time-evaluation-types.md),
  [RFC-039 Compiler Architecture](../accepted/039-compiler-architecture.md).
- [RFC-009 Ownership Model](../accepted/009-ownership-model.md),
  [RFC-009a Borrow-Proof Pipeline](../accepted/009a-borrow-proof-pipeline.md) (q/ownership wiring).
- [RFC-013 Error Code Specification](../accepted/013-error-code-specification.md) (§Code Allocation
  Rules),
  [RFC-027a Explicit Measures for Termination Checking](../accepted/027a-termination-explicit-measure.md),
  [RFC-010b Pattern-Matching Completeness](../accepted/010b-pattern-matching-completeness.md).
- [03-ir-and-criteria](../../dev/architecture/03-ir-and-criteria.md) (equivalence criteria C1–C6 and
  semantic-correction routing).
- [Design outline verification.md](../../dev/design/verification.md) (§2.0 core, §2.8 domain
  examples, §4.9 kernel shape, §5.1a rule budget, §9.9 carriers, §10.0 WBS identifiers, §11.1
  adversarial checklist, §13.1 terminology).
- Issues #529 (three routes for dependent types and the ruling that “type positions accept only
  compile-time values”), #535 (defeq kernel), #536 (Σ records), and #603 (this document).
