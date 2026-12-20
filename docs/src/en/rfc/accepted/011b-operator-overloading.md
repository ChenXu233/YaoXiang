---
title: 'RFC-011b: Operator Overloading and Interface-Driven Operators'
status: 'Accepted'
author: 'Chenxu'
created: '2026-09-15'
updated: '2026-09-22'
group: 'rfc-011'
issue: '#341'
---

# RFC-011b: Operator Overloading and Interface-Driven Operators

> **References**:
>
> - [RFC-011: Generic Type System Design](011-generic-type-system.md) — type constraints
>   `T: Add + Multiply`, associated types
> - [RFC-011a: Interface Implementation and Dynamic Dispatch](011a-interface-implementation.md) —
>   interface declaration/instantiation mechanisms
> - [RFC-009: Ownership Model Design](009-ownership-model.md) — `&mut T` linear tokens
> - [RFC-004: Curried Methods with Multi-Position Joint Binding](004-curry-multi-position-binding.md)
>   — `f[0]` positional binding syntax
> - [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — sum types = records whose fields
>   all return their own type
> - [RFC-013: Error Code Specification](013-error-code-specification.md) — the existing positioning
>   of `Result` in std, E108x
> - [RFC-010b: Pattern Matching Completeness (Variant Destructure and Exhaustiveness)](010b-pattern-matching-completeness.md)
>   — variant destructuring (dependency)

## Abstract

Complete the **operator overloading** capability for YaoXiang, enabling user-defined types to
implement `a + b` / `a == b` / `a[i]` / `e?`, and turn the **operator constraints**
(`T: Add + Multiply`) already written into RFC-011's constraint syntax from a **paper capability**
into an implementable mechanism (the `Zero` in the same statement is not an operator; see Open
Questions).

The design adopts a **three-layer separation of responsibilities**: a fixed operator-to-method
mapping table (Layer 0), a name-based dispatch foundation (Layer 1, reusing the existing
`method_bindings`), and an interface contract layer (Layer 2, used for generic constraints).
Operators retain the language's **fixed precedence and associativity**; users overload only their
semantics.

Initial scope: the seven interfaces `Add` `Subtract` `Multiply` `Divide` `Modulo` `Equal` `Index`.
Arithmetic interfaces use **three type parameters** `(Self, R, O)`—the result type `O` is explicit,
allowing heterogeneous operations such as `1 + 2.5` (returning `Float`) and `point * 2.0` (scaling).
`Equal` is **automatically derived by default** (a record whose fields are all comparable
automatically receives a field-wise `==`), and an explicit instantiation can override it.

`Try` (the interface-based form of `?`) is moved wholesale to Phase 2: it depends on the
implementation of RFC-010 (construction) and RFC-010b (destructure), and its interface shape has not
yet been settled (see Open Questions).

**No new syntax or keywords**; everything reuses RFC-011a's existing mechanisms (interface
declaration / instantiation / external method declaration / overloading).

## Motivation

### Why This Feature Is Needed

#### 1. RFC-011's Core Example Depends on It, and the Current State Is Worse Than Merely Being Unable to Fulfill It

RFC-011 (accepted) uses operator names as type constraints in eight places:

```yaoxiang
multiply: (T: Add + Multiply + Zero, Rows: Int, Cols: Int, M: Int) -> (
    (a: Matrix(T, Rows, Cols), b: Matrix(T, Cols, M)) -> Matrix(T, Rows, M)
)
```

No RFC in the entire set defines where `Add` / `Multiply` come from or how `+` is bound to them.
Empirical testing confirms that the current state is worse: `T: Add` **fails to compile outright
today**—the constraint solver queries the old trait table (`trait_data.rs`), which contains no
`Add`. The constraint names `Zero` / `One` / `PartialOrd` / `Fn` / `FnMut` are likewise unresolved
(see “Coordination with Other RFCs” for their treatment in this RFC).

#### 2. User-Defined Types Cannot Participate in Basic Operations (Empirically Verified)

```
Point: Type = { x: Int, y: Int }
a = Point(1, 2)
b = Point(1, 2)
a == b
```

```
error [E6007] Runtime error: type mismatch in comparison Eq:
    Struct { type_id: TypeId(0), ... } vs Struct { type_id: TypeId(0), ... }
```

The collateral consequence is that `list.contains(list_of_structs, p)` is **entirely unusable**—it
relies internally on `==`. In contrast, `(1, 2) == (1, 2)` and `[1] == [1]` have **always worked**
through runtime element-wise comparison—records are the only gap.

#### 3. `?` Hard-Codes Type Names into the Compiler, Blocking the Move of `Result` to std

The implementation of `?` hard-codes both type names and variant numbers:

```rust
// typecheck: hard-code construction of the Result type
let expected_result = MonoType::make_result(ok_ty, expected_err);

// ir_gen: hard-code the group name and variant number
Instruction::VariantTag { group: "Result".to_string(), .. }
variant 0 = ok, variant 1 = err
```

This forces `Result` to remain in core. If `?` becomes **interface-driven**, any type implementing
the interface—including user-defined types—can be used with `?`, allowing `Result` to belong to std
(RFC-013 already positions “std library `Result(T, Error)`”).

This is only half the problem: the `ok(...)` / `err(...)` / `some(...)` constructor syntax is also
hard-coded into the parser (listed as “constructors recognized by the parser” in the language
specification §1.4.2). Moving “Result to std” requires solving **both halves together**: `?` and the
constructors, both of which belong to Phase 2 of this RFC.

#### 4. User-Defined Containers Cannot Be Indexed

Type checking for `Index` uses a hard-coded whitelist:

```rust
// expressions.rs
MonoType::Generic { name, args } if name == "List"  => Ok(args[0].clone()),
MonoType::Generic { name, args } if name == "Array" => Ok(args[0].clone()),
MonoType::Generic { name, args } if name == "Dict"  => Ok(args[1].clone()),
// Others → "reject containers not recognized at the type layer rather than silently accepting them"
```

Any user-defined container type causes `c[0]` to fail unconditionally.

#### 5. The Implementation of `%` Violates the Published Documentation

Empirical testing shows that `-7 % 3` returns `-1` (a truncated remainder). However, the operator
precedence table in the language reference (`reference/index.md`) already states that “`* / %`
multiplication/division **uses modulo**”—the documentation promises modulo, while the implementation
returns a remainder. This is not a design change; it is an **implementation defect that violates the
documentation**, which this RFC corrects as an incidental fix.

