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
> - [RFC-009: Ownership Model Design](009-ownership-model.md) — `&mut T` linear token
> - [RFC-004: Multi-Position Joint Binding for Curried Methods](004-curry-multi-position-binding.md)
>   — `f[0]` positional binding syntax
> - [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — a sum type is a record whose fields
>   all return their own type
> - [RFC-013: Error Code Specification](013-error-code-specification.md) — the existing positioning
>   of `Result` under std, E108x
> - [RFC-010b: Pattern Matching Completeness (Variant Destructuring and Exhaustiveness)](010b-pattern-matching-completeness.md)
>   — variant destructuring (dependency)

## Summary

Complete the missing **operator overloading** capability for YaoXiang, allowing `a + b` / `a == b` /
`a[i]` / `e?` to be implemented by user-defined types, and turn the **operator constraints**
(`T: Add + Multiply`) already written into RFC-011's constraint syntax from a **paper-only
capability** into a working mechanism (`Zero` in the same sentence is not an operator; see Open
Questions).

The design adopts a **three-layer separation of responsibilities**: a fixed operator-to-method
mapping table (Layer 0), a name-based dispatch substrate (Layer 1, reusing the existing
`method_bindings`), and an interface contract layer (Layer 2, used for generic constraints).
Operator **precedence and associativity remain fixed by the language**; users overload only
semantics.

Initial scope: seven interfaces: `Add` `Subtract` `Multiply` `Divide` `Modulo` `Equal` `Index`.
Arithmetic interfaces use **three type parameters** `(Self, R, O)`—the result type `O` is explicit,
allowing heterogeneous operations such as `1 + 2.5` (returning `Float`) and `point * 2.0` (scaling)
to be expressed. `Equal` is **auto-derived by default** (a record whose fields are all comparable
automatically receives a field-wise `==`), and an explicit instantiation can override this.

`Try` (the interface-based form of `?`) is moved to Phase 2: it depends on RFC-010 (construction)
and RFC-010b (destructuring), and its interface shape has not yet been finalized (see Open
Questions).

**No new syntax and no new keywords**; everything reuses RFC-011a's existing mechanisms (interface
declaration / instantiation / external method declaration / overloading).

## Motivation

### Why This Feature Is Needed

#### 1. RFC-011's Core Example Depends on It, and the Current State Is Worse Than "Cannot Be Fulfilled"

RFC-011 (accepted) uses operator names as type constraints in eight places:

```yaoxiang
multiply: (T: Add + Multiply + Zero, Rows: Int, Cols: Int, M: Int) -> (
    (a: Matrix(T, Rows, Cols), b: Matrix(T, Cols, M)) -> Matrix(T, Rows, M)
)
```

Not a single RFC in the entire set defines where `Add` / `Multiply` come from or how `+` is bound to
them. Empirical testing confirms that the current state is even worse: `T: Add` **fails to compile
directly today**— the constraint solver queries the old trait table (`trait_data.rs`), which
contains no `Add`. The constraint names `Zero` / `One` / `PartialOrd` / `Fn` / `FnMut` are likewise
unresolved (see "Coordination with Other RFCs" for their treatment in this RFC).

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

A consequential side effect is that `list.contains(list_of_structs, p)` is **completely unusable**
because it relies internally on `==`. By contrast, `(1, 2) == (1, 2)` and `[1] == [1]` have **always
been available** through runtime element-by-element comparison—structs are the only gap.

#### 3. `?` Hard-Codes the Type Name into the Compiler, Blocking the Move of `Result` to std

The implementation of `?` hard-codes both the type name and variant number:

```rust
// typecheck: hard-codes construction of the Result type
let expected_result = MonoType::make_result(ok_ty, expected_err);

// ir_gen: hard-codes the group name and variant number
Instruction::VariantTag { group: "Result".to_string(), .. }
variant 0 = ok, variant 1 = err
```

This forces `Result` to remain in core. If `?` becomes **interface-driven**, every type implementing
the interface (including user-defined types) can use `?`, allowing `Result` to belong to std
(RFC-013 already positions "std library `Result(T, Error)`").

Note that this is only half the problem: the `ok(...)` / `err(...)` / `some(...)` construction forms
are also currently hard-coded into the parser (listed as "constructors recognized by the parser" in
Language Specification §1.4.2). Moving "Result to std" requires solving **both halves** of the
construction and propagation problem, both of which are assigned to Phase 2 of this RFC.

#### 4. User-Defined Containers Cannot Be Indexed

The type checking for `Index` uses a hard-coded allowlist:

```rust
// expressions.rs
MonoType::Generic { name, args } if name == "List"  => Ok(args[0].clone()),
MonoType::Generic { name, args } if name == "Array" => Ok(args[0].clone()),
MonoType::Generic { name, args } if name == "Dict"  => Ok(args[1].clone()),
// All others → "the type layer prefers rejecting unrecognized containers over silently accepting them"
```

Any user-defined container type causes `c[0]` to fail unconditionally.

#### 5. The Implementation of `%` Violates the Published Documentation

Empirical testing shows that `-7 % 3` returns `-1` (a truncated remainder). However, the operator
precedence table in the language reference (`reference/index.md`) has long stated that "`* / %`
multiplication/division **modulo**"—the documentation promises modulo, while the implementation
provides a remainder. This is not a design change but an **implementation defect that violates the
documentation**, which this RFC will correct incidentally.

### Existing Semi-Finished Foundations

Research found that **most of the mechanism already exists**; what is missing is the wiring:

