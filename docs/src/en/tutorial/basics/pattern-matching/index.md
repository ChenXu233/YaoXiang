---
title: 'Pattern Matching'
description: 'Destructure enums, records, and tuples using ranges, guards, and nested patterns'
---

# Pattern Matching

[`match` basics](../control-flow/match.md) introduced literals, variable capture, and wildcards.
This chapter explains how to destructure data according to the structure of a value.

## Enum Patterns

A variant pattern writes the variant name and uses patterns in parentheses to receive the payload:

```yaoxiang
use std.result

handle: (r: Result(Int, String)) -> String = match r {
    ok(value) -> f"成功：{value}",
    err(message) -> f"出错：{message}",
}

main: () -> Void = {
    a = Result(Int, String).ok(42)
    b = Result(Int, String).err("连接超时")

    print(handle(a))
    print(handle(b))
}
```

A variant without a payload is written as `name()` in a pattern and `Type.name()` when constructing
one.

The standard library's `Option(T)` can likewise be handled using variant patterns:

```yaoxiang
use std.option

describe: (opt: Option(Int)) -> String = match opt {
    some(n) -> f"有值：{n}",
    none() -> "没有值",
}

main: () -> Void = {
    print(describe(Option(Int).some(100)))
    print(describe(Option(Int).none()))
}
```

Custom variant types:

```yaoxiang
Color: Type = { red: () -> Color, green: () -> Color, blue: () -> Color }

to_hex: (c: Color) -> String = match c {
    red() -> "#FF0000",
    green() -> "#00FF00",
    blue() -> "#0000FF",
}

c: Color = Color.red()
print(to_hex(c))
```

## Record Patterns

A record pattern destructures a record by field name, with the type name written in the pattern
header:

```yaoxiang
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

area: (shape: Rect) -> Float = match shape {
    Rect { x: _, y: _, width: w, height: h } -> w * h,
}

r = Rect(x=0.0, y=0.0, width=10.0, height=20.0)
print(area(r))    // 200.0
```

When a field name is the same as the variable name, you can use the shorthand form `Rect { x, y }`.
`x: _` checks only that the field exists and does not bind its value.

Placing `..` at the end of the field list lets you read only the fields you list:

```yaoxiang
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

area: (shape: Rect) -> Float = match shape {
    Rect { width: w, height: h, .. } -> w * h,
}

r = Rect(x=0.0, y=0.0, width=10.0, height=20.0)
print(area(r))    // 200.0
```

Without `..`, the pattern must cover every field of the record.

Generic record types can also be destructured:

```yaoxiang
Box: (T: Type) -> Type = { v: T }

unbox: (b: Box(Int)) -> Int = match b {
    Box { v } -> v,
}

b: Box(Int) = Box(42)
print(unbox(b))    // 42
```

Nested patterns continue destructuring according to the type of each field:

```yaoxiang
Box: (T: Type) -> Type = { v: T }

unbox: (b: Box(Box(Int))) -> Int = match b {
    Box { v: Box { v } } -> v,
}

inner: Box(Int) = Box(7)
b: Box(Box(Int)) = Box(inner)
print(unbox(b))    // 7
```

## Tuple Patterns

Tuple patterns destructure by position:

```yaoxiang
first: (p: (Int, String)) -> Int = match p {
    (n, _) -> n,
}

second: (p: (Int, String)) -> String = match p {
    (_, s) -> s,
}

p = (42, "hello")
print(first(p))     // 42
print(second(p))    // hello
```

## Range Patterns

A range pattern `lo..hi` matches integers within the closed interval:

```yaoxiang
temp = 37

state = match temp {
    35..36 -> "偏低",
    36..38 -> "正常",
    _ -> "异常",
}

print(state)    // Normal
```

Range patterns cover the integers within the interval, so integer types still require `_` to handle
the remaining values.

## Or Patterns

Use `|` to combine multiple patterns in a single branch:

```yaoxiang
Token: Type = {
    number: (Int) -> Token,
    plus: () -> Token,
    minus: () -> Token,
    times: () -> Token,
    divide: () -> Token,
    eof: () -> Token,
}

is_operator: (t: Token) -> Bool = match t {
    plus() | minus() | times() | divide() -> true,
    _ -> false,
}

t: Token = Token.plus()
print(is_operator(t))    // true
```

Both sides of `|` must bind the same set of variable names. For example, `circle(r) | square(r)` is
valid because both sides bind `r`.

## Guards

Write `if condition` after a pattern to add a condition to the branch:

```yaoxiang
use std.result

can_drive: (a: Result(Int, String)) -> Bool = match a {
    ok(n) if n >= 18 -> true,
    _ -> false,
}

print(can_drive(Result(Int, String).ok(20)))    // true
print(can_drive(Result(Int, String).ok(16)))    // false
```

Guards are evaluated after the pattern captures values, and the condition can use variables bound by
the pattern.

## Exhaustiveness

The compiler checks whether `match` covers every possible value. Enums must list all variants, while
open types such as integers and strings require a `_` branch:

```yaoxiang
Direction: Type = {
    north: () -> Direction,
    south: () -> Direction,
    east: () -> Direction,
    west: () -> Direction,
}

turn: (d: Direction) -> Direction = match d {
    north() -> Direction.east(),
    east() -> Direction.south(),
    south() -> Direction.west(),
    west() -> Direction.north(),
}
```

A branch with a guard does not by itself prove that a value is covered, so you must still retain the
`_` branch.

## Nested Patterns

Patterns can be nested arbitrarily. The following function checks for the `0 + x` and `1 * x` shapes
in an expression:

```yaoxiang
Expr: Type = {
    literal: (Int) -> Expr,
    add: (Expr, Expr) -> Expr,
    mul: (Expr, Expr) -> Expr,
}

simplify: (e: Expr) -> Int = match e {
    add(literal(0), right) -> 1,
    mul(literal(1), right) -> 2,
    add(_, _) -> 3,
    mul(_, _) -> 4,
    literal(n) -> n,
}

five: Expr = Expr.literal(5)
zero: Expr = Expr.literal(0)
one: Expr = Expr.literal(1)

print(simplify(Expr.add(zero, five)))     // 1
print(simplify(Expr.mul(one, five)))      // 2
print(simplify(Expr.add(five, five)))     // 3
print(simplify(five))                     // 5
```

Branches are tried in the order they are written. `0 + 0` first matches `add(literal(0), right)`;
place more specific patterns first and general patterns after.

## Summary

| Pattern      | Example          | Purpose                                    |
| ------------ | ---------------- | ------------------------------------------ |
| Literal      | `42`, `"hi"`     | Match an exact value                       |
| Variable     | `x`              | Capture and bind a value                   |
| Wildcard     | `_`              | Match any value                            |
| Enum variant | `ok(value)`      | Destructure a variant payload              |
| Record       | `Point { x, y }` | Destructure by field                       |
| Tuple        | `(a, b)`         | Destructure by position                    |
| Range        | `80..89`         | Match an integer interval                  |
| Or pattern   | `a() \| b()`     | Share one branch between multiple patterns |
| Guard        | `n if n > 0`     | Add an additional condition                |

Continue learning about [Control Flow](../control-flow/index.md) or the
[Type System](../../advanced/type-system/index.md).
