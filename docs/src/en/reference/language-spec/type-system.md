# Type System Specification

This document defines the type system specification for the YaoXiang programming language, including
primitive types, composite types, generics, and trait.

---

## Chapter 0: Theoretical Foundations

### 0.1 Curry-Howard Isomorphism

The Curry-Howard isomorphism (Curry-Howard correspondence) is the theoretical foundation of the
YaoXiang type system. It reveals the deep correspondence between a programming language's type
system and mathematical logic:

| Logic                                          | Programming Language                                 |
| ---------------------------------------------- | ---------------------------------------------------- |
| Proposition \(P\)                              | Type `Type`                                          |
| Proof \(p: P\)                                 | Program `x: T = ...`                                 |
| Implication \(P \rightarrow Q\)                | Function type `(P) -> Q`                             |
| Conjunction \(P \wedge Q\)                     | Product type `{ a: P, b: Q }`                        |
| Disjunction \(P \vee Q\)                       | Sum type `{ a(P) \| b(Q) }`                          |
| Universal quantification \(\forall x:T. P(x)\) | Generic `(T: Type) -> ...`                           |
| True \(\top\)                                  | `Void` (Unit, with a default value)                  |
| False \(\bot\)                                 | `Never` (zero constructor, with no inhabitant)       |
| Type universe \(Type_n : Type_{n+1}\)          | Universe stratification (prevents Russell's paradox) |
| case analysis                                  | Type-level `match`                                   |

> **Note**: Type-level `match` is categorical discussion (case analysis), not mathematical
> induction. Induction requires type-level recursive functions plus compiler termination checks.

### 0.2 Types Are Propositions, Programs Are Proofs

In YaoXiang, this correspondence is a first-class design principle:

- **Terminating type-level computation corresponds to a correct constructive proof**. A YaoXiang
  type family (such as case analysis and recursive calls over `Add` on `Nat`) is essentially a
  type-level encoding of mathematical induction—provided that the compiler can perform termination
  checking.
- **Type checking is proof verification**. When a program passes type checking, it is equivalent to
  a logical proposition having been constructively proved.

### 0.3 Impact on Language Design

The concrete manifestations of the Curry-Howard isomorphism in YaoXiang are:

1. **Universe stratification** (RFC-010): `Type₀ : Type₁ : Type₂ …` avoids the logical paradox
   caused by `Type: Type` (Girard's paradox).
2. **Type families** (RFC-011): Type-level case analysis and recursive calls over the natural-number
   type family `Nat(Zero/Succ)` correspond to the Peano axioms—provided that the compiler performs
   termination checking.
3. **Conditional types** (RFC-011): `If: (C: Bool, T: Type, E: Type) -> Type` corresponds to case
   disjunction in logic.
4. **Value-dependent types** (RFC-011): `Array: (T: Type, N: Int) -> Type` corresponds to finite
   quantification over "for every integer N, there exists a type."

---

## Chapter 1: Type Classification

### 1.1 Type Expressions

```
TypeExpr    ::= PrimitiveType
              | RecordType
              | InterfaceType
              | TupleType
              | FnType
              | GenericType
              | TypeRef
              | TypeUnion
              | TypeIntersection
```

> **Design note**: Although RFC-010 proposes a unified model in which "everything is an assignment"
> (`name: type = value`), types and values must still be distinguished at the syntactic level. In
> the compiler implementation, `Type` and `Expr` are two independent AST enums (`ast.rs:406` and
> `ast.rs:25`). `TypeExpr` is a BNF placeholder corresponding to the implementation's `Type` enum
> and means "a type is expected in this position."

---

## Chapter 2: Primitive Types

### 2.1 Primitive Types

**There are 15 built-in type names in total; this section is the authoritative table**: `Never` /
`Void` / `()` / `Bool` / `Int` / `Int8` / `Int16` / `Int32` / `Int64` / `Float` / `Float32` /
`Float64` / `Char` / `String` / `Bytes`. The single source of truth on the implementation side is
`MonoType::from_builtin_name` (`src/frontend/core/types/mono.rs`). This table is **identical to it
name by name**—the T2 gate of `tools/type-tables --report` compares this table, `CONST_PARAM_TYPES`,
and the LSP type-name list across all three sources.

| Type      | Logical Correspondence | Description                                                                                     | Default Size |
| --------- | ---------------------- | ----------------------------------------------------------------------------------------------- | ------------ |
| `Type`    | —                      | Metatype (not a value type name; see below)                                                     | 0 bytes      |
| `Never`   | ⊥ (false/empty type)   | Zero constructor, with no values. Divergence/panic return type. `Never <: T` holds for every T. | 0 bytes      |
| `Void`    | ⊤ (true/Unit)          | Has a default void value; a zero-field product type. `x: Void = <default>` is valid.            | 0 bytes      |
| `Bool`    | —                      | Boolean value: `true` / `false`                                                                 | 1 byte       |
| `Int`     | —                      | Signed integer (= `Int64`)                                                                      | 8 bytes      |
| `Int8`    | —                      | 8-bit signed integer                                                                            | 1 byte       |
| `Int16`   | —                      | 16-bit signed integer                                                                           | 2 bytes      |
| `Int32`   | —                      | 32-bit signed integer                                                                           | 4 bytes      |
| `Int64`   | —                      | 64-bit signed integer                                                                           | 8 bytes      |
| `Float`   | —                      | Floating-point number (= `Float64`)                                                             | 8 bytes      |
| `Float32` | —                      | 32-bit floating-point number                                                                    | 4 bytes      |
| `Float64` | —                      | 64-bit floating-point number                                                                    | 8 bytes      |
| `String`  | —                      | UTF-8 string                                                                                    | Variable     |
| `Char`    | —                      | Unicode character                                                                               | 4 bytes      |
| `Bytes`   | —                      | Raw bytes                                                                                       | Variable     |

`()` is the **type notation** for `Void` (a zero-element tuple = the unit type) and is synonymous
with `Void`: it is written as `() -> Void` in standard-library signature strings, and the parser
table places `()` and `Void` in the same arm.

**There is only one spelling**. `Int` is not `int`; `Int64` is not `int64`/`i64`; `String` is not
`string`/`str`; `Bool` is not `bool`; `Void` is not `void`; `Never` is not `never`; `Float` is not
`float`/`f64`; `Char` is not `char`; and `Bytes` is not `bytes`. Writing a noncanonical spelling in
a type position always produces an unknown-type error and is never silently interpreted as a
user-defined type.

> **`DateTime` is not a built-in name**. The `now` / `parse_time` functions in `std.time` return an
> `Int` timestamp; std-side signature strings directly use `Int`. Writing a bare `DateTime`
> annotation produces the same unknown-type error as any other unknown type name.

> **There are no unsigned integer types**. `Uint` (and `Int128`) are not usable type
> names—`MonoType` has no unsigned variant. When unsigned semantics are needed, use `Int` with an
> explicit lower-bound convention.

### 2.2 Never and Void: ⊥ and ⊤

`Never` and `Void` are the logical primitives of the type system, corresponding to false (⊥) and
true (⊤), respectively.

**Never (⊥, false/empty type)** — three non-negotiable properties:

1. **Zero constructor**: No literal or expression can produce a value of type `Never`. There is no
   right-hand side for `x: Never = ...`.
2. **Explosion principle**: `Never <: T` holds for every type `T`. `assert(false)` returns `Never`,
   after which the code passes type checking (although execution never reaches it).
3. **Divergence marker**: `f: (...) -> Never` indicates that `f` is guaranteed not to return. The
   compiler uses this for dead-code analysis and `match` branch confluence.

`Never` is a built-in type name, registered through the same path as `Int`/`Bool`; it is not a
keyword.

**Void (⊤, true/Unit)** — has exactly one inhabitant (the default void value). `Void` is the
monoidal identity of the zero-field product type. `x: Void = <default>` is valid. A block's value is
given by its **tail expression** (an empty block `{}` is `Void`). See
[RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md) for details.

### 2.3 Type Identity and Equality

Every **nominal type** (a type produced by a type declaration) has a definition site: the module in
which it is declared plus the type name. Types with the same name but different definition modules
have **different identities** and cannot be assigned to one another. Alias imports
(`use a.{T as U}`) do not change identity; `U` and `a.T` are the same type.

**Type equality** is determined by **identity + type arguments**:

- Two nominal types are equal ⇔ they have the same identity and their type arguments are equal
  position by position;
- Anonymous record, tuple, and function types are compared structurally (field names, field types,
  parameters, and return types);
- Built-in types and type parameters have no module ownership and are distinguished by name (plain
  paths).

**Display**: Diagnostics display bare names by default. When a single diagnostic mentions two or
more types with the same name but different identities, those types use qualified names
(`Module.TypeName`) instead.

An undeclared name is not a type identity; an unknown name written in a type position produces an
unknown-type error.

---

## Chapter 3: Composite Types

### 3.1 Record Types

**Unified syntax**: `Name: Type = { field1: Type1, field2: Type2, ... }`

```
RecordType  ::= '{' FieldList? '}'
FieldList   ::= Field (',' Field)* ','?
Field       ::= Identifier ':' TypeExpr
            |  Identifier                 // interface constraint
```

```yaoxiang
// Simple record type
Point: Type = { x: Float, y: Float }

// Empty record type
Empty: Type = {}

// Generic record type
Pair: (T: Type) -> Type = { first: T, second: T }

// Record type implementing interfaces
Point: Type = {
    x: Float,
    y: Float,
    Drawable,
    Serializable
}
```

**Rules**:

- Record types are defined using curly braces `{}`.
- A field name is followed directly by a colon and a type.
- An interface name written in a type body indicates that the type implements that interface.
- Fields are divided into data fields and evidence fields according to the **proof-space criterion**
  (§8.3): a field whose normalized type falls in proof space (`Proof`) is an evidence field; it
  occupies neither a constructor argument position nor a runtime data slot. A field that falls in
  data space (`Data`) is always a data field.

> **Namespace ownership**: A `Type.name` prefix (such as `Point.draw`) indicates that the function
> belongs to the namespace of `Point`. It does not trigger any implicit binding. For `.` call syntax
> such as `p.draw()` to work, an explicit binding is required: `Point.draw = draw[0]`. See RFC-004
> and RFC-010 for details.

#### 3.1.1 Field Default Values

Type fields may specify default values, in which case they may be omitted during construction:

```yaoxiang
// Field with a default value - optional during construction
Point: Type = {
    x: Float = 0,
    y: Float = 0
}

// Usage
Point()           // -> Point(x=0, y=0)
Point(x=1)       // -> Point(x=1, y=0)
Point(x=1, y=2) // -> Point(x=1, y=2)

// Field without a default value - required during construction
Point2: Type = {
    x: Float,
    y: Float
}

// Usage
Point2(x=1, y=2) // Correct
Point2()          // Error
```

**Rules**:

- `field: Type = expression` -> has a default value and is optional during construction
- `field: Type` -> has no default value and is required during construction
- Evidence fields have no runtime value and therefore have no default value (§8.3)

#### 3.1.2 Builtin Bindings

Methods may be bound directly inside a type definition:

```yaoxiang
// Method 1: Bind by referencing an external function
distance: (a: Point, b: Point) -> Float = { ... }
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance = distance[0]    // Bound to position 0
}
// Call: p1.distance(p2) -> distance(p1, p2)

// Method 2: Anonymous function + positional binding
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance: ((a: Point, b: Point) -> Float)[0] = ((a, b) => {
        dx = a.x - b.x
        dy = a.y - b.y
        return (dx * dx + dy * dy).sqrt()
    })
}
// Syntax: ((params) => body)[position]
// Call: p1.distance(p2) -> distance(p1, p2)
```

### 3.2 Interface Types

```
InterfaceType ::= '{' FnField (',' FnField)* ','?
FnField       ::= Identifier ':' FnType
FnType        ::= '(' ParamTypes? ')' '->' TypeExpr
```

**Syntax**: An interface is a record type whose fields are all function types.

```yaoxiang
// Interface definition
Drawable: Type = {
    draw: (Surface) -> Void,
    bounding_box: () -> Rect
}

Serializable: Type = {
    serialize: () -> String
}

// Empty interface
EmptyInterface: Type = {}
```

**Interface implementation**: A type implements an interface by listing the interface name at the
end of its definition.

```yaoxiang
// Type implementing an interface
Point: Type = {
    x: Float,
    y: Float,
    Drawable,        // Implements the Drawable interface
    Serializable     // Implements the Serializable interface
}
```

**Direct interface assignment**: A concrete type may be assigned directly to an interface-typed
variable (structural subtyping).

```yaoxiang
// Direct assignment (the concrete type is known at compile time -> zero-overhead call)
d: Drawable = Circle(1)
d.draw(screen)        // After compilation: directly calls circle_draw, with no vtable

// Function return value (cannot be determined at compile time -> vtable call)
d: Drawable = get_shape()
d.draw(screen)        // Looks up the method through the vtable

// Interface as a function parameter
process: (d: Drawable) -> Void = d.draw(screen)
```

**Compile-time optimization strategy**:

| Scenario                   | Inference Result       | Call Method                 |
| -------------------------- | ---------------------- | --------------------------- |
| Direct concrete assignment | Concrete type is known | Direct call (zero overhead) |
| Function return value      | Unknown                | vtable                      |
| Heterogeneous collection   | Multiple types         | vtable                      |

**Coherence and orphan rules (inapplicable; closure note)**: YaoXiang interfaces are structural
types (an interface is a record whose fields are all function types), not nominal traits. There is
no cross-crate/module ownership question of "who may implement whom," and Rust-style orphan rules
and coherence checks have no applicable target (see the decision record in RFC-011 §2.1). The
corresponding guarantee in a structural world is **duplicate-implementation rejection**: defining
the same method signature more than once on a type is a compile-time error (RFC-011a §3; overriding
is forbidden, while overloading is legal).

### 3.3 Tuple Types

```
TupleType   ::= '(' TypeList? ')'
TypeList    ::= TypeExpr (',' TypeExpr)* ','?
```

### 3.4 Constructors

Record types (§3.1) automatically generate constructors. **Constructor arguments correspond only to
data fields**—compile-time evidence fields (evidence fields, §8.3) occupy no constructor argument
position.

| Field                        | Constructor Argument Position                     | Runtime Data Slot |
| ---------------------------- | ------------------------------------------------- | ----------------- |
| Data field                   | Occupies one position, in field declaration order | Occupies one slot |
| Evidence field               | Occupies no position                              | Occupies no slot  |
| Function-type field (method) | Occupies no position                              | Occupies no slot  |

**Compile-time arity = runtime arity = number of data fields.** Evidence is not a constructor
argument: it comes from a proof obligation automatically generated by the compiler at the
construction site (§8.3.2), and is verified by the compiler itself or by an independent proof
function supplied by the programmer. There is no source-level “evidence argument position.” Passing
one extra argument does not match any data-parameter slot and produces an argument error in the
E1010 / E1014 family; it is never silently ignored.

Fields with default values may be omitted during construction, while fields without default values
are required (§3.1.1).

**Construction sites carry proof obligations**. Each evidence field creates a proof obligation at
the construction site: substitute the compile-time values of the strictly preceding data fields into
the field's proposition to obtain a closed proposition, then have the proof kernel verify it against
the current logical signature (§8.3.2). If the obligation is disproved, compilation fails and a
counterexample is provided. If it cannot be proved, supply an independent proof function or a named
proof from the proof library (§8.3.2); do not add a constructor argument—evidence fields have no
argument position at construction sites.

**Two views of the same construction**:

- **Compile-time view**: Data arguments are bound in declaration order. Evidence fields occupy no
  argument positions, but each carries a proof obligation awaiting verification.
- **Runtime view**: Only data fields enter the runtime layout. Evidence fields and their
  certificates are completely erased at runtime (§8.3.6).

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

Box: Type = {
    v: Int,          // Data field: constructor argument position 0, runtime data slot 0
    w: Pos(v),       // Evidence field: Pos is a proof-space family, and Pos(v) is a proposition
    z: Int,          // Data field: constructor argument position 1, runtime data slot 1
}

b = Box(3, 5)       // arity = 2 (v, z); at runtime only v=3 and z=5 exist; w is compile-time evidence
```

> **Design basis**: [RFC-027 §14.1–§14.2](../../rfc/accepted/027-compile-time-evaluation-types.md)
> (field position rules and construction views),
> [RFC-027 §4](../../rfc/accepted/027-compile-time-evaluation-types.md) (proof kernel and logical
> signatures).
>
> **Implementation status**: Evidence classification for non-generic records (proof space → position
> → category), construction-site proof obligations and data-field arity, and propagation of
> quantifiers through the record model into the IR have been implemented. Instantiation checks for
> generic records, const parameters, and proof families have also been implemented (B.2b):
> constructor arguments count only data fields, and evidence for evidence fields is synthesized
> automatically at the construction site and checked—false judgments report E4018, unprovable cases
> report E2031, value-level reads report E1114, and mutable writes report E1115. Type-level `b.w`
> (B.3) has been implemented (admission reading, D2 ruling A); cross-module export (B.4) has been
> implemented (V1 re-verification only: per-library source fingerprint comparison + importer
> re-verification; translation/bridging awaits the §4.1 kernel; the `evidence_ref`/`certificate_ref`
> slots are not materialized, D1 ruling A).

### 3.5 Function Types

```
FnType      ::= '(' ParamList? ')' '->' TypeExpr
ParamList   ::= Param (',' Param)*
Param       ::= Identifier ':' TypeExpr    // Named parameter
              | TypeExpr                   // Unnamed parameter (bare type)
```

**Two parameter forms, with different ownership of names** (the type side of RFC-007's shorthand
rules):

- **Named** (`a: Int`): The name enters the contract—it may be referenced by a named argument
  (`f(a = 3)`, see [syntax §2.3](syntax.md#23-函数调用)), and the lambda header may be omitted when
  the signature has declared both parameter names and types (`add: (a: Int, b: Int) -> Int = a + b`,
  RFC-003-ir-and-criteria §Shorthand Rules).
- **Unnamed** (a bare type, such as `(Int, Int) -> Int`): Type constraints apply **by position**,
  and the names belong to the implementation— the lambda header must provide parameter names
  (`mk: (Int, Int) -> Int = (x, y) => x + y`, RFC-007: the lambda header may be omitted if and only
  if the signature has declared parameter names). Such parameters cannot be referenced by named
  arguments and may only be called positionally. Bare identifiers are resolved in the type
  namespace; an undeclared type in a parameter position produces an error—there are no bare
  identifiers in parameter positions that are "neither a type nor a type parameter."

**Binding semantics of annotations**: An annotation is a declaration, not a comment. A binding
statement checks the implementation against the annotation: parameter types drive the lambda header
position by position, and the function body's exits (tail expressions and `return`) are checked
uniformly against the annotated return type. The type registered for callers is the annotated form.
An unannotated binding uses HM inference (RFC-007). `x: Int = "hello"` and
`f: () -> Int = () => "hello"` are rejected under the same rule—binding semantics do not diverge
according to how the value is written (lambda / block / expression / named-function reference).

**Implementation-header parameters are positional binders** (`f: (a: Int) -> Int = (b) => b + 1`):

- **Both names and types follow the declaration**: The ith implementation-header parameter
  corresponds to the ith position of the **first N positions of the declaration's value-level
  signature** (N = the number of implementation-header parameters; the value-level signature is the
  parameter sequence after removing compile-time positions—`T: Type`, type-level function positions,
  and const positions). The implementation header only declares “what the ith parameter is called in
  the body.” Renaming it does not affect the call site—the name available for `f(a = 7)` comes from
  the declaration and is independent of the implementation-header name.
- **Annotations in the implementation header are used only for comparison**: If the type at the same
  position differs from the declaration, **E1011** is reported (the declaration is authoritative,
  and the author's annotation must not be silently overridden).
- **If the implementation header has more parameters than the declaration's runtime parameter
  positions**, **E1112** is reported: the extra positions have no values to bind (type positions
  such as `T: Type`, type-level function positions, and const positions do not occupy runtime
  parameter positions).
- **The reverse case (fewer parameters in the implementation) is not an error** (the “pass” cell in
  the t1 behavior matrix before D54; the ruling must not be changed): Type-level checking still
  follows the **declaration's** arity (`f(1)` is legal, while `f(1, 2)` reports E1010), and the
  missing positions are filled positionally from the declaration into the **type-checking scope**.
  However, the implementation header has no corresponding runtime slots, so arguments landing in
  those positions are discarded on the IR side and do not participate in computation within the body
  (the `f(1)` in `f: (a: Int) -> Int = () => 1` is independent of the argument). **This has been
  registered as a gap**—making the runtime also receive the declared arity is a D-class behavioral
  change and requires a separate ruling.
- **Uniform exit checking**: Whenever the tail expression or `return` (the arrow sugar `=> x` and
  explicit `return x` are two AST forms) does not match the declared return position, **E1012** is
  reported, with the location pointing to the **annotation**.

> **Implementation status**: The binding-period comparison for `Fn` annotations has been
> implemented: position-based parameter alignment (the parser and typechecker use **the same
> alignment rule**: the first N positions of the value-level signature) / implementation-header
> annotation comparison (E1011; the author's annotation is retained and a mismatch with the
> declaration is an error) / uniform exit checking (E1012) / registration form taken from the
> declaration (names available for named arguments).

---

## Chapter 4: Generics

### 4.1 Generic Parameter Syntax

Generic parameters are part of a function type and use the same `()` syntax as ordinary parameters:

```
GenericType     ::= Identifier '(' TypeArgList ')'
TypeArgList     ::= TypeExpr (',' TypeExpr)* ','?
TypeBound       ::= Identifier
                 |  Identifier '+' Identifier ('+' Identifier)*
```

In a generic type definition, `(T: Type)` is the parameter signature of a type constructor, and
`-> Type` denotes the return type:

```yaoxiang
List: (T: Type) -> Type = { ... }
Map: (K: Type, V: Type) -> Type = { ... }
```

### 4.1.1 Container Types

Container types are generic type constructors, not built-in primitives. They receive the same
treatment as user-defined generics and are processed through a unified generic-instantiation path.
Ownership of length information is the fundamental distinction among the three container concepts:

| Type          | Length        | Semantics                                             | Foundation                                           |
| ------------- | ------------- | ----------------------------------------------------- | ---------------------------------------------------- |
| `Array(T, N)` | Type          | Fixed-length array (const generic N)                  | Core primitive (stack/inline first)                  |
| `Vec(T)`      | Runtime value | Primitive buffer with runtime length; growable        | Core primitive (contiguous heap buffer)              |
| `List(T)`     | Runtime value | Growable-list annotation under the source name `List` | Same as `Vec(T)` (source-name landing normalization) |
| `Dict(K, V)`  | Runtime value | Key-value mapping                                     | `HeapValue::Dict`                                    |

> `List(T)` is not a type independent of `Vec(T)`: since commit 22a67d93, `std/list.yx` as a whole
> uses `Vec(T)` as its foundation and no longer defines a `List` record; the source name `List` is
> uniformly normalized to the `Vec` type face in the type domain. All growable-semantics policies
> (when to grow, by how much, and whether sharing is possible) reside in the library; the compiler
> does not participate. `Vec(T)` is the minimal foundational primitive.
>
> Set(T) has been retired: it has no literals, no runtime representation, and no std.set. If the
> need arises, complete it following the Dict pattern.

Key rules:

- **The landing target of a literal is determined by context**: A bare `[...]` literal and a
  `List(T)` annotation land on the growable-list type face—the type face of the growable list has
  the single name `Vec(T)`, and the `List(T)` annotation is normalized to the same type face through
  source-name normalization. An `Array(T, N)` annotation applied directly to a literal lands on a
  fixed-length array. Landing validation: the element count must equal N and the element types must
  be compatible with T; otherwise compile-time error E1002 is reported. When N is a symbolic
  constant (a const parameter), count validation is deferred to the refinement-type stage. A
  user-defined record named `List` is no longer expanded through a `List(T)` annotation—the
  annotation uniformly lands on the `Vec` face, and field access on that record produces the formal
  diagnostic (E1053).
- **Implicit List→Array conversion is forbidden**: Fixed length is guaranteed by the type
  layer—`push` accepts only a `Vec(A)` receiver.
- **Performance hierarchy**: Performance decreases and flexibility increases from bottom to top:
  `Array` > `Vec`.
- **Index-failure contract** (runtime errors are transitional; the target state is coverage by
  compile-time refinements, using value-dependent types; see §8.5):
  - Index out of bounds, including a negative index → `E6003`
  - Missing Dict key → `E6008`
- **String indexing semantics** (#385): `s[i]` indexes characters by **Unicode scalar value (code
  point)** and produces a single-character `String`. This is the same unit used by `len` /
  `index_of` / `substring` / `chars` / `char_code` in `std.string`, so combined use does not
  introduce a unit mismatch. Out-of-bounds access, including a negative index, follows the
  index-failure contract above, `E6003`.
- **Membership `in` predicate**: Returns `Bool` without error. Its right operand covers
  List/Array/Dict(keys)/Tuple/String/Range. It is a first-class Horn predicate and the foundation
  for propositions provable at compile time by refinement types.`

In generic functions, type parameters are likewise declared in the signature, and the compiler
infers them automatically from the arguments:

```yaoxiang
map: (T: Type, R: Type) -> ((list: List(T), f: (T) -> R) -> List(R)) = ...
```

### 4.2 Generic Type Definitions

```yaoxiang
// Basic generic type
Option: (T: Type) -> Type = {
    some: (T) -> Option(T),
    none: () -> Option(T)
}

Result: (T: Type, E: Type) -> Type = {
    ok: (T) -> Result(T, E),
    err: (E) -> Result(T, E)
}

List: (T: Type) -> Type = {
    data: Array(T),
    length: Int,
    push: (self: List(T), item: T) -> Void,   // self is only a conventional name, not a keyword
    get: (self: List(T), index: Int) -> Option(T)
}
```

**`?` propagation and the `Try` interface**: `expr?` is interface-driven error propagation. The
receiver's type must implement the `Try` interface (four members: `is_failure` / `success` /
`residual` / `from_error`). On failure, the result of `from_error(residual(t))` is returned early
from the current function; on success, the expression's value is `success(t)`. The enclosing
function's return type must also implement `Try`, and its failure-residual type must match the
receiver's (`E1081` / `E1082` / `E1083`). `Result(T, E)` and `Option(T)` provide `Try`
implementations through `std.result` / `std.option` (`Option`'s failure-residual type is `Void`).
User-defined types can opt in by writing `Try(自身, T, E)` in the type body. The lowering of `?`
does not distinguish built-in types from user-defined types—the same interface and the same path are
used.

A union type's **variant set enters the checker through its definition or a `use` import**:
`Result`/`Option` must be imported with `use std.result` / `use std.option` before use (whole-module
and grouped `use std.{...}` forms are equivalent). Variant construction (in type-qualified form),
match variant destructuring, and exhaustiveness checking all use this registry as their sole
criterion; a native function signature returning `Result(Float, Error)` casts a `Generic` with the
same name, which has the same identity by name as the union type in `std.result`; after `use`, it
may be destructured in a match.

### 4.3 Generic Construction Calls and Type Inference

The field list of a generic type definition **automatically generates a constructor**: each **data
field** corresponds to one constructor argument, and the field name is the argument name. Fields
with default values may be omitted during construction, while fields without default values are
required. Function-type fields (methods) do not generate constructor arguments. Evidence fields
(§8.3) do not generate constructor arguments—their evidence is verified by the compiler at the
construction site and is not passed through an argument position.

```yaoxiang
// Type definition
Container: (T: Type) -> Type = {
    value: T,        // No default value -> constructor argument is required
    extra: T,
}
// Fully expanded form generated automatically (compiler-internal view; users need not write it):
// Container: (T: Type) -> (value: T, extra: T) -> Type = {
//     value: T = value,
//     extra: T = extra,
// }
// The expansion lists only data fields; evidence fields do not generate constructor arguments (§3.4)

// Calls: Call the automatically generated constructor
c  = Container(42, 43)            // Constructor arguments are filled in field order; T is inferred from the element = Int
c2 = Container("a", "b")          // T = String
c3 = Container(Int)(42, 43)       // Explicit type arguments + positional constructor arguments
c4 = Container(Int)(extra=43, value=42)  // Field-name style, in any order
c5 = Container(Int)()             // Empty construction: fields take default/zero values (data assigned later)

// Field default values -> constructor arguments may be omitted
Point: (T: Type) -> Type = { x: T = 0, y: T = 0 }
p  = Point(1.5, 2.5)              // T = Float, x←1.5, y←2.5
p2 = Point(Int)()                 // x=0, y=0
```

**Call rules** (single parentheses, matched positionally against the declared parameters from left
to right):

1. Arguments are matched positionally against the type declaration's parameters: a `Type` position
   accepts a type argument, while a compile-time value parameter position (such as `Int`) accepts a
   compile-time constant.
2. If any compile-time value parameter position matches successfully (a partial match), the call is
   treated as type construction: check every parameter position, and when reporting an error, report
   **the first mismatched or missing parameter in declaration order**.
3. If the arguments do not correspond to the declared parameters at all (they are all values and no
   compile-time value parameter position can match), treat the call as a constructor call:
   positional arguments fill fields in declaration order, and type parameters are inferred
   automatically from the element types.

```yaoxiang
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    _assert_rows: Assert(Rows > 0),       // Evidence field: Assert is a proof-space family (§8.3)
    data: Array(Array(T, Cols), Rows),    // Data field: Array is a data-type family
}

m: Matrix(Int, 3, 4)              // Type position: one level of type construction
m2 = Matrix(Int, 3, 4)(data=[[1,2,3,4],[5,6,7,8],[9,10,11,12]])  // Two levels: type + constructor arguments
m3 = Matrix(Int, 3, 4)()          // Empty construction (RFC-011 §9.3 pattern, data assigned later)

Matrix(42)    // ❌ Position 0: T←42 does not match (42 is not a type); position 1: Rows←42 matches;
              //    position 2: Cols is missing -> report the first error first: T expected Type, found 42
Container(42) // ❌ Missing constructor argument extra
Container(42, 43, 44)  // ❌ Too many constructor arguments
```

**Type inference**: A generic type constructor's type parameters are automatically unpacked from the
constructor arguments (`Container(42, 43)` → T=Int); a generic function's type parameters are
automatically unpacked from the argument types (`map(numbers, f)` → T=Int, R=String, see §4.1).
Explicit arguments are required when automatic unpacking is impossible.

---

## Chapter 5: Type Constraints

### 5.1 Single Constraint

```
ConstrainedType ::= '(' Identifier ':' TypeBound ')' TypeExpr
```

```yaoxiang
// Interface type definition (used as a constraint)
Clone: Type = {
    clone: () -> Clone
}

// Use of a constraint
clone: (T: Clone)(value: T) -> T = value.clone()
```

### 5.2 Multiple Constraints

> **Constraint-solving sources (RFC-011b)**: Operator constraint names (`Add` / `Subtract` /
> `Multiply` / `Divide` / `Modulo` / `Equal` / `Index`) are solved by consulting the
> interface-implementation registry— `T: Add` ≜ a registered `Add(T, T, T)` instantiation. `Equal`
> additionally has structural inference (records whose fields are all comparable are automatically
> comparable). Names such as `Zero` / `One` / `PartialOrd` do not yet have a definition source and
> are dangling constraint names.

```yaoxiang
// Multiple-constraint syntax
combine: (T: Clone + Add)(a: T, b: T) -> T = {
    a.clone() + b
}

// Sorting a generic container
sort: (T: Clone + PartialOrd)(list: List(T)) -> List(T) = {
    result = list.clone()
    quicksort(&mut result)
    return result
}
```

### 5.3 Function Type Constraints

```yaoxiang
// Higher-order function constraint
call_twice: (T: Type, F: () -> T)(f: F) -> (T, T) = (f(), f())

compose: (A: Type, B: Type, C: Type, F: (A) -> B, G: (B) -> C)(a: A, f: F, g: G) -> C = g(f(a))
```

---

## Chapter 6: Associated Types

### 6.1 Associated Type Definitions

```
AssociatedType ::= Identifier ':' TypeExpr
```

```yaoxiang
// Iterator trait (uses record-type syntax)
Iterator: (T: Type) -> Type = {
    Item: T,                    // Associated type
    next: () -> Option(T),
    has_next: () -> Bool
}

// Use of an associated type
collect: (T: Type, I: Iterator(T))(iter: I) -> List(T) = {
    result = List(T)()
    while iter.has_next() {
        if let Some(item) = iter.next() {
            result.push(item)
        }
    }
    return result
}
```

### 6.2 Generic Associated Types (GATs)

```yaoxiang
// More complex associated types
Container: (T: Type) -> Type = {
    Item: T,
    IteratorType: Iterator(T),  // Associated types may also be generic
    iter: () -> IteratorType
}
```

---

## Chapter 7: Compile-Time Generics

### 7.1 Compile-Time Value Parameters

```
LiteralType   ::= Identifier ':' Int          // Compile-time constant (candidate)
```

> The criterion is **being referenced in a type position**, rather than “having a concrete type
> annotation.” In `add: (a: Int, b: Int) -> Int = a + b`, `a`/`b` are runtime value parameters
> (neither appears in any type position).

**Terminology**: Whether a generic parameter annotated with a concrete type other than `Type` (such
as `Int`) enters compile-time evaluation depends on whether its value is referenced in a type
position (value dependence). **No `const` keyword is required** (the implementation once used “const
generic” for this, but the documentation uniformly uses “compile-time value parameter”).

> **Design basis**:
> [RFC-011 §4.1 Compile-Time Value Parameters](../../rfc/accepted/011-generic-type-system.md).

The decision is driven by **locally readable strength declarations within the signature**: when the
author writes a reference to a value parameter in a type position (`(k: N)`, `Array(T, N)`,
`Assert(N > 0)`), that reference is a strength declaration; the **quantity (q) is its mechanical
reading**. Each binding infers a quantity `q ∈ {0, 1, ω}`: q=0 means compile-time evaluation,
runtime erasure, and no slot occupancy; q=1 means linear (Move); q=ω means free (Dup)—see Chapter 11
for 1/ω. This is not implicit: the appearance of a value name in a type position is a declaration
made explicitly by the author, and is the same act as writing `b: Positive(b)` (§8.4).

A **“type position” means every `Type` subtree in a declaration**—parameter annotation types,
function return types, field types in a type body, types of inner `Fn`s, `Assert` predicates, and
argument positions in type constructions such as `Array(T, N)`. The decision traverses **all**
`Type` subtrees without distinguishing by position; missing even one subtree (for example, the
return type) would misclassify a compile-time value parameter as a runtime value parameter.

A parameter is considered **“referenced”** by namespace resolution, not by literal name comparison:

1. The identifier is first resolved in the **type namespace**—declared type names and type
   parameters (`T: Type`);
2. If it resolves to a declared type, it is unrelated to the parameter. A parameter name and a type
   name having the same spelling does **not** constitute shadowing: the value namespace and type
   namespace do not consult the same table (see the scope and shadowing rules in
   [modules](modules.md)); the two `Int`s in `(Int: Int) -> Int` belong to two different namespaces;
3. If it cannot be resolved but a parameter with the same name exists in the declared parameters,
   the strength declaration is matched and that parameter has q=0;
4. If neither applies, an error is reported: there are no bare identifiers in type positions that
   are "neither a type nor a type parameter."

Self-references are processed with a monotonic fixed point (the set only grows, for at most
|candidates| rounds).

**Slot allocation uses q as its sole input.** The call-site argument sequence and the
implementation-header binding sequence are two **derived views** of the same function:

- **Call-site argument view** = parameters − type parameters (in declaration order). A q=0 parameter
  still occupies an argument position: in `f(42)(5)`, 42 is supplied to N and 5 to n; the argument
  positions carry “the values the author supplied in declaration order.”
- **Implementation-header binding view** = parameters − type parameters − q=0 parameters (in
  declaration order). The implementation header binds only names for which a runtime value exists:
  `= (n) => n` is legal, while `= (N, n) => n` reports E1112.

E1011 and E1112 are both counted according to the **implementation-header binding view**.

| Form                                                       | Decision                            | Reason                                                                    |
| ---------------------------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------- |
| `add: (a: Int, b: Int) -> Int = a + b`                     | a/b are runtime value parameters    | They appear only in value positions, with no strength declaration         |
| `Array: (T: Type, N: Int) -> Type = { data: Array(T, N) }` | N is a compile-time value parameter | N appears in a type-construction argument position                        |
| `factorial: (N: Int) -> (k: N) -> Int`                     | N is a compile-time value parameter | N serves as the type of the inner parameter k                             |
| `Foo: (T: Type, N: Int) -> Type = { x: T }`                | N is an ordinary parameter          | N is not referenced in the type body, so there is no strength declaration |

**Core design**: Compile-time value parameters use `(N: Int)`, and compile-time value parameters use
`(k: N)`, distinguishing compile-time constants from runtime values. **The caller's obligations are
checked according to declared strength**: the validity of `f(y)` depends on whether the argument y
carries compile-time evidence (a literal, value environment, single-value pinning, a Γ equality),
not on a global analysis of f's declaration. When no evidence is present, the error is reported at
the call site and points to the q=0 slot visible in f's type. A missed candidate (one whose form is
a candidate but which is not referenced in a type position) is an ordinary parameter with no
strength declaration and is handled normally as q=1/ω, with no separate diagnostic code.

```yaoxiang
// Compile-time value parameter: N is referenced in a type position (Array length slot)
Measure: (T: Type, N: Int) -> Type = {
    data: Array(T, N),      // N appears in a type-construction argument position -> compile-time value parameter
    length: N
}

// Usage: factorial(5) is evaluated in a type position (compile time), and the result 120 is embedded in the type
arr: Measure(Int, factorial(5))  // The compiler evaluates factorial(5) = 120 at compile time

// Value dependence: N serves as the type of the inner parameter k
// N is a compile-time value parameter (it appears in the type position of (k: N));
// k is a runtime value parameter whose type is the literal type N (a single-value type).
// Single-value pinning: k's value is pinned by its single-value type and is known at compile time,
// so k - 1 carries compile-time evidence and can fill the N position of the recursive call.
factorial: (N: Int) -> (k: N) -> Int = {
    match k {
        0 -> 1,
        _ -> k * factorial(k - 1)(k - 1)
    }
}
```

### 7.2 Compile-Time Constant Arrays

```yaoxiang
// Used by matrix types
Matrix: (T: Type, Rows: Int, Cols: Int) -> Type = {
    data: Array(Array(T, Cols), Rows)
}

// Compile-time dimension validation
identity_matrix: (T: Add + Zero + One, N: Int)(size: N) -> Matrix(T, N, N) = {
    // ...
}
```

---

## Chapter 8: Conditional Types and Dependent Records

### 8.1 If Conditional Types

```
IfType        ::= 'If' '(' BoolExpr ',' TypeExpr ',' TypeExpr ')'
```

```yaoxiang
// Type-level If
If: (C: Bool, T: Type, E: Type) -> Type = match C {
    True -> T,
    False -> E
}

// Example: compile-time branching
NonEmpty: (T: Type) -> Type = If(T != Void, T, Never)
// IsTrue bridging and Assert refinement types (see §8.4 for details)
IsTrue: (b: Bool) -> Type = match b {
    true -> Void,       // ⊤, the program continues
    false -> Never,     // ⊥, divergence/compile error
}
Assert: (cond: Bool) -> Type = IsTrue(cond)
```

### 8.2 Type Families

```yaoxiang
// Compile-time type conversion
AsString: (T: Type) -> Type = match T {
    Int -> String,
    Float -> String,
    Bool -> String,
    _ -> String
}
```

### 8.3 Dependent Record Σ: Evidence Fields

A **dependent record Σ** is a record type in which “later fields may refer to earlier fields.” Σ's
fields fall into two categories:

- **Data fields**: Fields whose types fall in data space. They occupy runtime data slots and
  participate in construction and access like ordinary fields.
- **Evidence fields**: Fields whose types fall in **proof space** (propositions)—in other words, “an
  assertion awaiting proof.” They are not runtime data but compile-time evidence: when constructing
  the record, the compiler must supply a certificate verified by the proof kernel.

The sole criterion for this division is the **proof-space criterion**: normalize the field type and
take the space registered for its **result type family** under the current logical signature—`Proof`
(proposition / refinement / proof-family result) or `Data` (runtime data). A result in `Proof` ⇒
enters evidence classification; a result in `Data` ⇒ data field, **regardless of how many preceding
fields it references**. The space is determined by the logical signature's sort registration and the
library manifest, not guessed from field names, argument forms, or “predicate-like” syntax.

This section calls them evidence fields; diagnostic messages call them witness fields (E1114 /
E1115). The two terms refer to the same kind of field.

> **Design basis**: [RFC-027 §14](../../rfc/accepted/027-compile-time-evaluation-types.md) (complete
> semantics of dependent records Σ),
> [RFC-027 §4.1](../../rfc/accepted/027-compile-time-evaluation-types.md) (sort registration of
> logical signatures).
>
> **Implementation status**: Field classification for non-generic records (proof space → position →
> category), construction-site proof obligations (evidence synthesized automatically and submitted
> to the single decision unit; the current decision modes are direct evaluation / exact Γ / proof
> functions; SMT is not a proof source), propagation of quantifiers through the record model into
> the IR, and user-reachable E4018 / E2031 / E1114 / E1115 have been implemented ; instantiation
> checks for generic records, const parameters, and proof families have also been implemented
> (B.2b). Quantity representation, runtime erasure, and the criterion body of 5A were completed in
> an earlier round. Type-level `b.w` (B.3) has been implemented (admission reading, D2 ruling A);
> cross-module export (B.4) has been implemented (V1 re-verification + per-library fingerprint
> comparison; translation/bridging awaits the §4.1 kernel). The `evidence_ref` / `certificate_ref`
> slots **are not added with B.3**; B.4 follows D1 ruling A and **still does not materialize the two
> slots** (there is no producer, pending the §4.1 kernel batch); B.2's explicit evidence entry point
> is a proof function in a constraint, not a constructor argument. Illegal positions at declaration
> reuse E1092 / E1042 (D1 ruling).

#### 8.3.1 Field Position Rules: Proof-Space Criterion

Suppose a record `R` has fields `f₀, f₁, …, fₙ₋₁` in source order, and field `fᵢ` has type `Tᵢ`.
Classification proceeds in three steps: **first determine the space (proposition family or data
family), then determine the argument position (preceding / self / forward), and finally determine
the field category**.

**Step 1: Determine the space.** Normalize `Tᵢ` and take the space registered for its result type
family under the current logical signature:

- If the space is `Proof` (proposition / refinement type / `Assert` / `Terminates` / proof-family
  result), enter evidence classification;
- If the space is `Data` (`Int`, `Array`, `Vec`, an ordinary record, or an **application of a
  data-type family**), it is a **data field**, regardless of how many preceding fields it
  references.

The `n` in `data: Array(Int, n)` refers to a preceding data field and changes the “data-slot
length”; it does not “generate a proof.” Classifying it as evidence would erase the buffer from the
runtime layout—this misclassification is precisely what this rule is intended to eliminate.

**Step 2: Determine the position** (applies only when the space is `Proof`). There are three cases
based on the positions targeted by the arguments:

- All arguments are **strictly preceding data fields** `fₕ (h < i)`, compile-time constants,
  compile-time value parameters, or type parameters ⇒ Step 3 classifies the field as evidence (a
  compile-time value parameter takes a concrete constant after instantiation and is counted as a
  compile-time constant; §8.3.3);
- The arguments **are `fᵢ` itself** (a self-referential refinement such as `v: Pos(v)`) ⇒ Step 3
  classifies it as a **data field (admission)**: the field carries a value, and the constraint
  merely checks that value rather than proving a fact elsewhere;
- A forward reference to a later field, a reference to another evidence field, or using `fᵢ` itself
  as an evidence argument while mixing it with other fields (SelfMixed) ⇒ rejected at declaration.

**Step 3: Determine the category.**

| #   | Form                                                                                                                                                                                              | Classification                                                 | Runtime Layout                                                                                                           |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| 1   | Space `Proof`; all arguments are strictly preceding data fields / compile-time constants / compile-time value parameters / type parameters (positive example `w: Pos(v)`)                         | **Evidence field**                                             | Occupies no slot; `base` does not enter the runtime layout                                                               |
| 2   | Space `Data`: ordinary value types (`n: Int`), data-type family applications (positive example `data: Array(Int, n)`), and ordinary records                                                       | **Data field**                                                 | Occupies a data slot                                                                                                     |
| 3   | Space `Proof`, but the arguments are `fᵢ` itself (self-referential refinement `v: Pos(v)`)                                                                                                        | **Data field (admission)**                                     | Occupies a data slot; the constraint is checked at the construction site under the existing refinement obligation (§8.4) |
| 4   | Space `Proof`, but there is a forward reference to a later field, a reference to another evidence field, or `fᵢ` itself is used as an evidence argument while mixed with other fields (SelfMixed) | **Illegal**: rejected at declaration, with no silent downgrade | Produces no field                                                                                                        |

The four rows do not overlap: Row 2 means that “ordinary value type / data family” is always a data
field; Row 3 is the admission data field for a “proposition family with self-reference”; Row 4 means
that “proposition family with an illegal position” is always rejected at declaration. **There is no
path in which “a forward reference also counts as a data field”**—a forward reference occupies
neither a data slot nor a runtime data index.

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }     // Space Proof