| Mechanism                                                           | Location                                                                                                                       | Status                                                                                                   |
| ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------- |
| Interface declaration `(Self: Type) -> Type`                        | RFC-011a Phase 1                                                                                                               | ✅ Runnable                                                                                              |
| Interface instantiation `Animal(Dog)` + external method declaration | RFC-011a Phase 2–3                                                                                                             | ✅ Runnable (has unit tests)                                                                             |
| Method dispatch `method_bindings["Type.method"]`                    | `expressions.rs` (registered in `environment.rs`, queried by the call-resolution and field-fallback paths in `expressions.rs`) | ✅ Runnable                                                                                              |
| Associated types (= interface type parameters)                      | RFC-011 §3.1; this approach was adopted in RFC-011a                                                                            | ✅ Mechanism settled                                                                                     |
| Type-family evaluation `AssociatedTypeDef`                          | `dependent_types.rs`                                                                                                           | ✅ Production use case `std.assert`'s `IsTrue`                                                           |
| `Equal` / `Dup` / `Clone` / `Debug` trait                           | Registered in `trait_data.rs`                                                                                                  | ⚠️ `Equal` has zero consumers; the old auto-derivation registers only signatures, with no implementation |
| Operator → method-name mapping                                      | —                                                                                                                              | ❌ Does not exist                                                                                        |

**Conclusion**: this is not a feature built from scratch; it is a matter of wiring together existing
components and documenting them.

## Proposal

### Core Design: Separation of Three Layers of Responsibilities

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

**Rationale for the layers**:

- **Layers 0 and 1 make operators "usable"**, while Layer 2 makes them "usable as constraints".
  Merging the layers would cause any method named `add` to be called by `+`, disconnecting RFC-011's
  `T: Add` constraint from operators.
- **Layer 1 introduces nothing new**: `method_bindings` already uses `Type.method` keys for table
  lookup (the fallback path after field lookup fails), so operators can follow the same path.
- **Layer 2 is the authorization condition**: before an operator is permitted, the compiler **must**
  confirm that the type implements the corresponding interface (see the auto-derivation exception
  for `Equal`—derivation and registration use the same criterion).

### Names and Registration: Two Independent Channels

**Operators query the "interface implementation registry" and do not pass through ordinary name
resolution.**

- The registry is owned by the core and aggregates registrations from two sources: core default
  registrations for primitive types (`Add(Int, Int, Int)`, etc.) and user-written interface
  instantiations inside type bodies (`Add(Point, Point, Point)`). Regardless of which module
  physically contains the implementation, all registrations flow into the same table, and `+` / `==`
  / `[]` consult only this table.
- A local module that defines a **same-named binding** such as RFC-011 §5.2's Peano type-level
  addition (`Add: (A: Type, B: Type) -> Type = match ...`) uses the **name lookup channel**. It
  affects only resolution of the name `Add` within that module, **cannot reach the registry, and has
  no effect on operator availability**. The two are homonyms and do not shadow each other.

This also answers whether RFC-011's type-level `Add` conflicts with this RFC's interface `Add`: it
does not. Type-level `Add` is pure type-level computation (Zero/Succ are types, not values, so there
is never a value-level operation such as `Zero + Succ(...)`); it and the value-level operator
interface are two layers sharing the same name.

### Layer 0: Fixed Mapping Table

| Operator               | Interface                                                           | Method             | Initial scope  |
| ---------------------- | ------------------------------------------------------------------- | ------------------ | -------------- |
| `+`                    | `Add`                                                               | `add`              | ✅             |
| `-`                    | `Subtract`                                                          | `subtract`         | ✅             |
| `*`                    | `Multiply`                                                          | `multiply`         | ✅             |
| `/`                    | `Divide`                                                            | `divide`           | ✅             |
| `%`                    | `Modulo`                                                            | `modulo`           | ✅             |
| `==` `!=`              | `Equal`                                                             | `equal`            | ✅             |
| `[]`                   | `Index`                                                             | `index`            | ✅             |
| `?`                    | `Try` (four methods; Phase 2 shape)                                 | `is_failure`, etc. | ✅ Implemented |
| `<` `<=` `>` `>=`      | — (native instructions retained)                                    | —                  | ❌             |
| `and` `or`             | — (short-circuiting is language semantics and cannot be overloaded) | —                  | ❌             |
| Five bitwise operators | —                                                                   | —                  | ❌             |
| Unary `-` `!`          | —                                                                   | —                  | ❌             |

**Interface names use full words rather than abbreviations** (`Multiply`, not `Mul`): this remains
consistent with RFC-011's main text, `T: Add + Multiply + Zero`, and **does not modify an accepted
RFC**.