### Existing Semi-Complete Foundations

Research shows that most of the mechanism **already exists**; what is missing is the wiring:

| Mechanism                                                           | Location                                                                                                                       | Status                                                                                                             |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| Interface declaration `(Self: Type) -> Type`                        | RFC-011a Phase 1                                                                                                               | ✅ Runnable                                                                                                        |
| Interface instantiation `Animal(Dog)` + external method declaration | RFC-011a Phase 2–3                                                                                                             | ✅ Runnable (with unit tests)                                                                                      |
| Method dispatch `method_bindings["Type.method"]`                    | `expressions.rs` (registered in `environment.rs`, queried by the call-resolution and field-fallback paths in `expressions.rs`) | ✅ Runnable                                                                                                        |
| Associated types (= interface type parameters)                      | RFC-011 §3.1; adopted by RFC-011a                                                                                              | ✅ Mechanism established                                                                                           |
| Type-family evaluation `AssociatedTypeDef`                          | `dependent_types.rs`                                                                                                           | ✅ Production use case: `IsTrue` for `std.assert`                                                                  |
| `Equal` / `Dup` / `Clone` / `Debug` trait                           | Already registered in `trait_data.rs`                                                                                          | ⚠️ `Equal` has zero consumption points; the old auto-derivation only records a signature without an implementation |
| Operator-to-method-name mapping                                     | —                                                                                                                              | ❌ Does not exist                                                                                                  |

**Conclusion**: This is not a feature built from scratch; it is a matter of wiring together existing
components and documenting the result.

## Proposal

### Core Design: Separation of Responsibilities into Three Layers

```
Layer 0  固定映射表（语言级常量，用户不可改）
         + → add    == → equal    [] → index    ? → residual
         │  编译期内置，不参与类型推导，不暴露给用户
         ▼
Layer 1  派发基座（按名查方法并调用）        ← 复用既有机制
         method_bindings["Point.add"]
         ▼
Layer 2  接口契约（泛型约束用）
         Add / Equal / Index / Try …
         使 T: Add 约束成立，且作为运算符的放行条件
```

**Rationale for the layering**:

- **Layers 0 and 1 make operators “usable,” while Layer 2 makes them “constrainable.”** Combining
  them would cause any method named `add` to be called by `+`, disconnecting RFC-011's `T: Add`
  constraint from the operator.
- **Layer 1 introduces nothing new**: `method_bindings` already uses `Type.method` keys to query a
  table (the fallback path after field lookup fails); operators can follow the same path.
- **Layer 2 is the admission condition**: before an operator is admitted, the compiler **must**
  confirm that the type implements the corresponding interface (see the automatic-derivation
  exception for §Equal—derivation and registration use the same criterion).

### Names and Registration: Two Independent Channels

**Operators query the “interface implementation registry”; they do not go through ordinary name
resolution.**

- The registry is owned by the core and aggregates registrations from two sources: core default
  registrations for primitive types (`Add(Int, Int, Int)`, etc.) and user-written interface
  instantiations inside type bodies (`Add(Point, Point, Point)`). Regardless of the physical module
  containing the implementation code, all registrations flow into the same table, and `+` / `==` /
  `[]` consult only this table.
- A local module that defines a **same-named binding** `Add` (for example, the type-level addition
  `Add: (A: Type, B: Type) -> Type = match ...` from RFC-011 §5.2) uses the **name-lookup channel**.
  It affects only resolution of the name `Add` within that module, **cannot reach the registry, and
  does not affect operator availability**. Same name, different entities; neither shadows the other.

This also answers whether RFC-011's type-level `Add` conflicts with this RFC's interface `Add`: it
does not. Type-level `Add` is purely a type-level computation (Zero/Succ are types, not values, so
there is never a value operation such as `Zero + Succ(...)`); it and the value-level operator
interface are two layers bearing the same name.

### Layer 0: Fixed Mapping Table

| Operator               | Interface                                                           | Method             | Initial Scope  |
| ---------------------- | ------------------------------------------------------------------- | ------------------ | -------------- |
| `+`                    | `Add`                                                               | `add`              | ✅             |
| `-`                    | `Subtract`                                                          | `subtract`         | ✅             |
| `*`                    | `Multiply`                                                          | `multiply`         | ✅             |
| `/`                    | `Divide`                                                            | `divide`           | ✅             |
| `%`                    | `Modulo`                                                            | `modulo`           | ✅             |
| `==` `!=`              | `Equal`                                                             | `equal`            | ✅             |
| `[]`                   | `Index`                                                             | `index`            | ✅             |
| `?`                    | `Try` (four methods, finalized in Phase 2)                          | `is_failure`, etc. | ✅ Implemented |
| `<` `<=` `>` `>=`      | — (native instructions retained)                                    | —                  | ❌             |
| `and` `or`             | — (short-circuiting is language semantics and cannot be overloaded) | —                  | ❌             |
| Five bitwise operators | —                                                                   | —                  | ❌             |
| Unary `-` `!`          | —                                                                   | —                  | ❌             |

**Interface names use full words rather than abbreviations** (`Multiply`, not `Mul`): this remains
consistent with the `T: Add + Multiply + Zero` syntax in the body of RFC-011 and **does not modify
an accepted RFC**.