Box: Type = {                         // Positive example: w is evidence
    v: Int,          // Data field
    w: Pos(v),       // Evidence: Pos is a Proof family, and v is a strictly preceding data field
    z: Int,          // Data field; runtime index = 1 (skipping w)
}

Buf: Type = {                         // Negative example: data is still a data field
    n: Int,                 // Data field
    data: Array(Int, n),    // Data field: Array is a Data family; n only determines the length and does not generate a proof
}

Admission: Type = {                   // Self-referential refinement: a data field, not evidence
    v: Pos(v),           // Proof family, but the argument is itself => admission (Row 3 of the table)
}
```

**Evidence fields may depend only on strictly preceding data fields.** Their arguments must not
reference another evidence field, a later field, or the field itself. This constraint guarantees
that, when the construction site reaches the field in declaration order, all arguments already have
compile-time values, the proposition is closed, and it may be submitted to the proof kernel for
verification.

**`base` does not enter the runtime layout.** The base type of an evidence field (the `base` of a
refinement type) is type information used solely for kernel equality and normalization; a runtime
slot is never allocated for that field. Evidence fields also have no default value—they have no
runtime value to supply.

#### 8.3.2 Construction-Site Obligations and Proofs

**Source-level construction has only one form: data arguments.** Evidence fields **occupy no
constructor argument position**—there is neither a “pass the witness as a value” form nor an
“evidence argument position.” Construction arity counts only data fields: **compile-time arity =
runtime arity = number of data fields**.

**Evidence is not a constructor argument; it comes from a proof obligation automatically generated
at the construction site.** When constructing a record, the compiler generates one proof obligation
for each evidence field:

1. Take the compile-time value of the strictly preceding data field referenced by that field's
   arguments;
2. Substitute it into the field's proposition to obtain a closed proposition (`Pos(3)` reduces to
   `3 > 0`);
3. Submit it to the proof kernel for verification against the current logical signature (RFC-027
   §4).

The decision is three-valued:

| Decision Result | Compile-Time Behavior                                                                  |
| --------------- | -------------------------------------------------------------------------------------- |
| Proved          | Passes; the certificate is retained at compile time and erased at runtime              |
| Disproved       | Compile error + counterexample (**E4018**)                                             |
| Unproven        | Compile error + unresolved proposition + reason + evidence-supplement hint (**E2031**) |

**Unproven does not mean that the proposition is false, nor does it allow the program through.**
Evidence is supplemented by **independent declaration**, not by rewriting the construction
expression: write an **independent proof function** whose return type is the proposition, or
register a **named proof** in the proof library, and reference it from the construction obligation
(RFC-027 §4.3). There is no form that “fills in an incorrect witness value”—evidence fields have no
argument position at construction sites. Passing an extra evidence argument at source level
(`Box(3, 5, evidence)`) matches no data-parameter slot and produces an argument error in the E1010 /
E1014 family; it is never silently ignored.

A self-referential refinement field (`v: Pos(v)`) is a data field: its constraint is checked at the
construction site under the existing refinement obligation (§8.4). It produces no evidence
obligation and does not change the field's runtime index.

#### 8.3.3 Generic Records: Proof Family Parameter `P: T -> Proposition`

A generic record may carry a **proof family parameter** `P`, whose kind is `T -> Proposition`: it
accepts a type parameter and returns a proposition. `Proposition` is a sort alias for the `Proof`
space in the logical signature (RFC-027 §4.1), not a source-level type name. The source-level syntax
is identical to that of an ordinary type-level function parameter, and the kind constraint is
checked at declaration and instantiation:

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

Cell: (T: Type, P: (T: Type) -> Type) -> Type = {
    v: T,        // Data field
    w: P(v),     // Evidence: P is a Proof family, and v is a strictly preceding data field
}
```