**`%` uses `Modulo` semantics** (mathematical modulo, with the result's sign following the divisor).
The Motivation section confirmed that the current remainder implementation violates the published
documentation (`reference/index.md`, "multiplication/division modulo"). This entry is handled as a
defect correction, with no compatibility period.

Current-state note: the type-checking allowlist for `%` currently contains only Int/Float (unlike
the Int/Float/String/List allowlist for `+`); Appendix A.2 records the empirical results.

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

The three type parameters each have a distinct responsibility:

- `Self`: the left operand type (the receiver, borrowed as `&Self`; see RFC-009's borrowing tokens
  and RFC-011a's receiver conventions);
- `R`: the right operand type—**the left and right sides may have different types**;
- `O`: the **result type**, declared explicitly.

**Why the result type must be an explicit parameter** (rather than hard-coding `-> Self`):

1. If `Self` were hard-coded, the method for `Add(Int, Float)` would have to return `Int`, making
   `1 + 2.5` impossible to express correctly;
2. Once the result type is explicit, RFC-011 §8.3's lifting type family
   `Add: (A, B) -> Type = match (A, B) { (Int, Float) => Float, ... }` and this RFC's interface
   registrations become **two views of the same table**—the core registration
   `Add(Int, Float, Float)` is precisely the `(Int, Float) => Float` row, and every user
   instantiation adds a row to this table;
3. The `Index` interface already has three parameters `(Self, Key, Value)` and returns the `Value`
   parameter—after adding `O` to the arithmetic interfaces, the entire operator interface family has
   a uniform shape, making a hard-coded `Self` the outlier.

**Core default registrations** (native-instruction path, without method calls):
`Add(Int, Int, Int)`, `Add(Int, Float, Float)`, `Add(Float, Int, Float)`,
`Add(Float, Float, Float)`, `Add(String, String, String)` (concatenation),
`Add(List(T), List(T), List(T))` (element-wise concatenation), and so on for the five arithmetic
interfaces and primitive types. `1 + 2.5` changes from the current compilation error (the allowlist
requires both operands to have the same type) to a legal operation returning `3.5: Float`.

**Constraint syntactic sugar**: `T: Add` ≜ a registered `Add(T, T, T)`—a homogeneous
self-composition whose result retains that type. In RFC-011's matrix multiplication example,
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

#### Equality Interface (Default Auto-Derivation)

```yaoxiang
Equal: (Self: Type, R: Type) -> Type = {
    equal: (self: &Self, other: &R) -> Bool
}
```

**`Equal` is auto-derived by default**, under five rules:

1. **Default derivation**: when defining a record type, if all fields are comparable (primitive
   types, `String`, or otherwise comparable records/tuples/lists, with no `&mut` fields), the
   compiler automatically generates a **field-wise comparison** for `==`, using the native code path
   without generating a user-visible method. A user's own type is naturally comparable, with no
   ceremony required.
2. **Explicit override**: if the type body contains `Equal(Point, Point)` and provides a
   `Point.equal` method, the user's implementation is used (for example, a floating-point comparison
   with a tolerance), and automatic derivation is not performed.
3. **Uncomparable fields**: automatic derivation fails, `==` is unavailable, and the diagnostic
   identifies the field responsible; the user may still write a custom `Equal` implementation (for
   example, comparing a field containing a function by name).
4. **Precondition**: types containing an `&mut T` linear token (including recursively) do not
   participate in comparison—a linear token is consumed when read, so two values cannot be obtained
   simultaneously for comparison. Note that the precondition is "non-linear", not "Dup": primitive
   value types (Int/Float/Bool/Char) are not Dup under RFC-011 §2.4 (they use compiler-built-in
   value copying), so using Dup as a precondition would incorrectly reject
   `Point { x: Float, y: Float }`.
5. **Constraints use the same criterion**: solving `T: Equal` and authorizing `==` follow the same
   "look up the registration or derive structurally" rule—constraints and operators always produce
   the same answer.

**Basis for consistency**: `(1, 2) == (1, 2)` and `[1] == [1]` already use runtime
element-by-element comparison today (the comparison allowlist in `executor.rs` includes
Tuple/List/Array), and record types are the only excluded composite type. Automatic derivation is
not a new silent default; it completes the language's existing internal behavior.

**Retirement of the old mechanism**: the old automatic derivation of `Equal` in `trait_data.rs`
(which registered only a signature, had no implementation code, and had zero consumers) is disabled.
All decisions about `Equal` (core default registrations for primitive types, structural derivation,
and explicit instantiations) use the interface registry. The old trait table retains its existing
responsibilities for Clone/Dup/Debug (their names do not overlap with operator interfaces;
unification will be considered separately in the future).

#### Indexing Interface

```yaoxiang
Index: (Self: Type, Key: Type, Value: Type) -> Type = {
    index: (self: &Self, key: &Key) -> Value
}
```

**`Value` is a type parameter rather than an associated type member**: RFC-011a's open question has
been resolved in favor of implementing associated types through generic interface parameters
(`Iterator: (Item: Type) -> Type` is an isomorphic precedent), so there is no need to introduce
`type` member syntax.

**Ownership note**: `index` returns a complete `Value` from an `&Self` borrow. The standard
library's `list.get: (&Vec(A), Int) -> A` already has the same shape, and this interface **receives
the same treatment as the current std behavior**; the precise semantics of "extracting a complete
value from a borrow" for move-semantic element types will be handled uniformly when RFC-009 is fully
enforced. This RFC does not invent new rules for that issue.

**Multi-position indexing relies on tuple packing and overloading**, without introducing a variadic
interface:

```yaoxiang
// One-dimensional container
List(T) 实例化 Index(List(T), Int, T)                   → arr[0]

// Multi-dimensional container
Grid    实例化 Index(Grid, Tuple(Int, Int), Float)       → g[0, 1]
//                    └─ Key is a tuple

// Two instantiation signatures differ → coexist
```

**Multiple instantiations of the same interface for the same type are permitted**. They coexist by
distinguishing their injected method signatures and following RFC-011a's method-level overloading
rules. RFC-011a explicitly specifies overloading only at the method level; this rule adds an
instantiation-level layer: the legality of coexisting same-named interface instantiations is
determined by whether the expanded method signatures conflict (a conflict produces E1097, from the
same source as the field/method namespace rules).

#### Propagation Interface Try (Phase 2: Decided and Implemented)

The interface name for the interface-based form of `?` is `Try`, with a four-method shape (decided
in Phase 2 on 2026-09-22):

```yaoxiang
Try: (Self: Type, T: Type, E: Type) -> Type = {
    is_failure: (self: &Self) -> Bool,
    success:    (self: &Self) -> T,
    residual:   (self: &Self) -> E,
    from_error: (E) -> Self,
}
```

- **Division of responsibilities**: `is_failure` determines success or failure, `success` extracts
  the success payload, `residual` extracts the failure payload, and `from_error` provides the bridge
  for cross-type propagation (when the `T` of `f()?` differs from the outer `U`, it reconstructs the
  failure value from `E`). The lowering of `?` uniformly generates a four-method call chain—if
  `is_failure(t)` is true, it generates `Ret from_error(residual(t))`; otherwise, the expression's
  value is `success(t)`. It no longer manually emits a sequence of variant checks, and `Result` /
  `Option` (the std yx implementations) and user-defined Try types follow the same path.
- **Unreachable branches**: by contract, the failure arm of `success` and the success arm of
  `residual` are unreachable. The implementation uses `assert(false)` to diverge (`assert` returns
  `Never`, and the explosion principle `Never <: T` permits it; type-system.md §2.2).
- **Checking**: typecheck queries the interface implementation registry (the Self position matches
  nominally, while abstract entries are instantiated using the scrutinee's actual arguments); the
  enclosing function's return type must also implement `Try`, and its `E` position must be able to
  accept the failure value (the semantics of E1081/E1082/E1083 become interface-based accordingly).
- **Moving `Result` to std**: the type definitions and Try implementations of `Result` / `Option`
  move to `std/result.yx` / `std/option.yx` (pure YaoXiang), and the native `ok`/`err` constructors
  are retired—the variant construction syntax `Result(T, E).ok(v)` becomes the only construction
  path (the constructor hard-coding problem is resolved together with the retirement of the parser's
  special cases). Option's Try residual type is `Void` (corresponding to Rust's Try experiment and
  NoneT semantics).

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
    println(a == b)             # false — Equal is auto-derived; no instantiation required
    println(a == a)             # true
}
```

#### Custom Equality (Overriding Auto-Derivation)

```yaoxiang
Vec3: Type = {
    x: Float,
    y: Float,
    z: Float,
    Equal(Vec3, Vec3),
}

