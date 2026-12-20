---
title: 'RFC-004: Design of Multi-Position Combined Binding for Curried Methods'
status: 'Accepted'
author: 'Chenxu'
created: '2025-01-05'
updated: '2026-09-16 (Added §Curried Chain Termination and Parentheses Semantics)'
issue: '#132'
---

# RFC-004: Design of Multi-Position Combined Binding for Curried Methods

## Parentheses Semantics in Curried Chains

Parentheses in the **return position** declare “this is a complete type (value),” and the curried
chain terminates there:

```yaoxiang
f: (a: Int) -> (b: Int) -> Int       # Currying: two parameter segments, f(1)(2)
g: (a: Int) -> ((b: Int) -> Int)    # Returns a function: one parameter segment, g(1) yields a function
```

Rationale: an annotation is a type. `g` declares `g(1) : (b: Int) -> Int`, so the value of `g(1)` is
the returned function. This is also the intended meaning of the notation in RFC-010 and the language
specification, `map: (T: Type) -> ((list: List(T), f: (x: T) -> R) -> List(R))`, and is consistent
with the method signature notation `-> ((self: ...) -> ...)` in `stdlib.md`.

A nested `Fn` without parentheses is curried (including RFC-011’s `(T: Type) -> (x: T) -> T`). Both
forms may be used.

## Summary

This RFC proposes an entirely new **multi-position combined binding** syntax that allows a function
to be bound precisely to any parameter position of a type. It supports both single-position binding
and multi-position combined binding, fundamentally resolving the question of “who is the caller?” in
curried binding without introducing the `self` keyword.

## Motivation

### Why Is This Feature Needed?

In the current language design, binding a standalone function as a type method presents the
following problems:

1. **Inflexible caller position**: Traditional binding can only fix `obj` in `obj.method(args)` as
   the first parameter
2. **Difficulty with multi-parameter binding**: When a method needs to accept multiple arguments of
   the same type, this cannot be expressed elegantly
3. **Ambiguity in curried semantics**: During partial application, it is difficult to distinguish
   “which position to bind to”

### Design Goals: Unifying Two Programming Perspectives

This design aims to **unify the functional and OOP perspectives**:

```yaoxiang
# Functional perspective: explicitly pass all arguments
distance(p1, p2)

# OOP perspective: implicit this
p1.distance(p2)

# The [positions] syntax sugar makes the two forms equivalent; both are function calls
Point.distance = distance[0]   # this is bound to position 0
```

**Core value**:

- The lower layer is a function; the upper layer is method syntax
- No `self` keyword is introduced, keeping the language concise
- Fully functional: method invocation is essentially argument passing
- `[0]`, `[1]`, and `[-1]` flexibly control the `this` binding position
- **Unified syntax**: Function definitions use the `name: (params) -> Return = body` format

### Current Problems

```yaoxiang
# Problems with the existing design:
Point: Type = { x: Float, y: Float }
Vector: Type = { x: Float, y: Float, z: Float }

distance: (a: Point, b: Point) -> Float = { ... }
transform: (p: Point, v: Vector) -> Point = { ... }

# Only the first parameter can be bound
Point.distance = distance  # equivalent to distance[0]
# p1.distance(p2) → distance(p1, p2) ✓

# But what if transform's signature were transform(Vector, Point)?
# The semantics p1.transform(v1) → transform(v1, p1) cannot be expressed
```

## Proposal

### Core Design: Explicit Position Specification

**Core rule: omitting `[n]` means no binding.** `Point.name = func` is only a namespace alias and
does not trigger any implicit binding. To make `.` call syntax such as `p.name(args)` work, it must
be specified explicitly: `Point.name = func[n]`.

#### Single-Position Binding

```yaoxiang
# Explicitly bind to the first Point parameter position (indexing starts at 0)
Point.distance = distance[0]
p1.distance(p2)                     # → distance(p1, p2)

# Bind to the second Point parameter position
Point.compare = distance[1]         # bind to the second Point parameter
p1.compare(p2)                      # → distance(p2, p1)
```

**Omitting `[n]` means no binding**:

```yaoxiang
# No [n] → pure namespace alias; no . call syntax
Point.distance = distance            # Only Point.distance(p1, p2)
# p1.distance(p2)  ❌  no binding

# Factory functions are naturally valid; no special handling is needed
create_point: () -> Point = { ... }
Point.create = create_point          # Point.create()   ✅
```

- Type safety: only matching types are bound, preventing errors
- Flexible control: precisely control the binding position through `[n]`

#### Curried Binding

When the number of function parameters is greater than the number of bound positions, a curried
function is generated automatically. **Binding is always an explicit operation.**

```yaoxiang
Point: Type = { x: Float, y: Float }

# Base function
scale: (p: Point, factor: Float) -> Point = {
    return Point(p.x * factor, p.y * factor)
}

# Explicitly bind to position 0 → currying: the remaining parameter factor is provided by the caller
Point.scale = scale[0]

# Calls
p1 = Point(2.0, 3.0)
scaled = p1.scale(2.0)       # → scale(p1, 2.0)

# Chained calls are more elegant
result = Point(2.0, 3.0).scale(2.0)  # → Point(4.0, 6.0)
```

### Positional Index Binding Syntax

Introduce `[position]` syntax to precisely control the relationship between function parameters and
type bindings:

```yaoxiang
# Syntax format: Type.method = function[positions]

# === Basic binding ===

# Single-position binding
Point.distance = distance[1]           # Bind to parameter 1 (indexing starts at 0)
# Usage: p1.distance(p2) → distance(p2, p1)

# Multi-position combined binding (tuple destructuring)
Point.transform = transform[1, 2]      # Bind to parameters 1 and 2
# Usage: p1.transform(v1) → transform(v1, p1)
# Original function signature: transform(Point, Vector) → Point
# After binding: Point.transform(Vector) → Point
```

### Detailed Syntax Definition

```
绑定声明 ::= 类型 '.' 标识符 '=' 函数名 '[' 位置列表 ']'

位置列表 ::= 位置 (',' 位置)*
位置     ::= 整数                    # placeholder
           | '_'                    # skip this position (placeholder)
           | 整数 '..' 整数         # position range (future extension)

函数名   ::= 标识符
类型     ::= 标识符 (泛型参数)?
```

### Builtin Binding

Bindings can be written directly inside a type definition, without a separate binding statement:

```yaoxiang
# Method 1: bind directly in the type definition body
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance = distance[0]           # Bind to position 0
}

# Method 2: anonymous function + position binding
Point: Type = {
    x: Float = 0,
    y: Float = 0,
    distance: ((a: Point, b: Point) -> Float)[0] = ((a, b) => {
        dx = a.x - b.x
        dy = a.y - b.y
        return (dx * dx + dy * dy).sqrt()
    })
}
# Syntax: ((params) => body)[position]
```

**Curried semantics**:

- When binding `distance = distance[0]`, the original function signature is
  `(a: Point, b: Point) -> Float`
- The generated method signature is `b: Point -> Float` (position 0 is filled in by the caller)

### Usage Examples

```yaoxiang
# === Complete example ===

Point: Type = { x: Float, y: Float }
Vector: Type = { x: Float, y: Float, z: Float }

# 1. Basic distance calculation
distance: (a: Point, b: Point) -> Float = {
    dx = a.x - b.x
    dy = a.y - b.y
    return (dx * dx + dy * dy).sqrt()
}

# Binding: Point.distance = distance[1]
# Call: p1.distance(p2) → distance(p2, p1)
# But we want p1.distance(p2) → distance(p1, p2), so:
Point.distance = distance[0]

# 2. Transform operation (multi-position combined binding)
transform: (p: Point, v: Vector) -> Point = {
    return Point(p.x + v.x, p.y + v.y)
}

# Bind Point.transform = transform[1]
# Call: p.transform(v) → transform(v, p) ❌
# Bind Point.transform = transform[0]
# Call: p.transform(v) → transform(p, v) ✓

# 3. Complex multi-parameter function
multiply: (a: Point, s: Float) -> Point = {
    return Point(a.x * s, a.y * s)
}

# Bind only parameter 1 (Point type), retaining parameter 3
Point.scale = multiply[0, _]
# Call: p.scale(2.0) → multiply(p, 2.0)

# 4. Cross-type binding
Circle: Type = { center: Point, radius: Float }

distance: (a: Circle, b: Circle) -> Float = {
    return a.center.distance(b.center) - a.radius - b.radius
}

# Bind the distance method to the Circle type
Circle.distance = distance[0, 1]
# Call: c1.distance(c2) → distance(c1, c2)
```