- `P`'s kind comes from the same source as the criterion in §8.3.1: **the result space must be
  `Proof`**. Passing a data-type family (such as `Array`) as `P` violates the kind and is rejected
  directly at declaration or instantiation—this is a type error, not a degradation of `w` into a
  data field.
- `P` is a compile-time parameter position and occupies no runtime slot. When `Cell(Int, Pos)` is
  instantiated, `P` is bound to the proof family `Pos`, the proposition for `w` becomes `Pos(v)`,
  and evidence classification proceeds exactly as in §8.3.1.
- The decision is rerun **after instantiation**.
- When `P` is unbound (the generic is not instantiated), `w`'s result space remains `Proof` (the
  kind has been declared), but the proposition is open, so the construction site returns Unproven—it
  is neither silently allowed through nor degraded into a data field.

#### 8.3.4 Cross-Module Export

When a record containing evidence fields is used across modules, its propositions and evidence are
exported together with the type definition, and the importer does not infer them again from field
names. The exported artifact carries: the kinds of type-family parameters (including proof family
parameters), the proof obligation for each evidence field, and the evidence slot for each evidence
field—the proposition, the explicit evidence source or verified certificate, and the hash of the
logical signature that produced it.

The importer verifies these propositions using **its own current logical signature**: if the
signature hashes differ, RFC-027 §4.1's three explicit paths are used—translation items, bridging
axioms, or reproof under the importer's signature. The importer must not directly reuse the
exporter's conclusion.

