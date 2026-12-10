---
title: 'Pattern Matching'
---

# Pattern Matching

In [match basics](../control-flow/match.md), you learned the basic uses of `match`—literals,
identifiers, and wildcards. Now let's explore the full capabilities of pattern matching in YaoXiang.

## Complete Pattern Types

According to the syntax specification, the complete definition of `Pattern` is:

```
Pattern     ::= Literal       # Literal pattern: 42, "hello"
            | Identifier      # Identifier pattern: capture the value
            | Wildcard        # Wildcard: _
            | StructPattern   # Struct pattern: destructure a record
            | TuplePattern    # Tuple pattern: destructure a tuple
            | EnumPattern     # Enum pattern: destructure a variant
            | OrPattern       # Or pattern: pattern1 | pattern2
```

You learned the first three basic patterns in the previous chapter. This chapter focuses on the
latter four advanced patterns.

## Enum Patterns

Enum patterns are the most commonly used advanced feature of `match`. They can destructure enum
variants and extract the data they contain.

### Basic Enum Matching

```yaoxiang
use std.result

// The function uses match to handle Result
handle: (r: Result(Int, String)) -> String = match r {
    ok(value) -> "成功！得到的值是: {value}",
    err(msg) -> "出错啦: {msg}",
}

main: () -> Void = {
    // Variant constructors must be type-qualified—writing bare ok(42) reports E1001
    a = Result(Int, String).ok(42)
    b = Result(Int, String).err("连接超时")

    print(handle(a))  // Success! The value obtained is: 42
    print(handle(b))  // Error: Connection timed out
}
```

### The Option Type

Option comes from the standard library: first `use std.option` to access the variant set.

```yaoxiang
// Option comes from the standard library: first use std.option to access the variant set
use std.option

describe: (opt: Option(Int)) -> String = match opt {
    some(n) -> "有值: {n}",
    none() -> "什么也没有",
}

main: () -> Void = {
    // Variant construction also requires type qualification; the payload-free none must be written as none()
    print(describe(Option(Int).some(100)))  // Has a value: 100
    print(describe(Option(Int).none()))     // Nothing
}
```

### Custom Enums

```yaoxiang
// Define a color enum
Color: Type = { red: () -> Color, green: () -> Color, blue: () -> Color }

to_hex: (c: Color) -> String = match c {
    red() -> "#FF0000",
    green() -> "#00FF00",
    blue() -> "#0000FF",
}

main: () -> Void = {
    // Variant construction requires type qualification; for non-generic types, the constructed value must be annotated with `: Color` to match
    c: Color = Color.red()
    print(to_hex(c))  // #FF0000
}
```

Variants without data require parentheses in pattern position (`red()`); writing bare `red` is
treated as an identifier pattern, and the compiler then reports `E1031 Unreachable pattern`.

## Struct Patterns (Record Destructuring)

Struct patterns destructure records by field name, and the pattern header includes the type name. A
field can be written as a shorthand binding (`x`) or as `field name: subpattern` (for example,
`x: 0`):

```yaoxiang
Point: Type = { x: Float, y: Float }
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

// Extract all fields: bind width/height to same-named variables, and ignore x/y with wildcards
area: (shape: Rect) -> Float = match shape {
    Rect { x: _, y: _, width: w, height: h } -> w * h,
}

main: () -> Void = {
    r = Rect(x= 0.0, y= 0.0, width= 10.0, height= 20.0)
    print(area(r))  // 200.0
}
```

`Rect { width: w, height: h }` means "extract the `width` field from the record and bind it to the
variable `w`, and extract the `height` field and bind it to the variable `h`." `x: _` and `y: _`
mean "these fields exist, but their values are not important." The **shorthand form** is
`Rect { x, y }`—when the field name and variable name are the same, the name can be abbreviated.

Write `..` at the end of the field list to omit the remaining fields: only the listed fields are
read, and omitted fields are neither read nor bound:

```yaoxiang
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

area: (shape: Rect) -> Float = match shape {
    Rect { width: w, height: h, .. } -> w * h,
}

main: () -> Void = {
    r = Rect(x= 0.0, y= 0.0, width= 10.0, height= 20.0)
    print(area(r))  // 200.0
}
```

`..` may appear only once and must be at the end of the field list; `Rect { .., width }` produces a
syntax error (E0012). Without `..`, all declared fields must be covered; a missing field reports
E1034. An unknown field reports E1042, and the same field appearing more than once reports E1032.
`..` itself binds no names.

When all field subpatterns are bindings or wildcards, with no literals, the struct pattern is
irrefutable and can serve as a catch-all arm; `Rect { .. }` has no field subpatterns and is likewise
irrefutable. A field containing a literal makes the pattern refutable.

Generic records can also be destructured—the field types are substituted according to the type
arguments of the value being matched:

```yaoxiang
Box: (T: Type) -> Type = { v: T }

unbox: (b: Box(Int)) -> Int = match b {
    Box { v } -> v,
}

main: () -> Void = {
    b: Box(Int) = Box(42)
    print(unbox(b))  // 42
}
```

Nested patterns continue destructuring according to the substituted field types: a value of
`Box(Box(Int))` can extract both layers of payload at once with `Box { v: Box { v } }`.

When destructuring is unnecessary, you can access fields directly:

```yaoxiang
Point: Type = { x: Float, y: Float }

area_of: (p: Point) -> Float = p.x * p.y

main: () -> Void = {
    p = Point(x= 3.0, y= 4.0)
    print(area_of(p))  // 12.0
}
```

## Tuple Patterns

Tuple patterns destructure the individual elements of a tuple. Note that tuple types must be written
**directly inline**—a tuple alias declaration such as `Pair: Type = (Int, String)` produces a parse
error (`E0012`):