### Tuple Destructuring Support

```yaoxiang
# === Tuple destructuring binding ===

# The function accepts a tuple parameter
process_coordinates: (coord: (Float, Float)) -> String = {
    return match coord {
        (0.0, 0.0) -> "origin"
        (x, 0.0) -> "on x-axis at ${x}"
        (0.0, y) -> "on y-axis at ${y}"
        (x, y) -> "point at (${x}, ${y})"
    }
}

Coord: Type = { x: Float, y: Float }

# Automatic destructuring binding: Coord -> (Float, Float)
Coord.describe = process_coordinates[1]
# Usage: coord.describe() → process_coordinates((coord.x, coord.y))
```

### Multiple Return Value Binding

```yaoxiang
# === Multiple return value binding ===

min_max: (list: List(Int)) -> (Int, Int) = {
    min = list.reduce(Int.MAX, (a, b) => if a < b then a else b)
    max = list.reduce(Int.MIN, (a, b) => if a > b then a else b)
    return (min, max)
}

List.range: (T:Type)->((self: List(T)) -> (T, T)) = min_max[1]
# Usage: (min_val, max_val) = list.range()
```

## Detailed Design

### Compiler Implementation

### Type-Checking Rules

```rust
fn check_binding_type_compatibility(
    binding: &Binding,
    func: &Function
) -> Result<(), TypeError> {
    // 1. If searching for a position automatically (not explicitly specified), check whether a match was found
    if binding.positions.is_empty() {
        return Err(TypeError::NoMatchingParameter(
            binding.type_name.clone(),
            func.name.clone()
        ));
    }

    // 2. Validate that all position indices are valid
    for pos in &binding.positions {
        if *pos >= func.params.len() {
            return Err(TypeError::InvalidBindingPosition(*pos));
        }
    }

    // 3. Check type compatibility at the bound positions
    for pos in &binding.positions {
        let param_type = &func.params[*pos].type_;
        let binding_type = &binding.type_name;

        if !isAssignable(binding_type, param_type) {
            return Err(TypeError::IncompatibleTypes(
                binding_type, param_type
            ));
        }
    }

    // 4. Check that method call arguments match the remaining parameters
    Ok(())
}
```

### Runtime Behavior

| Scenario                  | Binding Syntax                 | Call                     | Converts To        |
| ------------------------- | ------------------------------ | ------------------------ | ------------------ |
| No binding                | `Point.distance = distance`    | `Point.distance(p1, p2)` | `distance(p1, p2)` |
| Single position           | `Point.distance = distance[0]` | `p1.distance(p2)`        | `distance(p1, p2)` |
| Single position           | `Point.distance = distance[1]` | `p1.distance(p2)`        | `distance(p2, p1)` |
| Negative index            | `Point.test = func[-1]`        | `p.test(a, b)`           | `func(a, b, p)`    |
| Multi-position (currying) | `Point.scale = scale[0]`       | `p.scale(2.0)`           | `scale(p, 2.0)`    |
| Placeholder               | `Type.method = func[1]`        | `obj.method(arg)`        | `func(arg, obj)`   |

**Notes**:

- **No binding**: `Point.name = func` is only a namespace alias and provides no `.` call syntax
- `[0]`: The caller is bound to position 0 (the first parameter)
- `[1]`: The caller is bound to position 1 (the second parameter)
- `[-1]`: The caller is bound to the final position (counted from the end)

## Trade-offs

### Advantages

- **Explicit binding**: `[n]` is the only binding mechanism; omitting it means no binding and no
  implicit behavior