# Floating-point comparison with a tolerance, overriding field-wise auto-derivation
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
// T: Add ≜ Add(T, T, T) is registered; T: Multiply ≜ Multiply(T, T, T) is registered
combine: (T: Add + Multiply)(a: T, b: T, c: T) -> T =
    a * b + c
```

(The `Zero` / `One` in RFC-011's signature example, `T: Add + Multiply + Zero`, are outside this
RFC's scope—they are constant members rather than operators, and "interface members without a
receiver" have no precedent in RFC-011a; see Open Questions.)

### Syntax Changes

**No new syntax and no new keywords**. Every capability is composed from existing mechanisms:

| Capability              | Existing mechanism reused                                             |
| ----------------------- | --------------------------------------------------------------------- |
| Interface declaration   | RFC-011a Phase 1                                                      |
| Interface instantiation | RFC-011a Phase 2 (`Dog: { Animal(Dog) }`)                             |
| Method implementation   | RFC-011a Phase 3 (external declaration `Point.add`)                   |
| Associated types        | RFC-011 §3.1 (interface type parameters)                              |
| Multi-position indexing | Existing tuple-packing parser + instantiation-level overloading rules |
| Operator precedence     | **Fixed by the language**; not open to user definition                |

## Detailed Design

### Type System Impact

**New interfaces** (Layer 2): `Add` `Subtract` `Multiply` `Divide` `Modulo` `Equal` `Index` (`Try`
in Phase 2).

**Interface implementation registry**: the central decision point for operators. It aggregates core
default registrations (for primitive types) and user instantiations (the `ImplementationProof`
produced by `check_interface_instantiation`). The authorization checks for `+` / `==` / `[]` and
constraint solving for `T: Add` (`check_trait_bounds` in `bounds.rs`) **query the same table**—there
is no gap in which "the constraint says it is valid, but the operator says it is not".

**Structural derivation of `Equal`**: a structural rule is layered on top of the registry (all
fields comparable ⇒ comparable), with primitive types covered by core registrations and recursive
closure. The `Equal` registration and old automatic derivation in `trait_data.rs` are disabled.

**Separation of operator lookup and name resolution**: operators such as `+` query only the registry
and do not use ordinary name resolution; a local same-named binding (such as the type-level `Add`
family) does not affect operators (see "Names and Registration").

**Orphan rule**: an operator implementation may be written only in the **module that defines the
type**—because `Int` is defined in the core, only the core may register `Int`; because `Point` is
defined in a user module, only its definer may register it. All types follow the same rule, and
built-in types receive no special privilege.

### Runtime Behavior

**Zero runtime overhead**: operators determine their call target at compile time (static dispatch).
Primitive types (`Int`/`Float`/`String`/`List`) retain a **native-instruction fast path** and do not
use interface dispatch; auto-derived struct `==` generates native field-wise comparison; `==` / `!=`
in `Any` (dynamic type) positions retain their existing runtime comparison (the RFC-036 test
framework's `assert_eq` depends on this behavior and is unaffected).

**Correction of `%` semantics**: `-7 % 3` changes from `-1` (truncated remainder) to `2`
(mathematical modulo). The interpreter (`checked_rem`), constant folding (`a % b`), and bytecode
(`I64_REM`) are modified in all three places.

### Compiler Changes

| Component                            | Change                                                                                                                                                                                                                                                                   |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `typecheck/inference/expressions.rs` | The `infer_binary` allowlist becomes a dual path of "native fast path + registry lookup"; the `Expr::Index` allowlist gains an interface-query branch                                                                                                                    |
| `typecheck/inference/bounds.rs`      | `check_trait_bounds` changes operator interface-name lookup to query the interface registry (`Equal` includes structural derivation)                                                                                                                                     |
| `typecheck/checker.rs`               | Adds structural derivation of `Equal` (after record definitions); adds instantiation-level overloading rules (multiple instantiations of the same interface coexist according to method signatures)                                                                      |
| `middle/core/ir_gen.rs`              | Adds a method-call dispatch branch for `Expr::Index`; generates native field-wise comparison for struct `==` without an explicit `equal`; changes `Mod` instructions to mathematical modulo                                                                              |
| Interface registry (new)             | Layer 0 mapping-table constants + operator-to-interface lookup functions + core default registrations (`Int`/`Float`/`String`/`List`, etc.)                                                                                                                              |
| `trait_data.rs`                      | Disables the `Equal` registration and old automatic derivation (`Clone`/`Dup`/`Debug` remain unchanged)                                                                                                                                                                  |
| Diagnostics                          | Reuses the `E1101` family (type does not implement interface) for an unmet `Equal` precondition (linear token); removes the word "Result" from the `E1081`/`E1082` messages (implemented with Phase 2's `Try`, with three-way synchronization under the RFC-013 process) |

### Backward Compatibility

**Primitive-type operations remain unchanged**: `1 + 2`, `"a" + "b"`, `[1] + [2]`, and `1 < 2` all
retain their native paths, with unchanged behavior and performance.

**`1 + 2.5` changes from a compilation error to legal code**: after the core registration
`Add(Int, Float, Float)`, mixed arithmetic previously rejected by the allowlist becomes available
and returns `Float`. This is a new capability, and no existing code is affected.

**Correction of `%` semantics**: `-7 % 3` changes from `-1` to `2`. It is classified as a **defect
correction** (the documentation has long promised modulo; see Motivation §5), with no compatibility
period; the existing test corpus contains no cases that depend on negative `%` (verified).

**Struct `==` changes from a runtime error to available behavior**: previously, `Struct == Struct`
always produced an E6007 runtime error, while after wiring it is available through automatic
derivation—an improvement from broken to working, with no existing valid code affected.

**`Any` equality is unaffected**: dynamic type positions retain runtime comparison (RFC-036's
`assert_eq` assertion family depends on it and remains available before and after this change).

**`f[0]` positional binding remains unchanged**: `distance[0]` is a compiler built-in capability
from RFC-004, **does not use the `Index` interface**, and is unaffected.

**`?` is transparent to existing code** (Phase 2): after `Result` receives a `Try` instantiation,
existing uses of `?` behave exactly as before.

## Trade-offs

### Advantages

- **Fulfills RFC-011's operator constraints**: `T: Add + Multiply` changes from a paper-only
  capability (in fact, a compilation error) to an implementable mechanism, without modifying the
  accepted RFC's main text
- **Removes `Result`'s binding to core** (Phase 2): after `?` and constructors become
  interface-based, `Result` can belong to std, aligning with RFC-013's existing positioning
- **Fixes an empirically verified defect**: `Point == Point` works out of the box, incidentally
  fixing the inability of `list.contains` to handle structs
- **Zero new syntax**: reuses RFC-011a's existing mechanisms without touching parser syntax rules
- **Zero runtime overhead**: static dispatch + native fast paths for primitive types
- **Enables user-defined containers**: `Box(T)[0]` changes from "always fails" to available
- **Improves internal language consistency**: Tuple/List already use element-wise comparison, and
  record types complete the set; arithmetic interfaces use three parameters, matching the shape of
  Index; RFC-011 §8.3's lifting table and the interface registry are unified

### Disadvantages

- **Automatic derivation of `Equal` is a silent default**: in the future, withdrawing "records are
  comparable by default" would be a breaking change. This position is accepted because it is
  consistent with the existing behavior of Tuple/List, and explicit instantiation can always
  override it
- **The `Equal` precondition rejects types containing linear tokens**: a type containing an `&mut`
  field cannot be compared with `==`. This is the semantically correct cost, but it requires clear
  diagnostics identifying the responsible field
- **Interface instantiation has an explicit cost**: each arithmetic operator requires one
  instantiation line plus a method (`Equal` is exempt because it is auto-derived). RFC-011a's syntax
  makes implicit derivation impossible (in exchange, there is no magic in the `Self` type parameter)
- **Correcting `%` semantics is a behavior change**: although classified as a defect correction, it
  must still be noted in migration documentation

## Alternatives

### Option A: Implement Only Layer 1 (Dispatch by Method Name), Without the Interface Layer

`+` would check only whether a method named `add` exists, without requiring an `Add` interface
implementation.

**Reason for rejection**: RFC-011's `T: Add` constraint would become disconnected from operators—the
constraint queries an interface, while the operator queries a method name, and the two could produce
inconsistent answers. It would also be impossible to provide an accurate compile-time diagnostic
when `+` is used with a type that cannot be added.

### Option B: Introduce Constructor Syntax `Ok(x)` / `Some(x)` to Solve the `?` Problem

Instead of making `?` interface-based, add constructor syntax to sum types.

**Reason for rejection**: this conflicts with RFC-010 (accepted). RFC-010 explicitly states that sum
types are uniformly expressed using record types and that **two syntaxes are unnecessary**, and it
explicitly deprecates the `|` syntax. Introducing constructors would create a second way to express
the same thing. It would also solve only `?`, not `Point == Point` or indexing of user-defined
containers.

### Option C: Make Comparison Operators Part of the Initial Interface Set (Introducing `Ordering`)

`<` `<=` `>` `>=` would use a `Compare` interface returning a three-valued `Ordering`.

**Reason for rejection**: `<` is already a **first-class IR instruction** in YaoXiang
(`Instruction::Lt/Le/Gt/Ge`), and making it interface-based would force primitive types through an
unnecessary path. Introducing `Ordering` would also bring a complete set of separate concerns,
including comparison/ordering of `Ordering` itself and the distinction between floating-point `NaN`
under `PartialOrd` versus `Ord`. These belong in a separate RFC. The requirements exposed by current
empirical testing (`Point == Point`, `list.contains`) require **only `Equal`**.

### Option D: Use Abbreviated Operator Names (the `Add` Interface Has Method `add`, but the Interface Is Named `Mul`)

**Reason for rejection**: RFC-011's main text already states `T: Add + Multiply + Zero`; using
abbreviations would require modifying an accepted RFC.

### Option E: Support Only Explicit Instantiation for `Equal`, Without Automatic Derivation

**Reason for rejection**: it would be unacceptable for users' own types not to support `==`;
moreover, `(1, 2) == (1, 2)` and `[1] == [1]` already use element-wise comparison today, and only
record types are excluded, which is already inconsistent. Explicit instantiation is retained as an
override mechanism, satisfying custom requirements as well.

### Option F: Hard-Code the Return Type of Arithmetic Interfaces to `-> Self`

**Reason for rejection**: the method for `Add(Int, Float)` would be forced to return `Int`, making
`1 + 2.5` impossible to express correctly; vector scaling `Multiply(Point, Float)` would likewise be
impossible to express. RFC-011 §8.3's lifting type family `(Int, Float) => Float` would also lose
its implementation target. The three-parameter shape `(Self, R, O)` is uniform with
`Index(Key, Value)`.

## Implementation Strategy

### Dependencies

| Dependency                              | Status         | Affected part of this RFC                                                                  |
| --------------------------------------- | -------------- | ------------------------------------------------------------------------------------------ |
| RFC-011a interface mechanism, Phase 1–3 | ✅ Implemented | The foundation of Layer 2 (verified as runnable)                                           |
| RFC-010 record-based construction path  | ✅ Implemented | **Phase 2**: the construction side of `?` + retirement of constructor parser special cases |
| RFC-010b variant destructuring          | ✅ Implemented | **Phase 2**: `match` form for `Result.residual`, exhaustiveness                            |
| RFC-009 linear-token inference          | Partial        | Precondition checking for `Equal`                                                          |

### Phased Implementation

The work is divided into two groups according to **interface dependencies** (a design constraint,
not a schedule):

**Phase 1 — Independent of RFC-010/010b**:

- Layer 0 mapping table + interface implementation registry + Layer 1 dispatch wiring
- Seven interfaces: `Add` `Subtract` `Multiply` `Divide` `Modulo` `Equal` `Index` (three-parameter
  form)
- Automatic derivation of `Equal` + linear precondition + constraint solving redirected to the
  registry
- Correction of `%` semantics (including the interpreter, constant folding, and bytecode)
- Runtime comparison retained for `==` in `Any` positions
- **Benefits**: `Point + Point`, `Point == Point` (without ceremony), `Box(T)[0]`, `1 + 2.5`, and
  `T: Add` constraints all become available

**Phase 2 — Depends on RFC-010 / RFC-010b; the `Try` shape must be finalized before work begins**:

- Finalize the `Try` interface shape (see Open Questions)
- Make `?` interface-based and retire parser special cases for constructors (`ok`/`err`/`some`),
  switching to RFC-010's record construction path
- Move `Result` from core to std (based on RFC-013's existing positioning)

### Risks

| Risk                                                                                               | Mitigation                                                                                                 |
| -------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| The `%` semantic change affects existing user code                                                 | Classify it as a defect correction + verify that the test corpus has no negative `%` dependencies          |
| The silent default for automatic derivation of `Equal` will be difficult to withdraw in the future | Position settled: consistent with existing Tuple/List behavior, and explicit instantiation can override it |
| The two paths for primitive types (native + registered) become inconsistent                        | Gate: registered core semantics must match native instruction semantics (two views of the same table)      |
| Registry queries slow compilation                                                                  | Index the table by type name + cache instantiation results (reusing RFC-011a's proof)                      |
| Instantiation-level overloading introduces ambiguity                                               | Follow the same rule as method-level overloading: a signature conflict produces E1097                      |

## Coordination with Other RFCs

This RFC is the **originator of the consumer requirement** and requires synchronized updates to the
following RFCs to maintain consistency (authorized revisions have been granted):

| RFC                                    | Required updates                                                                                                                                                                                                                                                                                                 |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **RFC-011** (accepted)                 | At the constraints section, note that `Add` / `Multiply` are defined and implemented by 011b (`T: Add` ≜ `Add(T, T, T)`); mark `Zero` / `One` / `PartialOrd` / `Fn` / `FnMut` as unresolved constraint names (for a future RFC); in §8.3's lifting type family, note its unification with the interface registry |
| **RFC-010** (accepted)                 | Clarify the requirement that "record fields serve as constructors"—the prerequisite for retiring constructor parser special cases in Phase 2                                                                                                                                                                     |
| **RFC-010b** (draft, formerly RFC-039) | Construction and destructuring must be paired; exhaustiveness checking must not depend on whether `Result` belongs to core or std (011b Phase 2 will migrate it)                                                                                                                                                 |
| **RFC-009** (accepted)                 | At the type-attribute section, add a cross-reference: the `Equal` precondition is "contains no `&mut` linear token" (not Dup)                                                                                                                                                                                    |
| **RFC-013** (accepted)                 | During Phase 2 implementation: remove the word "Result" from the `E1081` / `E1082` messages; reuse the `E1101` family for `Equal` precondition diagnostics—perform three-way synchronization under the RFC-013 process (codes/*.rs ↔ locales ↔ code table)                                                       |
| **RFC-018** (accepted)                 | After `%` changes to mathematical modulo, the `Mod → srem/urem` mapping table becomes invalid and must become `srem` plus sign correction (or a composition of `sdiv` + `mul` + `sub`); the mixed use of the terms "modulo" and "remainder" must also be corrected                                               |
| **RFC-036** (accepted)                 | No changes required. Note the relationship: `==` in `Any` positions retains runtime comparison, and the `assert_eq` assertion family is not affected by the gate                                                                                                                                                 |

> Basis for moving `Result` to std: RFC-013 already positions "std library `Result(T, Error)`", and
> RFC-014's layering places std within core sources. Phase 2 of this RFC is one of its
> implementation paths and no longer references another RFC number.

## Open Questions

- [x] ~~Does the semantic correction of `Modulo` require a compatibility period?~~ → **Closed**: the
      language reference has long specified "multiplication/division modulo", and the current
      remainder implementation violates the published documentation. It is handled as a defect
      correction, with no compatibility period (2026-09-22)
- [x] ~~Can users add operator implementations to existing types (orphan rule)?~~ → **Decided**:
      operator implementations may be written only in the module that defines the type. Because
      `Int` is defined in the core, only the core may register it; users may register only their own
      types. All types are treated equally, and built-in types receive no special privilege
      (2026-09-22)
- [ ] Should `Index` distinguish mutable indexing (similar to Rust's `IndexMut`)? (The initial scope
      is read-only; mutable indexing involves RFC-009's `WriteToken`, and RFC-011a already provides
      the `&mut Self` receiver precedent; defer this to a future RFC)
- [ ] Should the Key for multi-position indexing use tuple packing (the current approach) or
      multiple parameters (Swift style)? (Retain tuple packing and do not change the parser)
- [ ] The shape of `Zero` / `One`: constant members are not operators, and "interface members
      without a receiver" have no precedent in RFC-011a. A separate decision is required before the
      full sentence `T: Add + Multiply + Zero` from RFC-011 can be fulfilled
- [ ] The complete shape of the `Try` interface: `?` requires success/failure determination,
      success-payload extraction, and failure-path production of the enclosing return value; the
      single method `residual` is insufficient. It must be finalized before Phase 2 begins, together
      with retirement of constructor parser special cases
- [ ] The `?T` prefix type (RFC-026 FFI nullable annotation, RFC-018) and the `e?` suffix operator
      share the `?` symbol: their positions differ (type position versus expression position), so
      there is no conflict; an explicit written explanation is sufficient
- [ ] `PartialOrd` / `Ordering` (making comparison operators interface-based): a separate RFC;
      explicitly out of scope for this RFC

---

## Appendix A: Research Evidence

All empirical results below were reproduced on **0.8.0** (`target/debug/yaoxiang-rs.exe`).

### A.1 Interface Mechanism Availability (the Foundation of This RFC)

| Capability                                                                     | Empirical result                                       |
| ------------------------------------------------------------------------------ | ------------------------------------------------------ |
| Interface declaration `Animal: (Self: Type) -> Type = {...}`                   | ✅ Can be defined                                      |
| Interface instantiation + external method `Dog: { Animal(Dog) }` + `Dog.speak` | ✅ Runs correctly (unit test in `tests/rfc011a.rs`)    |
| Interface instantiation + **internal** method declaration                      | ❌ `E1097` (field and method share the same namespace) |
| Method dispatch `d.speak()`                                                    | ✅ Runs correctly                                      |

**Note**: `E1097` means operator methods must use the **external declaration** form
(`Point.add: (self: &Point, ...)`), consistent with RFC-011a's examples. `method_bindings` is
registered in `environment.rs` (`add_method_binding`) and queried by the call-target resolution and
field-lookup-failure fallback paths in `expressions.rs`.

### A.2 Current State of Operators

| Expression                                | Current state                                                                                            |
| ----------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `1 + 2` / `"a" + "b"` / `[1] + [2]`       | ✅ Hard-coded allowlist (Int/Float/String/List, **requires both operands to have the same type**)        |
| `1 + 2.5` (Int + Float)                   | ❌ Compilation error (allowlist requires both operands to have the same type)                            |
| `-7 % 3`                                  | `-1` (truncated remainder; the `%` allowlist contains only Int/Float and differs from the `+` allowlist) |
| `Point(1,2) == Point(1,2)`                | ❌ `E6007` (Eq fails at runtime for Struct)                                                              |
| `(1,2) == (1,2)` / `[1] == [1]`           | ✅ Runtime element-wise comparison (Struct is the only gap)                                              |
| `a == b` in an Any position (`assert_eq`) | ✅ Runtime comparison (verified by RFC-036)                                                              |
| `f[0]` (function positional binding)      | ⚠️ Valid only within the declaration; as an expression, reports `E3006`                                  |
| `arr[0, 1]` (multi-position)              | ✅ Tuple packing, `list([1, 2])`                                                                         |

### A.3 Hard-Coded Locations of `?` and Constructors

```rust
// src/frontend/core/typecheck/inference/expressions.rs
let expected_result = MonoType::make_result(ok_ty.clone(), expected_err.clone());