A referenced proof-library entry must appear in the importer's library list; otherwise the
conclusion is Unproven, and the diagnostic suggests registering the library or writing a bridging
axiom.

> **Implementation status (V1)**: The current implementation performs only importer-side reproof +
> per-library source-fingerprint comparison; translation items and bridging axioms await RFC-027
> §4.1's kernel; the `evidence_ref`/`certificate_ref` slots are not materialized (D1 A), and
> `signature_hash` is the export-side evidence-payload fingerprint.

#### 8.3.5 Type-Level Use and Value-Level Rejection

Evidence fields **may only be used at the type level**. A type-level `b.w` is **user-writable
type-level syntax** referring to the field's **evidence item** (proof item), not a runtime value: it
points to the evidence reference registered for that field and may serve as a premise for another
proposition. The semantics of V1 are **admission** (the evidence slot's proposition was proved at
the construction site; see 6.9.5-B.3 §5), not replay against the logical signature (§4.2 is not
implemented).

```yaoxiang
Pos: (v: Int) -> Type = { v > 0 }

Box: Type = {
    v: Int,
    w: Pos(v),
}

// Type-level use: treat bb.w as an evidence premise, not as a value
Holds: (bb: Box) -> Type = { bb.w }
needW: (b: Box, h: Holds(b)) -> Int = { b.v }
```