```yaoxiang
first: (p: (Int, String)) -> Int = match p {
    (n, _) -> n,
}

second: (p: (Int, String)) -> String = match p {
    (_, s) -> s,
}

main: () -> Void = {
    p = (42, "hello")
    print(first(p))   // 42
    print(second(p))  // hello
}
```

## Or Patterns

Combine multiple patterns with `|` to match any one of them:

```yaoxiang
Token: Type = { number: (Int) -> Token, plus: () -> Token, minus: () -> Token, times: () -> Token, divide: () -> Token, eof: () -> Token }

// Combine multiple variants into an "operator" category
// Note: variants in pattern position must include parentheses; writing bare `plus | minus` is treated as an identifier pattern,
// and reports E1033 "both sides of `|` must bind the same name set"
is_operator: (t: Token) -> Bool = match t {
    plus() | minus() | times() | divide() -> true,
    _ -> false,
}

main: () -> Void = {
    t: Token = Token.plus()
    print(is_operator(t))  // true
}
```

There are two hard rules for `|`: ① both sides must bind the **same set of variable names**
(`circle(r) | square(r)` is valid, while `circle(r) | square(s)` reports `E1033`); ② an or pattern
is only for choosing one alternative **within a single match arm**—do not split it into multiple
arms—`ok(0) -> ...` and `ok(n) -> ...` trigger `E1031 Unreachable pattern`.

## Guard Expressions (if Guards)

Add `if condition` after a match arm so that the match succeeds only when the pattern matches
**and** the condition is satisfied:

```yaoxiang
use std.result

// Guard expressions add an extra condition
// Note: arms with `if` are not included in the exhaustiveness check; a `_` must be added at the end (otherwise E1030)
can_drive: (a: Result(Int, String)) -> Bool = match a {
    ok(n) if n >= 18 -> true,
    _ -> false,
}

main: () -> Void = {
    print(can_drive(Result(Int, String).ok(20)))  // true
    print(can_drive(Result(Int, String).ok(16)))  // false
}
```

Variables in a guard expression come from the preceding pattern—`ok(n) if n >= 18` first captures
the value with `n`, then checks it using `n >= 18`.

## Exhaustiveness Checking

The YaoXiang compiler ensures that `match` covers every possible case. If a branch is missing, the
compiler reports an error:

```yaoxiang
Direction: Type = { north: () -> Direction, south: () -> Direction, east: () -> Direction, west: () -> Direction }

// ✅ Correct: all four directions are covered
// Note: variant construction must be written as `Direction.east()`, and bare `east` is an undefined variable (E1001)
turn: (d: Direction) -> Direction = match d {
    north() -> Direction.east(),
    east() -> Direction.south(),
    south() -> Direction.west(),
    west() -> Direction.north(),
}

main: () -> Void = {
    d: Direction = Direction.north()
    r = turn(d)
    print(r)
}

// ❌ Compile error: west is missing
// broken: (d: Direction) -> Direction = match d {
//     north() -> Direction.east(),
//     east() -> Direction.south(),
//     south() -> Direction.west(),
//     // west is not handled → compile error
// }
```

This is an important YaoXiang mechanism for preventing unexpected behavior at runtime—as soon as a
new variant is added, the compiler will remind you to update every `match` site.

## Nested Patterns

The real power of patterns comes from **nesting**—you can nest one pattern inside another:

```yaoxiang
Expr: Type = { literal: (Int) -> Expr, add: (Expr, Expr) -> Expr, mul: (Expr, Expr) -> Expr }

// Nested patterns: match literal again inside add
// An arm with a literal covers only that shape; the remaining shapes of the same variant are handled by the general arm below.
// `add(literal(0), right)` matches only `0 + x`, while `add(_, _)` covers the remaining additions.
simplify: (e: Expr) -> Int = match e {
    add(literal(0), right) -> 1,   // Matches 0 + x
    mul(literal(1), right) -> 2,   // Matches 1 * x
    add(_, _) -> 3,                // Remaining additions
    mul(_, _) -> 4,                // Remaining multiplications
    literal(n) -> n,               // Treat the literal itself as the result
}

main: () -> Void = {
    five: Expr = Expr.literal(5)
    zero: Expr = Expr.literal(0)
    one: Expr = Expr.literal(1)
    a: Expr = Expr.add(zero, five)
    b: Expr = Expr.mul(one, five)
    print(simplify(a))                    // 1
    print(simplify(b))                    // 2
    print(simplify(Expr.add(five, five))) // 3
    print(simplify(five))                 // 5
}
```

In `add(literal(0), right)`, the outer layer is the `add` variant pattern, while the inner layer is
the `literal(0)` literal pattern—two levels of nesting in a single match. An arm with a literal
covers only that shape; the remaining shapes of the same variant are handled by the general
`add(_, _)` / `mul(_, _)` arms below. Arm order still matters: `0 + 0` matches the first `add` arm
first.

## Summary

| Pattern Type     | Syntax            | Purpose                                                          |
| ---------------- | ----------------- | ---------------------------------------------------------------- |
| Literal          | `42`, `"hi"`      | Match an exact value                                             |
| Identifier       | `x`               | Capture the matched value                                        |
| Wildcard         | `_`               | Catch-all matching                                               |
| Enum             | `ok(value)`       | Destructure an enum variant                                      |
| Struct           | `Point { x, y }`  | Destructure record fields; use `..` to omit the remaining fields |
| Tuple            | `(a, b)`          | Destructure tuple elements                                       |
| Or               | `a \| b \| c`     | Match one of several alternatives                                |
| Guard expression | `pattern if cond` | Add an extra condition                                           |

`match` + pattern matching = the most powerful control-flow tool in YaoXiang. Master it, and you
will write safer, clearer code.