- **Precise control**: Any parameter position can be bound, providing a high degree of flexibility
- **Type safety**: Fully type-checked at compile time; only type-matching bindings are allowed
- **Concise syntax**: The `[position]` syntax is intuitive and easy to understand
- **No `self` keyword**: Keeps the language concise
- **Currying-friendly**: Naturally supports partial application and chained calls
- **OOP-friendly**: Automatic currying lets OOP programmers migrate effortlessly

### Disadvantages

- **Learning cost**: Requires understanding positional indices
- **Compilation complexity**: Binding resolution and type checking increase compiler complexity
- **Debugging difficulty**: Error messages must clearly identify binding-position issues

## Alternatives

| Alternative            | Description                           | Why It Was Not Chosen                                                      |
| ---------------------- | ------------------------------------- | -------------------------------------------------------------------------- |
| `self` keyword         | Introduce Python/Rust-style `self`    | Violates YaoXiang’s philosophy of no implicit `self`                       |
| Named argument binding | Use named arguments `func(a=obj)`     | Requires modifying function signature definitions and increases complexity |
| Macro system           | Implement binding using macros        | Causes high runtime overhead and reduces type safety                       |
| Operator overloading   | Restrict `self` to specific positions | Produces inconsistent syntax and confusing semantics                       |

## Implementation Strategy

### Phase Breakdown

1. **Phase 1: Basic Binding** (v0.3)
   - Implement single-position `[n]` binding syntax (n starts at 0 and supports negative numbers)
   - Provide basic type checking and code generation
   - Add unit-test coverage

2. **Phase 2: Advanced Features** (v0.5)
   - Support range syntax `[n..m]`
   - Optimize position calculation at compile time

### Dependencies

- No external dependencies
- No direct relationship with RFC-001 (error handling)
- Can be implemented independently

### Risks

- Handling compatibility with the existing binding syntax
- Performance optimization strategy (compile-time expansion vs. runtime lookup)

## Open Questions

The following questions have been resolved in the design and are recorded in Appendix A:

- ~~Position indices start at 0~~ → Decided: start at 0
- ~~Negative indices~~ → Decided: supported
- ~~Placeholders~~ → Decided: use `_`
- ~~Range syntax~~ → Decided: implement

**Remaining open questions**:

- [ ] Handling compatibility with the existing binding syntax
- [ ] Performance optimization strategy (compile-time expansion vs. runtime lookup)

---

## Appendix

### Appendix A: Design Decision Record

| Decision            | Decision                                                                        | Rationale                                                                  |
| ------------------- | ------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Index base          | Starts at 0                                                                     | Consistent with tuple/parameter-list indexing                              |
| Negative indices    | Supported                                                                       | Flexible; counted from the end                                             |
| Placeholder         | `_`                                                                             | Concise, universal symbol                                                  |
| Range syntax        | Implement                                                                       | Batch binding, such as `[0..2]`                                            |
| Syntax style        | Infix `Type.method = func[positions]`                                           | Consistent with RFC-010                                                    |
| **Binding rule**    | **An explicit `[n]` is required to bind; omitting it means no binding**         | **No implicit behavior; function definitions and bindings are orthogonal** |
| **Namespace**       | **`Type.name` is merely namespace membership and does not trigger binding**     | **Separation of definitions and bindings**                                 |
| **Function syntax** | **Parameter names are declared in the signature as `name: (params) -> Return`** | **Consistent with RFC-010**                                                |

### Appendix B: Glossary

| Term                   | Definition                                                                                |
| ---------------------- | ----------------------------------------------------------------------------------------- |
| Binding position       | An index position in a function’s parameter list                                          |
| Combined binding       | Binding a type to multiple parameter positions                                            |
| Partial application    | Providing only some arguments and returning a function that awaits completion of the call |
| **Unified syntax**     | **`name: (params) -> Return = body`, with parameter names declared in the signature**     |
| **Namespace function** | **`Type.name` syntax; the function belongs to Type’s namespace and implies no binding**   |
| **Explicit binding**   | **`Type.name = func[n]`, the only method-binding mechanism**                              |

---

## References

- [Rust impl syntax](https://doc.rust-lang.org/book/ch05-03-method-syntax.html)
- [Haskell type classes](https://wiki.haskell.org/Type_class)
- [Kotlin extension functions](https://kotlinlang.org/docs/extensions.html)