**Reading an evidence field at the value level is always rejected**: reading `b.w` in a value
expression reports **E1114** (`witness_field_not_readable`). A field path is not a value term, and
neither the evaluator nor the runtime representation materializes a value for it. When runtime data
is required, define the field as an ordinary data field.

```yaoxiang
b = Box(3)
x = b.w        // ❌ Value-level read of a witness field -> E1114
```

> **Design basis**: [RFC-027 §14.5](../../rfc/accepted/027-compile-time-evaluation-types.md) (item
> form for type-level use, and replacement of the 4A rule that “there is no user syntax at the type
> level”). The syntax and parsing of type-level field paths have been implemented: type positions
> accept a single `ident.ident`; value-level reads still report E1114.

#### 8.3.6 Immutability, Erasure, and Diagnostic Codes

**5A: A record containing evidence fields is immutable as a whole.** Data fields must not declare
`mut`, undergo field assignment, be borrowed through `&mut`, or serve as the receiver of a write
method (including an automatic write borrow). Otherwise, the evidence's proposition could become
invalid because a field was modified. Violations report **E1115** (`witness_record_immutable`).
Records without evidence fields are not subject to this restriction.

**Erasure.** Evidence fields occupy no runtime slots; the runtime layout contains only data fields.
Proof certificates are retained at compile time and completely erased at runtime (RFC-027 §13).
Runtime data indices count only data fields—the data index of `z` in a record `{ v, w, z }` is 1
(skipping witness field `w`). Boolean checks in runtime mode (§8.4) are unrelated to evidence: they
check runtime values, not certificates.