**`%` uses `Modulo` semantics** (mathematical modulo, with the result's sign following the divisor).
The Motivation section confirmed that the current remainder implementation violates the published
documentation (`reference/index.md`, “multiplication/division uses modulo”). This is handled as a
defect correction, with no compatibility period.

Current-state note: the type-checking whitelist for `%` currently contains only Int/Float (unlike
the Int/Float/String/List whitelist for `+`); Appendix A.2 records the empirical findings.

### Layer 2: Interface Definitions

#### Arithmetic Interfaces (Three Type Parameters)

```yaoxiang
Add: (Self: Type, R: Type, O: Type) -> Type = {
    add: (self: &Self, other: &R) -> O
}

Subtract: (Self: Type, R: Type, O: Type) -> Type = {
    subtract: (self: &Self, other: &R) -> O
}

Multiply: (Self: Type, R: Type, O: Type) -> Type = {
    multiply: (self: &Self, other: &R) -> O
}

Divide: (Self: Type, R: Type, O: Type) -> Type = {
    divide: (self: &Self, other: &R) -> O
}

Modulo: (Self: Type, R: Type, O: Type) -> Type = {
    modulo: (self: &Self, other: &R) -> O
}
```

The three type parameters each have a distinct role:

- `Self`: the left operand type (the receiver, `&Self` borrow; see RFC-009's borrowing tokens and
  RFC-011a's receiver convention);
- `R`: the right operand type—**the left and right sides may have different types**;
- `O`: the **result type**, explicitly declared.

**Why the result type must be an explicit parameter** (rather than being hard-coded as `-> Self`):

1. If `Self` were hard-coded, the method for `Add(Int, Float)` would have to return `Int`, making
   `1 + 2.5` impossible to express correctly;
2. Once the result type is explicit, RFC-011 §8.3's promotion type family
   `Add: (A, B) -> Type = match (A, B) { (Int, Float) => Float, ... }` and this RFC's interface
   registrations become **two views of the same table**—the core registration
   `Add(Int, Float, Float)` is precisely the `(Int, Float) => Float` row, and every user
   instantiation adds another row;
3. The `Index` interface already has three parameters `(Self, Key, Value)`, with the return type
   `Value` as a parameter—after adding `O` to the arithmetic interfaces, the entire
   operator-interface family has a uniform shape, making the version that hard-codes `Self` the
   outlier.

**Core default registrations** (native instruction paths, without method calls):
`Add(Int, Int, Int)`, `Add(Int, Float, Float)`, `Add(Float, Int, Float)`,
`Add(Float, Float, Float)`, `Add(String, String, String)` (concatenation),
`Add(List(T), List(T), List(T))` (element concatenation), etc.; the five arithmetic interfaces
follow the same pattern for primitive types. `1 + 2.5` changes from the current compile error (the
whitelist requires both sides to have the same type) to a legal operation returning `3.5: Float`.

**Constraint syntactic sugar**: `T: Add` ≜ a registered `Add(T, T, T)`—a homogeneous
self-composition whose result remains that type. In RFC-011's matrix multiplication example,
`a * b + c` remains of type `T` throughout, which is exactly the required meaning. Likewise,
`T: Equal` ≜ `Equal(T, T)`.

**Heterogeneous example**—vector scaling:

```yaoxiang
Point: Type = {
    x: Float,
    y: Float,
    Multiply(Point, Float, Point),
}

Point.multiply: (self: &Point, other: &Float) -> Point =
    Point(self.x * other, self.y * other)

main: () -> Void = {
    p = Point(1.0, 2.0)
    q = p * 3.0              # Point(3.0, 6.0)
}
```

#### Equality Interface (Automatically Derived by Default)

```yaoxiang
Equal: (Self: Type, R: Type) -> Type = {
    equal: (self: &Self, other: &R) -> Bool
}
```

**`Equal` is automatically derived by default**, under five rules:

1. **Default derivation**: When defining a record type, if every field is comparable (a primitive
   type, `String`, or a record/tuple/list that is itself comparable, with no `&mut` fields), the
   compiler automatically generates a **field-wise comparison** for `==`, using the native code path
   without generating a user-visible method. User-defined types are naturally comparable without any
   ceremony.
2. **Explicit override**: If the type body contains `Equal(Point, Point)` and provides a
   `Point.equal` method, the user's implementation is used (for example, a floating-point comparison
   with a tolerance), and automatic derivation is not used.
3. **Incomparable fields**: If automatic derivation fails, `==` is unavailable, and the diagnostic
   identifies the field responsible; the user can still write an explicit `Equal` with a custom
   comparison (for example, comparing function fields by name).
4. **Precondition**: Types containing `&mut T` linear tokens (including recursive fields) do not
   participate in comparison—a linear token is consumed when read, so two values cannot be extracted
   simultaneously for comparison. The prerequisite is “non-linear,” not “Dup”: primitive value types
   (Int/Float/Bool/Char) do not belong to Dup under RFC-011 §2.4 (they are compiler-built-in value
   copies); using Dup as a prerequisite would incorrectly reject `Point { x: Float, y: Float }`.
5. **Constraints use the same criterion**: Solving `T: Equal` and admitting `==` follow the same
   “look up the registration or perform structural derivation” rule—constraints and operators always
   produce the same answer.

**Basis for consistency**: `(1, 2) == (1, 2)` and `[1] == [1]` already use runtime element-wise
comparison today (the comparison whitelist in `executor.rs` contains Tuple/List/Array), and record
types are the only excluded composite type. Automatic derivation is not a new silent default; it
completes the language's existing internal behavior.

**Retirement of the old mechanism**: The old automatic derivation of `Equal` in `trait_data.rs`
(which only registered a signature, had no implementation code, and had zero consumption points) is
disabled; all `Equal` decisions (primitive-type default registrations, structural derivation, and
explicit instantiation) use the interface implementation registry. The old trait table retains the
existing responsibilities of Clone/Dup/Debug (their names do not overlap the operator interfaces;
any future unification will be considered separately).

#### Indexing Interface

```yaoxiang
Index: (Self: Type, Key: Type, Value: Type) -> Type = {
    index: (self: &Self, key: &Key) -> Value
}
```

**`Value` is a type parameter rather than an associated-type member**: The open question in RFC-011a
has been settled in favor of “associated types are implemented through generic interface parameters”
(`Iterator: (Item: Type) -> Type` is an isomorphic precedent), so there is no need to introduce
`type` member syntax.

**Ownership note**: `index` returns a complete `Value` from an `&Self` borrow. The standard
library's `list.get: (&Vec(A), Int) -> A` already has the same shape, and this interface **receives
the same treatment as the current std implementation**; the precise semantics of “extracting a
complete value from a borrow” for move-semantic element types will be handled uniformly when RFC-009
is fully enforced. This RFC does not invent a new rule for it.

**Multi-position indexing relies on tuple packing + overloading**, without introducing variadic
interfaces:

```yaoxiang
// One-dimensional container
List(T) 实例化 Index(List(T), Int, T)                   → arr[0]

// Multidimensional container
Grid    实例化 Index(Grid, Tuple(Int, Int), Float)       → g[0, 1]
//                    └─ Key is a tuple

// Two instantiation signatures differ → coexist
```

**Multiple instantiations of the same-named interface are allowed for the same type**. They coexist
by distinguishing them through the signatures of their injected methods and following RFC-011a's
method-level overloading rules. RFC-011a explicitly defines overloading only at the method level;
this section adds an instantiation-level rule: the legality of coexisting same-named interface
instantiations is determined by whether the expanded method signatures conflict (a conflict is
E1097, sharing the same origin as the field/method namespace rules).

#### Propagation Interface Try (Finalized and Implemented in Phase 2)

The interface name for interface-based `?` is `Try`, with the following four-method shape (finalized
for Phase 2 on 2026-09-22):

```yaoxiang
Try: (Self: Type, T: Type, E: Type) -> Type = {
    is_failure: (self: &Self) -> Bool,
    success:    (self: &Self) -> T,
    residual:   (self: &Self) -> E,
    from_error: (E) -> Self,
}
```

- **Division of responsibilities**: `is_failure` determines success or failure, `success` retrieves
  the success payload, `residual` retrieves the failure payload, and `from_error` bridges cross-type
  propagation (when the `T` of `f()?` differs from the outer `U`, the failure value is reconstructed
  from `E`). The lowering of `?` uniformly generates a four-method call chain—when `is_failure(t)`
  is true, it generates `Ret from_error(residual(t))`; otherwise, the expression's value is
  `success(t)`. It no longer manually emits a sequence of variant checks; `Result` / `Option` (the
  std yx implementations) and user-defined Try types follow the same path.
- **Unreachable branches**: The failure arm of `success` and the success arm of `residual` are
  contractually unreachable; the implementation uses `assert(false)` to diverge (`assert` returns
  `Never`, and the explosion principle `Never <: T` admits it, type-system.md §2.2).
- **Checking**: Type checking queries the interface implementation registry (nominal matching for
  the Self position; abstract entries are instantiated according to the scrutinee's actual type);
  the outer function's return type must also implement `Try`, and the E position must be able to
  accept the failure value (the semantics of E1081/E1082/E1083 consequently become interface-based).
- **`Result` moves to std**: The type definitions and Try implementations for `Result` / `Option`
  move into `std/result.yx` / `std/option.yx` (pure YaoXiang); native `ok` / `err` constructors are
  retired—the variant construction syntax `Result(T, E).ok(v)` becomes the only construction path
  (the constructor-hard-coding problem is resolved together with the retirement of the parser's
  special cases). Option's Try residual type is `Void` (corresponding to the NoneT semantics of
  Rust's Try experiments).

### Examples

#### User-Defined Types: Arithmetic and Equality Work Out of the Box

```yaoxiang
Point: Type = {
    x: Float,
    y: Float,
    Add(Point, Point, Point),
}

Point.add: (self: &Point, other: &Point) -> Point =
    Point(self.x + other.x, self.y + other.y)

main: () -> Void = {
    a = Point(1.0, 2.0)
    b = Point(3.0, 4.0)
    c = a + b                   # Point(4.0, 6.0)
    println(a == b)             # false — Equal is automatically derived; no instantiation is required
    println(a == a)             # true
}
```

#### Custom Equality (Overrides Automatic Derivation)

```yaoxiang
Vec3: Type = {
    x: Float,
    y: Float,
    z: Float,
    Equal(Vec3, Vec3),
}

# Floating-point comparison with a tolerance, overriding field-wise automatic derivation
Vec3.equal: (self: &Vec3, other: &Vec3) -> Bool =
    abs(self.x - other.x) < 0.000001
    and abs(self.y - other.y) < 0.000001
    and abs(self.z - other.z) < 0.000001
```

#### Custom Container Indexing

```yaoxiang
Box: (T: Type) -> Type = {
    data: List(T),
    Index(Box(T), Int, T)
}

Box.index: (T: Type)(self: &Box(T), key: &Int) -> T =
    list.get(self.data, key)

main: () -> Void = {
    b = Box([10, 20, 30])
    println(b[1])               // 20
}
```

#### Generic Constraints Can Finally Be Fulfilled

```yaoxiang
// RFC-011's example can now be implemented
// `T: Add ≜ Add(T, T, T)` is registered; `T: Multiply ≜ Multiply(T, T, T)` is registered
combine: (T: Add + Multiply)(a: T, b: T, c: T) -> T =
    a * b + c
```

(The `Zero` / `One` in RFC-011's signature example `T: Add + Multiply + Zero` are outside this RFC's
scope—they are constant members, not operators, and “interface members without a receiver” have no
precedent in RFC-011a; see Open Questions.)

### Syntax Changes

**No new syntax or keywords**. Every capability is composed from existing mechanisms:

| Capability              | Existing Mechanism Reused                                             |
| ----------------------- | --------------------------------------------------------------------- |
| Interface declaration   | RFC-011a Phase 1                                                      |
| Interface instantiation | RFC-011a Phase 2 (`Dog: { Animal(Dog) }`)                             |
| Method implementation   | RFC-011a Phase 3 (external declaration `Point.add`)                   |
| Associated types        | RFC-011 §3.1 (interface type parameters)                              |
| Multi-position indexing | Existing tuple-packing parser + instantiation-level overloading rules |
| Operator precedence     | **Fixed by the language**; not user-definable                         |

## Detailed Design

### Type System Impact

**New interfaces** (Layer 2): `Add` `Subtract` `Multiply` `Divide` `Modulo` `Equal` `Index` (`Try`
in Phase 2).

**Interface implementation registry**: The hub for operator decisions. It aggregates core default
registrations (for primitive types) and user instantiations (the `ImplementationProof` produced by
`check_interface_instantiation`), and the admission checks for `+` / `==` / `[]` and the constraint
solver for `T: Add` (`check_trait_bounds` in `bounds.rs`) **query the same table**—there is no gap
in which “the constraint says yes, but the operator says no.”

**Structural derivation of `Equal`**: A structural rule is layered over the registry (all fields
comparable ⇒ comparable), with primitive types covered by core registrations and recursive closure.
The original `Equal` registration and old automatic derivation in `trait_data.rs` are disabled.

**Separation of operator lookup and name resolution**: Operators such as `+` query only the registry
and do not go through ordinary name resolution; a local same-named binding (such as the type-level
`Add` family) does not affect operators (see §Names and Registration).

**Orphan rule**: An operator implementation may only be written in the **module that defines the
type**—because `Int` is defined in the core, only the core may register it; because `Point` is
defined in a user module, only its definer may register it. All types follow the same rule; built-in
types receive no special privilege.

### Runtime Behavior

**Zero runtime overhead**: The compiler determines the call target at compile time (static
dispatch). Primitive types (`Int`/`Float`/`String`/`List`) retain a **native instruction fast path**
without going through interface dispatch; automatically derived struct `==` generates native
field-wise comparisons; `==` / `!=` at `Any` (dynamic type) positions retain the existing runtime
comparison (the RFC-036 test framework's `assert_eq` depends on this behavior and is unaffected).

**`%` uses mathematical modulo**: `-7 % 3` equals `2`, with the result's sign following the divisor.
The interpreter, constant folding, and bytecode all use the same semantics.

### Compiler Changes

| Component                               | Changes                                                                                                                                                                                                                                                                              |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `typecheck/inference/expressions.rs`    | The `infer_binary` whitelist becomes a dual path of “native fast path + registry query”; the `Expr::Index` whitelist gains an interface-query branch                                                                                                                                 |
| `typecheck/inference/bounds.rs`         | `check_trait_bounds` queries the interface registry for operator interface names (including structural derivation for `Equal`)                                                                                                                                                       |
| `typecheck/checker.rs`                  | Adds structural derivation of `Equal` (after record definitions); adds instantiation-level overloading rules (multiple same-named interface instantiations coexist according to method signatures)                                                                                   |
| `middle/core/ir_gen.rs`                 | Adds a method-call dispatch branch for `Expr::Index`; generates native field-wise comparison for struct `==` without an explicit `equal`; changes the `Mod` instruction to mathematical modulo                                                                                       |
| Interface implementation registry (new) | Layer 0 mapping-table constants + operator-to-interface query functions + core default registrations (`Int`/`Float`/`String`/`List`, etc.)                                                                                                                                           |
| `trait_data.rs`                         | Disables `Equal` registration and the old automatic derivation (`Clone`/`Dup`/`Debug` remain unchanged)                                                                                                                                                                              |
| Diagnostics                             | Failure to satisfy the `Equal` precondition (linear token) reuses the `E1101` family (type does not implement interface); the wording of `E1081`/`E1082` removes the word “Result” (implemented with `Try` in Phase 2, with three-way synchronization following the RFC-013 process) |

### Compatibility and Boundaries

**Primitive-type operations**: `1 + 2`, `"a" + "b"`, `[1] + [2]`, and `1 < 2` use native paths.

**Mixed arithmetic**: The core registration `Add(Int, Float, Float)` makes `1 + 2.5` return `Float`.

**Mathematical modulo**: `-7 % 3` equals `2`, with the result's sign following the divisor.

**Struct `==`**: Automatically derives field-wise comparison.

**`Any` `==`**: Performs runtime comparison at dynamic-type positions; RFC-036's `assert_eq`
assertion family depends on this behavior.

**`f[0]` positional binding remains unchanged**: `distance[0]` is a compiler built-in capability
from RFC-004, **does not use the `Index` interface**, and is unaffected.

**`?` is transparent to existing code** (Phase 2): After adding the `Try` instantiation to `Result`,
existing uses of `?` behave exactly as before.

## Trade-offs

### Advantages

- **Fulfills RFC-011's operator constraints**: `T: Add + Multiply` changes from paper-only (in
  practice, a compile error) to implementable, without modifying the body of the accepted RFC.
- **Removes `Result`'s binding to core** (Phase 2): Once `?` and the constructors are
  interface-based, `Result` can belong to std, aligning with RFC-013's existing positioning.
- **Fixes an empirically verified defect**: `Point == Point` works out of the box, also fixing
  `list.contains` for structs.
- **No new syntax**: Everything reuses RFC-011a's existing mechanisms and does not touch the
  parser's syntax rules.
- **Zero runtime overhead**: Static dispatch + native fast paths for primitive types.
- **User-defined containers become usable**: `Box(T)[0]` changes from “always fails” to usable.
- **Internal language consistency**: Tuple/List already compare element-wise, and record types
  complete the picture; the three-parameter arithmetic interfaces match the shape of Index; RFC-011
  §8.3's promotion table and the interface registry are unified.

### Disadvantages

- **Automatic derivation of `Equal` is a silent default**: Withdrawing “records are comparable by
  default” in the future would be a breaking change. This stance is accepted because it is
  consistent with the existing behavior of Tuple/List, and explicit instantiation can always
  override it.
- **The `Equal` precondition rejects types containing linear tokens**: Types with `&mut` fields
  cannot be `==`-compared. This is the semantically correct cost, but it requires clear diagnostics
  (identifying the responsible field).
- **Interface instantiation has an explicit cost**: Each arithmetic operator requires one
  instantiation line + one method (`Equal` is exempt because it is automatically derived).
  RFC-011a's syntax makes implicit derivation impossible (in exchange, `Self` type parameters
  involve no magic).
- **Correcting `%` semantics is a behavior change**: Although characterized as a defect correction,
  it must still be noted in the migration guide.

## Alternatives

### Option A: Implement Only Layer 1 (Dispatch by Method Name), Without the Interface Layer

`+` checks only whether a method named `add` exists and does not require the `Add` interface.

**Reason for rejection**: RFC-011's `T: Add` constraint would be disconnected from the operator—the
constraint queries an interface, while the operator queries a method name, and the two may produce
inconsistent answers. It also makes it impossible to provide an accurate compile-time diagnostic
when `+` is used with a non-addable type.

### Option B: Introduce Constructor Syntax `Ok(x)` / `Some(x)` to Solve the `?` Problem

Do not make `?` interface-based; instead, add constructor syntax to sum types.

**Reason for rejection**: This conflicts with RFC-010 (accepted). RFC-010 explicitly states that
“sum types are uniformly expressed using record types, **without requiring two syntaxes**” and
explicitly deprecates `|` syntax. Introducing constructors introduces a second means of expression.
It also solves only `?`, not `Point == Point` or custom-container indexing.

### Option C: Interface Comparison Operators in the Initial Batch as Well (Introducing `Ordering`)

`<` `<=` `>` `>=` use the `Compare` interface and return a three-valued `Ordering`.

**Reason for rejection**: `<` is already a **first-class IR instruction** in YaoXiang
(`Instruction::Lt/Le/Gt/Ge`), and making it interface-based would force primitive types through an
unnecessary detour. Introducing `Ordering` also brings a whole set of related problems, including
comparison/ordering of `Ordering` itself and floating-point `NaN` in `PartialOrd` vs `Ord`. These
belong in a separate RFC. The currently observed requirements (`Point == Point`, `list.contains`)
need only `Equal`.

### Option D: Use Abbreviated Operator Names (the `Add` Interface's Method Is Called `add`, but the Interface Is Called `Mul`)

**Reason for rejection**: The body of RFC-011 already specifies `T: Add + Multiply + Zero`; using
abbreviations would require modifying an accepted RFC.

### Option E: Make `Equal` Explicit-Only, Without Automatic Derivation

**Reason for rejection**: It would be unacceptable for user-written types not to support `==`;
furthermore, `(1, 2) == (1, 2)` and `[1] == [1]` already perform element-wise comparison today,
while records alone are excluded, making the current behavior inconsistent. Explicit instantiation
is retained as an override mechanism, accommodating custom requirements.

### Option F: Hard-Code the Return Type of Arithmetic Interfaces as `-> Self`

**Reason for rejection**: The method for `Add(Int, Float)` would be forced to return `Int`, making
`1 + 2.5` impossible to express correctly; vector scaling `Multiply(Point, Float)` could not be
expressed either. RFC-011 §8.3's promotion type family `(Int, Float) => Float` would also lose its
implementation site. The three-parameter `(Self, R, O)` shape is consistent with
`Index(Key, Value)`.

## Implementation Strategy

### Dependencies

| Dependency                              | Status         | Affected Part of This RFC                                                                  |
| --------------------------------------- | -------------- | ------------------------------------------------------------------------------------------ |
| RFC-011a interface mechanism, Phase 1–3 | ✅ Implemented | Layer 2's foundation (empirically verified as runnable)                                    |
| RFC-010 record construction path        | ✅ Implemented | **Phase 2**: the construction side of `?` + retirement of constructor parser special cases |
| RFC-010b variant destructure            | ✅ Implemented | **Phase 2**: `Result.residual`'s `match` form and exhaustiveness                           |
| RFC-009 linear-token inference          | Partial        | `Equal`'s precondition check                                                               |

### Phased Implementation

Divided into two groups according to **interface dependencies** (a design constraint, not a
schedule):

**Phase 1 — Does Not Depend on RFC-010/010b**:

- Layer 0 mapping table + interface implementation registry + Layer 1 dispatch wiring
- The seven interfaces `Add` `Subtract` `Multiply` `Divide` `Modulo` `Equal` `Index` (in the
  three-type-parameter form)
- Automatic derivation of `Equal` + linear-token precondition + constraint solving rerouted to the
  registry
- Correction of `%` semantics (in the interpreter, constant folding, and bytecode)
- `==` at `Any` positions retains runtime comparison
- **Benefits**: `Point + Point`, `Point == Point` (with no ceremony), `Box(T)[0]`, `1 + 2.5`, and
  the `T: Add` constraint all become available

**Phase 2 — Depends on RFC-010 / RFC-010b; the `Try` shape Must Be Finalized Before Work Starts**:

- Finalize the `Try` interface shape (see Open Questions)
- Make `?` interface-based + retire the parser special cases for the `ok`/`err`/`some` constructors,
  switching to RFC-010's record construction path
- Move `Result` from core to std (based on RFC-013's existing positioning)

### Risks

| Risk                                                                                   | Mitigation                                                                                                      |
| -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| The `%` semantic change affects existing user code                                     | Characterize it as a defect correction + verify that the test corpus has no dependency on negative `%` operands |
| The silent default of automatic `Equal` derivation will be difficult to withdraw later | Stance established: consistent with existing Tuple/List behavior, and explicit instantiation can override it    |
| The dual paths for primitive types (native + registered) may diverge                   | Gate: core registrations must have semantics identical to native instructions (two views of the same table)     |
| Registry queries slow down compilation                                                 | Index the table by type name + cache instantiation results (reusing RFC-011a proofs)                            |
| Instantiation-level overloading introduces ambiguity                                   | Same rule as method-level overloading: a signature conflict produces E1097                                      |

## Coordination with Other RFCs

This RFC is the **source of consumer requirements** and requires synchronized updates to the
following RFCs to maintain consistency (revisions have been authorized):

| RFC                                    | Required Updates                                                                                                                                                                                                                                                                                               |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **RFC-011** (accepted)                 | Note in §Constraints that `Add` / `Multiply` are defined and implemented by 011b (`T: Add` ≜ `Add(T, T, T)`); identify `Zero` / `One` / `PartialOrd` / `Fn` / `FnMut` as unresolved constraint names (pending a later RFC); note in §8.3 that the promotion type family is unified with the interface registry |
| **RFC-010** (accepted)                 | Clarify the implementation requirement for “record fields are constructors”—a prerequisite for retiring the constructor parser special cases in Phase 2                                                                                                                                                        |
| **RFC-010b** (draft, formerly RFC-039) | Construction and destructure must be paired; exhaustiveness checking must not depend on whether `Result` belongs to core or std (moved in 011b Phase 2)                                                                                                                                                        |
| **RFC-009** (accepted)                 | Cross-reference under §Type Properties: the `Equal` precondition is “no `&mut` linear tokens” (not Dup)                                                                                                                                                                                                        |
| **RFC-013** (accepted)                 | During Phase 2 implementation: remove the word “Result” from the wording of `E1081` / `E1082`; the `Equal` precondition diagnostic reuses the `E1101` family—synchronize all three locations according to the RFC-013 process (codes/*.rs ↔ locales ↔ code tables)                                             |
| **RFC-018** (accepted)                 | After `%` changes to mathematical modulo, the `Mod → srem/urem` mapping table becomes invalid and must become `srem` + sign correction (or a `sdiv`+`mul`+`sub` composition); also correct the mixed use of the terms “modulo”/“remainder”                                                                     |
| **RFC-036** (accepted)                 | No changes required. Document the relationship: `==` at `Any` positions retains runtime comparison, and the `assert_eq` assertion family is unaffected by the gate                                                                                                                                             |

> Basis for moving `Result` to std: RFC-013 already positions “std library `Result(T, Error)`”, and
> RFC-014's layering places std within the core source. Phase 2 of this RFC is one of its
> implementation paths and no longer references other RFC numbers.

## Open Questions

- [x] ~~Does the semantic correction to `Modulo` require a compatibility period?~~ → **Closed**: The
      language reference already states “multiplication/division uses modulo”; the current remainder
      implementation violates the published documentation, so it is handled as a defect correction
      with no compatibility period (2026-09-22)
- [x] ~~Can users add operator implementations for existing types (orphan rule)?~~ → **Decision**:
      Operator implementations may only be written in the module that defines the type. Because
      `Int` is defined in the core, only the core may register it; users may only register their own
      types. All types are treated equally, and built-in types receive no special privilege
      (2026-09-22)
- [ ] Should `Index` distinguish mutable indexing (similar to Rust's `IndexMut`)? (The initial scope
      is read-only; mutable indexing involves RFC-009's `WriteToken`, and RFC-011a already has a
      precedent for `&mut Self` receivers, so it is deferred)
- [ ] Should the Key for multi-position indexing use tuple packing (current behavior) or multiple
      parameters (Swift style)? (Retain tuple packing and do not change the parser)
- [ ] The form of `Zero` / `One`: constant members are not operators, and “interface members without
      a receiver” have no precedent in RFC-011a; a separate decision and RFC are required before the
      full `T: Add + Multiply + Zero` statement in RFC-011 can be fulfilled
- [ ] The complete shape of the `Try` interface: `?` requires success/failure determination,
      success-payload extraction, and failure-path production of the outer return value; the single
      method `residual` is insufficient; this must be finalized together with the retirement of the
      constructor parser special cases, before Phase 2 begins
- [ ] The `?T` prefix type (RFC-026 FFI nullable annotation, RFC-018) and the `e?` suffix operator
      share the `?` symbol: their different positions (type position vs expression position) do not
      constitute a conflict, but this should be documented
- [ ] `PartialOrd` / `Ordering` (interface-based comparison operators): a separate RFC; this RFC
      explicitly does not implement them

---

## Appendix A: Research Evidence

All measurements below were reproduced on **0.8.0** (`target/debug/yaoxiang-rs.exe`).

### A.1 Availability of Interface Mechanisms (Foundation of This RFC)

| Capability                                                                     | Empirical Result                                                    |
| ------------------------------------------------------------------------------ | ------------------------------------------------------------------- |
| Interface declaration `Animal: (Self: Type) -> Type = {...}`                   | ✅ Can be defined                                                   |
| Interface instantiation + external method `Dog: { Animal(Dog) }` + `Dog.speak` | ✅ Runnable, with correct output (unit tests in `tests/rfc011a.rs`) |
| Interface instantiation + **internal** method declaration                      | ❌ `E1097` (field and method share a namespace)                     |
| Method dispatch `d.speak()`                                                    | ✅ Runnable                                                         |

**Note**: `E1097` means operator methods must use the **external declaration** form
(`Point.add: (self: &Point, ...)`), consistent with RFC-011a's examples. `method_bindings` is
registered in `environment.rs` (`add_method_binding`) and queried in `expressions.rs` in the
call-target resolution and field-lookup-failure fallback paths.

### A.2 Current State of Operators

| Expression                           | Current State                                                                                            |
| ------------------------------------ | -------------------------------------------------------------------------------------------------------- |
| `1 + 2` / `"a" + "b"` / `[1] + [2]`  | ✅ Hard-coded whitelist (Int/Float/String/List, **requires both sides to have the same type**)           |
| `1 + 2.5` (Int + Float)              | ❌ Compile error (the whitelist requires both sides to have the same type)                               |
| `-7 % 3`                             | `-1` (truncated remainder; the `%` whitelist contains only Int/Float and differs from the `%` whitelist) |
| `Point(1,2) == Point(1,2)`           | ❌ `E6007` (Eq fails at runtime for Struct)                                                              |
| `(1,2) == (1,2)` / `[1] == [1]`      | ✅ Runtime element-wise comparison (Struct is the only gap)                                              |
| Any-position `a == b` (`assert_eq`)  | ✅ Runtime comparison (empirically verified by RFC-036)                                                  |
| `f[0]` (function positional binding) | ⚠️ Legal only within a binding declaration; as an expression, reports `E3006`                            |
| `arr[0, 1]` (multi-position)         | ✅ Tuple packing, `list([1, 2])`                                                                         |

### A.3 Hard-Coded Locations for `?` and Constructors

```rust
// src/frontend/core/typecheck/inference/expressions.rs
let expected_result = MonoType::make_result(ok_ty.clone(), expected_err.clone());

// src/middle/core/ir_gen.rs
Instruction::VariantTag { group: "Result".to_string(), .. }
// variant 0 = ok, variant 1 = err
```

Constructor side: `ok(T)` / `err(E)` / `some(T)` are recognized by the parser (language
specification `syntax.md` §1.4.2); `std/result.rs`'s `is_ok` / `unwrap` and similar functions
pattern-match on `variant_id 0/1`. Moving “Result to std” requires solving both halves (`?` + the
constructors) together, both of which belong to Phase 2.

## Appendix B: Design Decision Record

| Decision                                   | Resolution                                                                                                                                                                                                                                                                                                                 | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Date       |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| Architecture                               | Three-layer separation (mapping table / dispatch foundation / interface contract)                                                                                                                                                                                                                                          | Combining them would disconnect RFC-011 constraints from operators                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | 2026-09-15 |
| Operator admission condition               | The interface must be implemented (Layer 2 is the admission condition)                                                                                                                                                                                                                                                     | Guarantees that `T: Add` and `+` correspond strictly                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | 2026-09-15 |
| Interface naming                           | Full words (`Multiply`, not `Mul`)                                                                                                                                                                                                                                                                                         | Does not modify the accepted body of RFC-011                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | 2026-09-15 |
| `%` interface name                         | `Modulo` (mathematical modulo)                                                                                                                                                                                                                                                                                             | The name pins down the semantics                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | 2026-09-15 |
| Comparison operators                       | Not interface-based in the initial batch; retain native IR instructions                                                                                                                                                                                                                                                    | Already first-class instructions; `Ordering` brings an entire independent set of problems                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | 2026-09-15 |
| `Ordering`                                 | Not introduced in the initial batch                                                                                                                                                                                                                                                                                        | No real requirement drives it; it belongs in a separate RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | 2026-09-15 |
| Associated types                           | Use interface type parameters; do not introduce `type` member syntax                                                                                                                                                                                                                                                       | RFC-011a established this approach (`Iterator: (Item: Type)`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | 2026-09-15 |
| Unification of method binding and indexing | Conceptually unified; the interface handles only container indexing                                                                                                                                                                                                                                                        | The key for positional binding is a compile-time constant, and the result type requires type-family evaluation, so users cannot implement it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | 2026-09-15 |
| Multi-position indexing                    | Tuple packing + overloading by Key type; no variadic interface                                                                                                                                                                                                                                                             | Does not change the parser                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | 2026-09-15 |
| Bitwise/unary operators                    | Not implemented in the initial batch                                                                                                                                                                                                                                                                                       | Rare for custom types; YAGNI                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | 2026-09-15 |
| Arithmetic interface shape                 | Three type parameters `(Self, R, O)`; `T: Add` ≜ `Add(T, T, T)`                                                                                                                                                                                                                                                            | Makes the result type explicit: `1 + 2.5` and scaling become expressible; RFC-011 §8.3's promotion table unifies with the registry; consistent with the `Index(Key, Value)` shape                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | 2026-09-22 |
| `Equal` derivation                         | Default automatic derivation + explicit instantiation override; constraints use the same criterion                                                                                                                                                                                                                         | “User-written types cannot use ==” is unacceptable; Tuple/List already compare element-wise, making Struct the only gap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | 2026-09-22 |
| `Equal` precondition                       | “No `&mut` linear tokens,” **not Dup**                                                                                                                                                                                                                                                                                     | RFC-011 §2.4 explicitly states that primitives do not belong to Dup; using Dup as a prerequisite would incorrectly reject `Point{Float,Float}`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | 2026-09-22 |
| Separation of names and registration       | Operators query only the interface implementation registry, not name resolution                                                                                                                                                                                                                                            | Local same-named bindings (such as the type-level `Add` family) do not interfere with operators; RFC-011 §5.2's example requires no changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | 2026-09-22 |
| Orphan rule                                | Implementations follow the module that defines the type                                                                                                                                                                                                                                                                    | All types are treated equally, and built-in types receive no special privilege                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | 2026-09-22 |
| `Any` `==`                                 | Retain runtime comparison; do not query the registry                                                                                                                                                                                                                                                                       | RFC-036's `assert_eq` assertion family already depends on this behavior                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | 2026-09-22 |
| `Try` shape                                | Decision: four methods (is_failure/success/residual/from_error) + assert-Never unreachable-path semantics; implemented                                                                                                                                                                                                     | `?` requires three things, and the single method `residual` is insufficient; the constructor parser special cases are retired together with moving Result to std                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | 2026-09-22 |
| Characterization of `%` semantics          | Defect correction (the documentation already promises modulo); no compatibility period                                                                                                                                                                                                                                     | `reference/index.md`'s “multiplication/division uses modulo” is prior evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | 2026-09-22 |
| Basis for moving `Result` to std           | Cite RFC-013's existing positioning; do not reference a nonexistent RFC number                                                                                                                                                                                                                                             | RFC-013 already states “std library `Result(T, Error)`”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | 2026-09-22 |
| Deletion of call-site constraint recheck   | Option A: delete the dead call-site recheck code and the `generic_fn_constraints` propagation chain; retain the E1106 registration code but stop emitting it for now                                                                                                                                                       | Structural dead code: when the recheck is reached, `last_type_args` is always empty ⇒ `get(idx)` is always `None` ⇒ `continue` short-circuits ⇒ E1106 is unreachable on every path; moreover, under the “constraints use the same criterion” principle, the recheck criterion (interface implementation registry query) and the live execution surface (mono rewriting to `Call "T.add"`) inherently diverge. Empirically: when a constraint is unimplemented, checking reports 0 errors and failure is deferred to runtime (the rewritten target is absent from the function table), reproducible with a “constraint type + unimplemented interface + call” corpus. The checking layer and criterion for unimplemented constraints are recorded under issue #519 as pending design | 2026-10-31 |
| Type-parameter constraint validation       | Constraints are registered and exported with `GenericTypeDef.type_param_bounds`; the module-final finalize pass traverses this module's type bodies and top-level signatures and reports E4001 for generic applications. Function operator constraints remain solely the responsibility of mono dispatch rewriting (E1106) | This is **declaration-surface** validation (instantiating `Pair(NoAdd)` for `Pair: (T: Add) -> Type`), not the **call-site** recheck deleted on 2026-10-31: it does not reintroduce the `last_type_args` channel or change the execution surface of function constraints. It occurs after finalize because user types' interface implementation entries are only complete at that point; checking earlier would incorrectly reject the valid `Pair(Vec3)`                                                                                                                                                                                                                                                                                                                           | 2026-12-10 |

## Appendix C: Glossary

| Term                              | Definition                                                                                                                                                                    |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Layer 0                           | A fixed operator-to-method-name mapping table; a language-level constant that users cannot modify                                                                             |
| Layer 1                           | A dispatch foundation that queries a table by `Type.method` key and invokes the method                                                                                        |
| Layer 2                           | The interface contract layer; provides the basis for generic constraints and is also the operator admission condition                                                         |
| Interface implementation registry | A master table aggregating core default registrations and user instantiations; the sole criterion for operator queries and constraint solving, independent of name resolution |
| Native fast path                  | A hard-coded operation path retained for primitive types that does not use interface dispatch                                                                                 |
| Positional binding                | RFC-004's `f[0]` syntax, which binds a function parameter position as a method at compile time                                                                                |
| Automatic derivation              | A compiler-generated field-wise `==` for records whose fields are all comparable; explicit instantiation can override it                                                      |

## References

- [RFC-011: Generic Type System Design](011-generic-type-system.md) — `T: Add + Multiply + Zero`
  constraints, associated types
- [RFC-011a: Interface Implementation and Dynamic Dispatch](011a-interface-implementation.md) —
  interface declaration/instantiation/overloading rules
- [RFC-009: Ownership Model Design](009-ownership-model.md) — `&mut T` linear tokens
- [RFC-004: Curried Methods with Multi-Position Joint Binding](004-curry-multi-position-binding.md)
  — `f[0]` syntax
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — sum-type expressions
- [RFC-013: Error Code Specification](013-error-code-specification.md) — positioning `Result` in
  std, error-code process
- [RFC-010b: Pattern Matching Completeness (Variant Destructure and Exhaustiveness)](010b-pattern-matching-completeness.md)
- [Rust `std::ops::Index`](https://doc.rust-lang.org/std/ops/trait.Index.html) — associated type
  `Output` design
- [Swift Subscripts](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/subscripts/)
  — multi-argument subscripting