// src/middle/core/ir_gen.rs
Instruction::VariantTag { group: "Result".to_string(), .. }
// variant 0 = ok, variant 1 = err
```

Constructor side: `ok(T)` / `err(E)` / `some(T)` are recognized by the parser (Language
Specification `syntax.md` §1.4.2); `is_ok` / `unwrap` and similar functions in `std/result.rs`
perform pattern matching with `variant_id 0/1`. Moving "Result to std" requires solving both halves
(`?` + constructors), both of which are assigned to Phase 2.

## Appendix B: Design Decision Log

| Decision                                    | Resolution                                                                                                                                                                                                                                                                                                       | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Date       |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| Architecture                                | Three-layer separation (mapping table / dispatch substrate / interface contracts)                                                                                                                                                                                                                                | Merging the layers would disconnect RFC-011 constraints from operators                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | 2026-09-15 |
| Operator authorization condition            | Must implement the interface (Layer 2 is the authorization condition)                                                                                                                                                                                                                                            | Ensures that `T: Add` and `+` correspond exactly                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | 2026-09-15 |
| Interface naming                            | Full words (`Multiply`, not `Mul`)                                                                                                                                                                                                                                                                               | Does not modify the accepted main text of RFC-011                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | 2026-09-15 |
| `%` interface name                          | `Modulo` (mathematical modulo)                                                                                                                                                                                                                                                                                   | The name pins down the semantics                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | 2026-09-15 |
| Comparison operators                        | Not interface-based in the initial scope; retain native IR instructions                                                                                                                                                                                                                                          | They are already first-class instructions; `Ordering` would bring a complete set of independent problems                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | 2026-09-15 |
| `Ordering`                                  | Not introduced in the initial scope                                                                                                                                                                                                                                                                              | No concrete requirement drives it; it belongs in a separate RFC                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | 2026-09-15 |
| Associated types                            | Use interface type parameters; do not introduce `type` member syntax                                                                                                                                                                                                                                             | RFC-011a already settled on this approach (`Iterator: (Item: Type)`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | 2026-09-15 |
| Unification of method bindings and indexing | Conceptually unified; the interface handles only container indexing                                                                                                                                                                                                                                              | The key for positional binding is a compile-time constant and the result type requires type-family evaluation, so users cannot implement it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | 2026-09-15 |
| Multi-position indexing                     | Tuple packing + overloading by Key type; no variadic interface                                                                                                                                                                                                                                                   | Does not change the parser                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | 2026-09-15 |
| Bitwise / unary operators                   | Not included in the initial scope                                                                                                                                                                                                                                                                                | Rare for custom types; YAGNI                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | 2026-09-15 |
| Arithmetic interface shape                  | Three type parameters `(Self, R, O)`; `T: Add` ≜ `Add(T, T, T)`                                                                                                                                                                                                                                                  | The result type is explicit, allowing `1 + 2.5` and scaling to be expressed; RFC-011 §8.3's lifting table is unified with the registry; the shape is uniform with `Index(Key, Value)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | 2026-09-22 |
| Derivation of `Equal`                       | Default automatic derivation + explicit instantiation override; constraints use the same criterion                                                                                                                                                                                                               | "A user's own type cannot use ==" is unacceptable; Tuple/List already use element-wise comparison and Struct is the only gap                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | 2026-09-22 |
| `Equal` precondition                        | "Contains no `&mut` linear token", **not Dup**                                                                                                                                                                                                                                                                   | RFC-011 §2.4 explicitly states that primitives are not Dup; using Dup as a precondition would incorrectly reject `Point{Float,Float}`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | 2026-09-22 |
| Separation of names and registration        | Operators query only the interface implementation registry, not name resolution                                                                                                                                                                                                                                  | Local same-named bindings (such as the type-level `Add` family) do not interfere with operators; RFC-011 §5.2's example requires no changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | 2026-09-22 |
| Orphan rule                                 | Implementations follow the module that defines the type                                                                                                                                                                                                                                                          | All types are treated equally, and built-in types receive no special privilege                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | 2026-09-22 |
| `Any` equality                              | Retain runtime comparison; do not query the registry                                                                                                                                                                                                                                                             | RFC-036's `assert_eq` assertion family already depends on this behavior                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | 2026-09-22 |
| `Try` shape                                 | Decided: four methods (is_failure/success/residual/from_error) + assert-Never unreachable-branch semantics; implemented                                                                                                                                                                                          | `?` requires three capabilities, and the single method `residual` is insufficient; constructor parser special cases are retired together with moving Result to std                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | 2026-09-22 |
| Classification of `%` semantics             | Defect correction (the documentation already promised modulo), with no compatibility period                                                                                                                                                                                                                      | `reference/index.md`'s "multiplication/division modulo" is prior evidence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | 2026-09-22 |
| Basis for moving `Result` to std            | Cite RFC-013's existing positioning; do not reference a nonexistent RFC number                                                                                                                                                                                                                                   | RFC-013 already states "std library `Result(T, Error)`"                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | 2026-09-22 |
| Removal of call-site constraint rechecking  | Proposal A: remove the call-site recheck dead code and the `generic_fn_constraints` propagation chain; retain the E1106 diagnostic code but stop emitting it                                                                                                                                                     | Structural dead code: by the time the recheck is reached, `last_type_args` is always empty ⇒ `get(idx)` is always `None` ⇒ `continue` short-circuits ⇒ E1106 is unreachable on every path; moreover, the recheck criterion (querying the interface implementation registry) and the active execution plane (mono rewriting `Call "T.add"` according to the function table) inherently diverge under the "constraints use the same criterion" principle. Empirical result: when a constraint is unimplemented, checking produces 0 errors and failure is deferred to runtime (the rewritten target is absent from the function table), reproducible with the "constraint type + unimplemented interface + call" corpus. The checking layer and criterion for an unimplemented constraint are registered under issue #519 pending design | 2026-10-31 |
| Type-parameter constraint validation        | Constraints are registered and exported through `GenericTypeDef.type_param_bounds`; module-tail finalize traverses this module's type bodies and top-level signatures and reports E4001 for generic applications. Function operator constraints continue to be handled solely by mono dispatch rewriting (E1106) | This is **declaration-surface** validation (the instantiation `Pair(NoAdd)` of `Pair: (T: Add) -> Type`), not the **call-site** recheck removed on 2026-10-31: it does not reintroduce the `last_type_args` channel and does not alter the execution plane for function constraints. It occurs after finalize because user-type interface implementation entries are complete only then; checking earlier would incorrectly reject the valid `Pair(Vec3)`                                                                                                                                                                                                                                                                                                                                                                              | 2026-12-10 |