**Division of diagnostic codes** (each code governs one aspect and does not replace another):

| Code      | Trigger                                                                       | Semantics                                                                  |
| --------- | ----------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| **E4018** | The construction site's evidence proposition is disproved                     | A refinement predicate is violated; a counterexample is attached           |
| **E2031** | The construction site's evidence proposition is Unproven (refinement channel) | The refinement constraint cannot be proved; explicit evidence is requested |
| **E1114** | Value-level read of an evidence field                                         | Evidence fields cannot be read at the value level                          |
| **E1115** | Mutable write to an evidence record                                           | The record is immutable as a whole                                         |
| **E4023** | General Unproven outside the refinement channel                               | General unprovability, with the proposition, reason, and location          |

**Declaration-time rejection list** (consistent item by item with the four-category table in
[RFC-027 §14.6](../../rfc/accepted/027-compile-time-evaluation-types.md)): when a field in the
`Proof` space has one of the following forms, it is rejected directly at its declaration; it does
not proceed to the construction site and is not silently degraded into a data field:

| #   | Rejected Form                                                                                                | Description                                                                                                        |
| --- | ------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| 1   | Forward reference to a later field `fₕ (h > i)`                                                              | Illegal position                                                                                                   |
| 2   | Reference to another evidence field as an argument                                                           | Illegal position                                                                                                   |
| 3   | Using `fᵢ` itself as an evidence argument while mixing it with other fields (SelfMixed, such as `P(fᵢ, fₕ)`) | Illegal position; pure self-reference `P(fᵢ)` is the admission data field from Row 3 of §8.3.1 and is not rejected |
| 4   | The kind of proof family parameter `P` is a data-type family (§8.3.3)                                        | Kind mismatch; a type error at declaration/instantiation                                                           |

**Evidence fields must not have default values** (`w: Pos(v) = expr`, DefaultOnEvidence): evidence
fields have no runtime value to supply, and the construction view has no argument position for them,
so a default value is rejected at declaration. This is an independent field-declaration check; it is
not merged into the four categories above and is not silently treated as a “data field with a
default value.” `StructFieldInfo.has_default` is always `false` for a witness. The default-value
rules in §3.1.1 (fields with defaults may be omitted during construction, while fields without
defaults are required) apply only to data fields.

Applications of data-type families in the `Data` space and pure self-referential refinements in the
`Proof` space (`v: Pos(v)`, admission) are both legal data fields and do not constitute illegal
positions. When a generic is uninstantiated, its proposition is open, so the construction site
returns Unproven (§8.3.3), not a declaration-time rejection.

### 8.4 Assert Refinement Types and assert Assertions

`assert` and `Assert` are two sides of the same refinement primitive—the dispatch pipeline
automatically selects between them according to whether the predicate's free variables are
compile-time accessible.

**Core signature**: `assert: (cond: Bool, ?msg: String | Error) -> Assert(IsTrue(cond))`

**Dispatch rules**:

| Criterion                                                                                 | Mode        | Behavior                                                                                           |
| ----------------------------------------------------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------- |
| All free variables are known at compile time (generic parameters, compile-time constants) | CompileTime | Enters the proof pipeline: true → erased to Void, false → compile error (Never is uninhabited)     |
| Runtime free variables exist (function parameters, external input)                        | Runtime     | Inserts a runtime Bool check and injects refinement facts into the flow-sensitive assumption set Γ |

Dispatch is an instance of **checking according to declared strength** (§7.1) at the predicate
position. The same principle covers the entire strength ladder: classical types without a strength
declaration do not enter the proof pipeline and undergo no quantity inference; predicate annotations
(this section), q=0 slots (§7.1), dependent-record fields (§8.3), and relational predicates each
bear the corresponding checks according to their declared form. Cost follows the strength of the
declaration rather than being determined by global analysis.

**Flow-sensitive assumption set Γ**:

The compiler maintains a set of known propositions at each control-flow point:

```yaoxiang
assert(x > 0)       // Γ = {x > 0}
y = x + 1           // Γ = {x > 0, y > 1}  ← SP propagation
mut x = x - 5       // Γ = {}  ← mut kill set: the old assumption is invalidated
```

After a `mut` variable is assigned, all assumptions involving that variable are removed (kill set).
At branch confluence, Γ is the intersection of the branches.

### 8.5 Terminates: Termination-Measure Predicates

`Terminates` is a **built-in predicate** and, like `Int` and `Never`, belongs to the core primitives
(a built-in name, not a keyword). It binds a **measure** to a computation, declares that the
computation terminates, and provides a witness of termination.

**Form**: Two arities of the same predicate:

| Form                    | Anchor                            | Use                                                                                                                                      |
| ----------------------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `Terminates(m)`         | The name of the enclosing binding | Default form—self-recursive functions, loops                                                                                             |
| `Terminates(FnType, m)` | Explicit function type            | Used when the measure ownership must be stated explicitly (the measure is defined elsewhere, or one measure serves several computations) |

```yaoxiang
// Measure: an ordinary function; unit-testable, reusable, and absent from runtime
gcd_measure: (a: Int, b: Int) -> Int = { b }

// Binary form: the measure is defined elsewhere, with explicit ownership
gcd: Terminates((a: Int, b: Int) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}

// Unary form: the anchor is the binding name, and the measure is an expression in scope
// The loop body is a `{}` block whose value is given by its tail expression (spec §2.9): the body's tail must contain an expression for it not to be `Void`
loop: (n: Int) -> Int = {
    mut i = 0
    acc: Terminates(n - i) = while i < n {
        i = i + 1
        i
    }
    return acc
}
```

**Semantics**: `Terminates(m)` refines the value type of the computation annotated at its type
position. The obligation falls on that computation—for a function, on each recursive call site; for
a loop, on the back edge—and in both cases requires that “the next state's measure is strictly less
than the current state's measure,” checked under the path guard at that point.

The obligation at a call site is `m(callee_args) < m(caller_args)`; the obligation on a back edge is
`m(next iteration) < m(current iteration)`. The two have the same form.

> **Why loops are covered**: A loop is an anonymous construct and usually cannot be referred to. Its
> binding name is its name—the `acc` in `acc: Terminates(n - i) = while ...` provides the anchor, so
> the loop can be referred to. This is why the unary form of `Terminates` applies to loops.

**Measure**: The return type is unrestricted (natural numbers are not required); strict decrease is
determined by a well-founded order available on that type. Whether the measure is well-founded—for
example, whether it is `>= 0` when returning `Int`—is an **independent obligation**, determined by
the compile-time proof pipeline just like the decrease obligation.

**Trigger**: Termination checking is triggered by **refinement types**—once a type is refined, it
enters verification mode. Ordinary types that have not been refined (such as bare `while` loops or
functions without refinement signatures) do not enter verification mode and do not generate
termination obligations.

**Automatic exploration first**: The compiler first attempts to discover a measure automatically
(four templates: linear ranking functions, predicate-violation counts, bounded increasing/decreasing
measures, and multiplicative scaling); an explicit `Terminates` is needed only when automatic
exploration fails.

**Runtime representation**: A pure compile-time entity, erased with the witness and absent from the
runtime binary.

> See [RFC-027 §6.9](../../rfc/accepted/027-compile-time-evaluation-types.md) (semantics) and
> [RFC-027a](../../rfc/accepted/027a-termination-explicit-measure.md) (implementation mechanism) for
> the complete design.

---

## Chapter 9: Type Unions and Intersections

### 9.1 Type Unions

```
TypeUnion     ::= TypeExpr '|' TypeExpr
```

### 9.2 Type Intersections

```
TypeIntersection ::= TypeExpr '&' TypeExpr
```

**Syntax**: The type intersection `A & B` denotes a type that satisfies both A and B.

```yaoxiang
// Interface combination = type intersection
DrawableSerializable: Type = Drawable & Serializable

// Use of an intersection type
process: (T: Drawable & Serializable)(item: T, screen: Surface) -> String = {
    item.draw(screen)
    return item.serialize()
}
```

---

## Chapter 10: Function Overloading and Specialization

### 10.1 Function Overloading

```yaoxiang
// Basic specialization: use function overloading (the compiler selects automatically)
sum: (arr: Array(Int)) -> Int = {
    return native_sum_int(arr.data, arr.length)
}

sum: (arr: Array(Float)) -> Float = {
    return simd_sum_float(arr.data, arr.length)
}

// Generic implementation
sum: (T: Add)(arr: Array(T)) -> T = {
    result = Zero::zero()
    for item in arr {
        result = result + item
    }
    return result
}
```

### 10.2 Platform Specialization

```yaoxiang
// Platform type enumeration (defined by the standard library)
Platform: Type = { X86_64: () -> Platform, AArch64: () -> Platform, RISC_V: () -> Platform, ARM: () -> Platform, X86: () -> Platform }

// P is a predefined generic parameter name representing the current compilation platform
sum: (P: X86_64)(arr: Array(Float)) -> Float = {
    return avx2_sum(arr.data, arr.length)
}

sum: (P: AArch64)(arr: Array(Float)) -> Float = {
    return neon_sum(arr.data, arr.length)
}
```

---

## Chapter 11: Type Attributes

YaoXiang has only one type-attribute distinction: linear versus copyable. It is inferred
automatically by the compiler.

### 11.1 Move (Default Ownership Transfer)

All types follow Move semantics by default. Assignment, argument passing, and return all transfer
ownership.

```yaoxiang
// A struct containing a heap-buffer field does not derive Dup (the field falls to Move) -> Move by default
Buf: Type = { data: Vec(Float) }
b: Buf = Buf([1.0, 2.0])
q = b           // Move; b can no longer be read
```

### 11.2 Dup (Shallow Copy: Copy the Handle, Share the Data)

**The Dup attribute applies to reference/token types and internally reference-counted handle value
types**. Assignment of a Dup type performs a shallow copy—the handle/token is copied while the
underlying data is shared. Multiple holders point to the same data.