## Appendix C: Glossary

| Term                              | Definition                                                                                                                                                                                      |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Layer 0                           | A fixed operator-to-method-name mapping table; a language-level constant that users cannot change                                                                                               |
| Layer 1                           | A dispatch substrate that looks up and calls methods by `Type.method` key                                                                                                                       |
| Layer 2                           | The interface contract layer, providing the basis for generic constraints and serving as the operator authorization condition                                                                   |
| Interface implementation registry | The aggregate implementation table containing core default registrations and user instantiations; the sole criterion for operator lookup and constraint solving, independent of name resolution |
| Native fast path                  | The hard-coded operation path retained for primitive types, bypassing interface dispatch                                                                                                        |
| Positional binding                | RFC-004's `f[0]` syntax, binding a function parameter position as a method at compile time                                                                                                      |
| Automatic derivation              | A field-wise `==` generated by the compiler for a record whose fields are all comparable; explicit instantiation can override it                                                                |

## References

- [RFC-011: Generic Type System Design](011-generic-type-system.md) — `T: Add + Multiply + Zero`
  constraints, associated types
- [RFC-011a: Interface Implementation and Dynamic Dispatch](011a-interface-implementation.md) —
  interface declaration/instantiation/overloading rules
- [RFC-009: Ownership Model Design](009-ownership-model.md) — `&mut T` linear token
- [RFC-004: Multi-Position Joint Binding for Curried Methods](004-curry-multi-position-binding.md) —
  `f[0]` syntax
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — sum type expressions
- [RFC-013: Error Code Specification](013-error-code-specification.md) — positioning of `Result`
  under std, error-code process
- [RFC-010b: Pattern Matching Completeness (Variant Destructuring and Exhaustiveness)](010b-pattern-matching-completeness.md)
- [Rust `std::ops::Index`](https://doc.rust-lang.org/std/ops/trait.Index.html) — associated type
  `Output` design
- [Swift Subscripts](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/subscripts/)
  — multi-parameter subscripts