| Type            | Attribute | Description                                                                                |
| --------------- | --------- | ------------------------------------------------------------------------------------------ |
| `&T`            | Dup       | Zero-sized read token; copying the token gives multiple views onto the same data           |
| `ref T`         | Dup       | Rc/Arc copy = increment the reference count and share the heap data                        |
| String, Bytes   | Dup       | Internal reference counting; assignment copies the handle and shares the underlying buffer |
| `&mut T`        | Linear    | Zero-sized write token; exclusive access and non-copyable                                  |
| struct          | Derived   | Dup if all fields are copyable (primitive value types ∪ Dup); otherwise Move (#398)        |
| tuple           | Derived   | Determined element by element, using the same rule as structs (#398)                       |
| All other types | Move      | Default ownership transfer                                                                 |

**Primitive value types** (`Int`, `Float`, `Bool`, `Char`) receive special treatment built into the
compiler: assignment automatically copies the value, and the two values are completely independent.
This is native compiler behavior and is not part of the Dup type attribute.

**Derivation rules** (finalized in #398)—the formulation “automatically derive Dup when all fields
are Dup” cannot be executed literally: primitive fields such as `Int` are not themselves Dup, so
`{ x: Int, y: Int }` would be misclassified as Move. The executable formulation is:

1. **Copyable field set** = primitive value types (`Int` / `Float` / `Bool` / `Char` / `Range`) ∪
   Dup (`&T`, `ref T`, `String` / `Bytes`, function values (#352), and composite types already
   classified as Dup);
2. **struct**: If all fields belong to the copyable field set, derive Dup; if **any** field falls
   into Linear (`&mut T`) or Move (a nested Move struct / containers such as Vec and Dict /
   resources), the whole struct remains Move—there is no intermediate “partially copyable” state.
   Evidence fields have no runtime value and do not participate in derivation (§8.3);
3. **tuple**: The same rule as structs, determined element by element; an empty tuple (the unit) is
   `Void`;
4. **Derivation is recursive**: When a field has a named type (such as `target: Point`), its
   definition is expanded before classification; `A = { b: B }` follows B's derived result. Cyclic
   aliases conservatively fall to Move at the depth limit;
5. **Outside the scope of derivation** (remain Move and are handled separately): containers (`Vec` /
   `Dict` / `Set` / `Option` / `Result` / `Array`) and enums.

```yaoxiang
// &T: Dup, may be freely aliased
view: &Point = &p
view2 = view     // Dup: copies the token; both remain valid
print(view.x)    // Usable
print(view2.x)   // Usable

// &mut T: Linear, non-copyable
mut_ref: &mut Point = &mut p
// r2 = mut_ref  // ❌ &mut T is not Dup and cannot be copied
```

### 11.3 Clone (Explicit Deep Copy) and Its Relationship to Dup

**Clone** is an explicit deep-copy interface. Every type may implement Clone and provide a
`.clone()` method.

```yaoxiang
// Clone interface definition (standard library)
Clone: Type = {
    clone: () -> Clone
}

// Usage
p: Point = Point(1.0, 2.0)
backup = p.clone()    // Deep copy; p remains usable
p2 = p.clone()        // May be cloned multiple times
```

**The difference between Dup and Clone**:

|                            | Dup                                                               | Clone                                                 |
| -------------------------- | ----------------------------------------------------------------- | ----------------------------------------------------- |
| **Semantics**              | Shallow copy: copy the handle/token and share the underlying data | Deep copy: create a complete independent copy         |
| **Invocation**             | Implicit (automatic on assignment/argument passing)               | Explicit (`.clone()`)                                 |
| **Effect of modification** | Changes are mutually visible (shared underlying data)             | Changes do not affect each other (independent copies) |
| **Applicable types**       | `&T` tokens, `ref T`                                              | Any type implementing the Clone interface             |
| **Cost**                   | Zero overhead (a token is a zero-sized type)                      | Depends on the type                                   |

**Dup does not imply Clone, and Clone does not imply Dup**—they are two orthogonal concepts:

```yaoxiang
// Dup type: copies the token, and the underlying data is shared
view: &Point = &p
view2 = view        // Dup: copies the token; both point to the same p
print(view.x)       // Usable
print(view2.x)      // Usable; both observe the same data

// Primitive value type: the compiler automatically copies the value (not Dup)
x: Int = 42
y = x               // Value copy; x and y are completely independent
print(x)            // Usable

// Clone: explicit deep copy, creating an independent copy
p: Point = Point(1.0, 2.0)
q = p.clone()       // Clone: deep copy; p remains usable

// Non-Dup type (a field falls to Move and is not derived): Move transfers ownership
buf: Buf = Buf([1.0, 2.0])
buf2 = buf          // Move: Buf contains a Vec field and does not derive Dup (see the derivation rules in §11.2)
```

**Design intent**:

- Dup is for token/reference types and solves the problem of “multiple views onto the same data.”
- Clone is for cases requiring an independent copy; making the call explicit makes the cost visible.
- Copying primitive value types (`Int`/`Float`/`Bool`/`Char`) is built into the compiler and is not
  part of Dup.
- User-defined types default to Move (zero-copy, high performance); Dup is derived automatically
  when all fields are copyable (see the derivation rules in §11.2).

## Chapter 12: Borrow Token Types

### 12.1 Core Concepts

`&T` and `&mut T` are **zero-sized compile-time token types**. They are not “references,” but
“type-level proofs of access permission.”

```
&T      →  零大小，冻结源数据（禁止 WriteToken 在此期间获取），
          冻结保证下多份只读安全 → Dup（可复制）
&mut T  →  零大小，独占读写（禁止任何其他令牌），
          独占访问下复制无意义 → Linear（非 Dup）
```

**Key properties**:

- A token is an **ordinary type** and follows the same scope rules as every other type.
- No lifetime annotation `'a` is needed.
- No dedicated borrow checker is needed—the type attributes (Dup/Linear) naturally infer
  permissions.
- It disappears completely after compilation, with zero runtime overhead.

### 12.2 Basic Usage

```yaoxiang
// Method side: declaring the parameter type determines the required permission
Point.print: (self: &Point) -> Void = {
    print(self.x)               // The &Point token grants read permission
    print(self.y)
}

Point.shift: (self: &mut Point, dx: Float, dy: Float) -> Void = {
    self.x = self.x + dx        // The &mut Point token grants write permission
    self.y = self.y + dy
}

// Call side: the compiler automatically chooses a borrow or Move
p = Point(1.0, 2.0)
p.print()                       // The compiler automatically creates an &Point token
p.shift(1.0, 1.0)               // The compiler automatically creates an &mut Point token
p.print()                       // OK; the previous token was released when the shift call ended

// Multiple &T tokens may coexist—Dup types allow free copying
distance: (a: &Point, b: &Point) -> Float = {
    sqrt((a.x - b.x)**2 + (a.y - b.y)**2)
}
d = distance(p, p2)
```

### 12.3 Token Scope and Propagation

Tokens are ordinary types and therefore support all operations available to ordinary types:

**Returning a token**—the token propagates together with the return value:

```yaoxiang
// ✅ The child token is returned together with the parent token
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)
}

p = Point(1.0, 2.0)
(px_ref, p) = p.get_x()        // The token is returned to the caller
print(px_ref)                    // OK; the token is still in scope
```

**Storing it in a struct**—a struct may carry token fields:

```yaoxiang
// ✅ A struct carries a token as a field
Window: Type = {
    target: Point,
    view: &Point,              // Token field—holds a read-only view of target
}
```

**Closures do not capture; context is fixed at the creation site**—a closure consumes only its own
parameters. When outer data is needed, currying fixes the value into the closure at the creation
site:

```yaoxiang
// ✅ Context is fixed through currying: threshold is a parameter, and gt_point(threshold) fixes the value into the closure at the creation site
gt_point: (t: Float) -> (p: Point) -> Bool = (p) => p.x > t
filter_by_threshold: (items: List(Point), threshold: Float) -> List(Point) = {
    items.filter(gt_point(threshold))
}
```

> Note: After a closure (function value) escapes, the scope of its definition may have ended, so it
> must not implicitly capture outer variables. However, the scope at the call site (creation site)
> necessarily remains alive, and fixing the context there as a value inside the closure is safe.

### 12.4 Automatic Borrow Selection

At the call site, the compiler selects automatically according to the following priorities:

```
1. 如果实参后续还有使用 → 优先创建令牌（&T 或 &mut T，根据方法签名）
2. 如果实参后续不再使用 → Move
3. 优先匹配顺序：&T < &mut T < Move
```

```yaoxiang
p = Point(1.0, 2.0)
p.print()          // The parameter type of print is &Point -> the compiler creates an &Point token
p.shift(1.0, 1.0)  // The parameter type of shift is &mut Point -> the compiler creates an &mut Point token
p2 = p             // No subsequent use -> Move
```

**Method receivers follow signature semantics** (following the receiver-spelling convention of
RFC-011a): a receiver of `&T` → a read-only borrow token; `&mut T` → a mutable borrow token; by
value → Move (consumes the receiver). Borrow tokens produced at a call site are released when the
call ends (transient; interval semantics in §12.5). An interface's borrow receiver is explicitly
declared by the interface author as `&Self`, and after `Self ↦ impl type` substitution, the impl
signature must exactly match the interface (RFC-011a §3).

### 12.5 Token Conflict Detection

Token conflict detection is a **borrow Horn proposition** (RFC-009a), not an independent
flow-sensitive analysis. The compiler automatically generates borrow propositions
(`borrow_conflict`/`use_after_move`/`use_after_drop`/`mut_violation`) and submits them to the proof
pipeline for verification. Token liveness is the interval `[created_at, last_use]` (see RFC-009a
§Reverse BFS Liveness Analysis):

```yaoxiang
// ❌ An &mut token and a derived &T token cannot be active simultaneously
bad_alias: (p: &mut Point) -> Void = {
    p.x = 10.0                   // ✅ Normal use of WriteToken
    print(p.y)
}

// ✅ The token's scope ends automatically
good_seq: (p: &mut Point) -> Void = {
    {
        // Inner scope
        print(p.x)               // Uses &mut Point
    }
    // The inner scope ends
    p.x = 10.0                   // ✅ WriteToken is still usable
}

// ❌ The same argument cannot simultaneously produce an &mut token and another token
alias_bad: (a: &mut Point, b: &Point) -> Void = { ... }
p = Point(1.0, 2.0)
alias_bad(p, p)                  // ❌ p simultaneously derives an &mut token and an & token
```

### 12.6 Compiler Internals: Branding Mechanism

Users never encounter branding. Internally, the compiler assigns every token a unique compile-time
identifier:

```
用户看到的编译器内部表示
────────────────────────────────────────
&Point         →  ReadToken(Point, #N)    // #N 是编译期唯一整数
&mut Point     →  WriteToken(Point, #M)   // #M 是编译期唯一整数
```

The purposes of branding are:

- **Forgery prevention**: Tokens may only be obtained from an owner's capsule and cannot be
  fabricated from nothing.
- **Provenance tracking**: A derived `&Float` from field access carries a derived brand
  (`#N.field_x`), allowing the compiler to trace it back to the parent token.
- **Conflict detection**: A WriteToken and a derived ReadToken from the same source cannot be active
  simultaneously.

Branding disappears completely after monomorphization and inlining. It does not exist in the
generated machine code. **Zero runtime overhead.**

### 12.7 Token Sum Types

```
&BorrowToken ::= &T          // ReadToken (freezes source data → safe to Dup)
               | &mut T      // WriteToken (exclusive read/write → Linear)
```

### 12.8 Borrow Tokens vs ref

|                 | `&T` / `&mut T`                                                     | `ref`                                             |
| --------------- | ------------------------------------------------------------------- | ------------------------------------------------- |
| Purpose         | Look at it / modify it in place                                     | Shared ownership                                  |
| Scope           | Follows the scope of the token value                                | Crosses scopes                                    |
| Cost            | Zero overhead (a zero-sized type that disappears after compilation) | Rc or Arc (the compiler chooses)                  |
| Escaping        | Possible (tokens propagate through return values/structs)           | Intended for escaping                             |
| Cross-task      | Not possible (tokens do not yet support cross-task transfer)        | Possible (the compiler automatically chooses Arc) |
| Cycle detection | Not applicable                                                      | Silent within a task; cross-task lint             |

> Note (undefined): How to read the contents after creating a ref (dereferencing/method/automatic
> behavior) has not yet been defined in the specification. In the current implementation, `*a`
> reports E1052. It will be added to this section once defined.

---

## Appendix: Type Definition Quick Reference

### A.1 Type Definitions

```
// === Record types (curly braces) ===

// Record type
Point: Type = { x: Float, y: Float }

// Record type with variants (using function fields)
Result: (T: Type, E: Type) -> Type = { ok: (T) -> Result(T, E), err: (E) -> Result(T, E) }

// === Dependent records Σ (evidence fields, see §8.3) ===

// Compile-time predicate + evidence field: w occupies neither a constructor argument position nor a runtime data slot
Pos: (v: Int) -> Type = { v > 0 }
Box: Type = { v: Int, w: Pos(v) }

// === Interface types (curly braces, all fields are functions) ===

// Interface definition
Serializable: Type = { serialize: () -> String }

// Type implementing an interface
Point: Type = {
    x: Float,
    y: Float,
    Serializable    // Implements the Serializable interface
}

// === Function types ===

Adder: Type = (Int, Int) -> Int

// === Termination measures (built-in predicates, see §8.5) ===

// Unary: the anchor is the binding name (self-recursive functions, loops)
// The body's tail must provide a value—the value of `while` = the value of the loop-body block = the tail expression (spec §2.9)
loop: (n: Int) -> Int = {
    mut i = 0
    acc: Terminates(n - i) = while i < n { i = i + 1; i }
    return acc
}

// Binary: explicit ownership of the measure (the measure is defined elsewhere)
gcd_measure: (a: Int, b: Int) -> Int = { b }
gcd: Terminates((a: Int, b: Int) -> Int, gcd_measure) = {
    if b == 0 { return a }
    return gcd(b, a % b)
}
```

### A.2 Generic Syntax

```
// Generic type
List: (T: Type) -> Type = { data: Array(T), length: Int }
Result: (T: Type, E: Type) -> Type = { ok: (T) -> Result(T, E), err: (E) -> Result(T, E) }

// Generic function
map: (T: Type, R: Type)(list: List(T), f: (T) -> R) -> List(R) = { ... }

// Type constraint
clone: (T: Clone)(value: T) -> T = value.clone()
combine: (T: Clone + Add)(a: T, b: T) -> T = body

// Associated type
Iterator: (T: Type) -> Type = { Item: T, next: () -> Option(T) }

// Compile-time generic: N is referenced in a type position (k: N) -> compile-time value parameter
factorial: (N: Int)(k: N) -> Int = { ... }
Measure: (T: Type, N: Int) -> Type = { data: Array(T, N), length: N }

// Proof family parameter: the kind is T -> Proposition (the result space must be Proof)
Cell: (T: Type, P: (T: Type) -> Type) -> Type = { v: T, w: P(v) }

// Conditional type
If: (C: Bool, T: Type, E: Type) -> Type = match C { True -> T, False -> E }

// Function specialization
sum: (arr: Array(Int)) -> Int = { ... }
sum: (arr: Array(Float)) -> Float = { ... }
```

### A.3 Type Attribute Quick Reference

```
// === Move (default) ===
// All types default to Move. Assignment, argument passing, and return all transfer ownership

// === Primitive value types (built into the compiler) ===
Int, Float,     // Assignment automatically copies the value; the two values are completely independent
Bool, Char      // Not Dup; built-in compiler handling of primitives

// === Dup (shallow copy: copy the handle, share the underlying data) ===
&T              // Zero-sized read token; copying the token = multiple views onto the same data
ref T           // Rc/Arc copy = increment the reference count and share the heap data
String, Bytes   // Internal reference counting; copying the handle shares the underlying buffer
struct / tuple  // Derived: all fields ∈ (primitive value types ∪ Dup) -> Dup (#398)

// === Not derived (remain Move) ===
Vec/Dict/Set    // Containers and enums are outside the scope of derivation (#398)

// === Linear ===
&mut T          // Zero-sized write token; Linear (exclusive, non-copyable)

// === Clone (explicit deep copy) ===
value.clone()   // Creates an independent copy; modifications do not affect the original value
```

### A.4 Borrow Token Quick Reference

```
// === Borrow tokens ===
&T              // Zero-sized compile-time read token; freezes source data -> Dup (copyable)
&mut T          // Zero-sized compile-time write token; exclusive read/write -> Linear (non-copyable)

// Automatic selection at call sites
// 1. The argument is used later -> create a token
// 2. The argument is not used later -> Move
// 3. Preference order: &T < &mut T < Move

// Token propagation
// ✅ May be returned, stored in a struct, or captured by a closure
// ❌ May not cross tasks (tokens do not yet support cross-task transfer)
```
