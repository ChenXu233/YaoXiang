---
title: 'match Basics'
description: 'Use pattern matching to inspect the structure of values and check branch coverage'
---

# match Basics

`match` tries each pattern in order and executes the first branch that matches:

```yaoxiang
number = 2

text = match number {
    0 -> "零",
    1 -> "一",
    2 -> "二",
    _ -> "其他",
}

print(text)    // Two
```

A match arm is written as `pattern -> expression,`. `match` is an expression, and all branches have
the same result type.

## Basic Patterns

### Literal Patterns

```yaoxiang
response = 404

message = match response {
    200 -> "OK",
    301 -> "Moved",
    404 -> "Not Found",
    500 -> "Server Error",
    _ -> "Unknown",
}

print(message)    // Not Found
```

### Identifier Patterns

An identifier pattern binds the matched value to a variable:

```yaoxiang
use std.result

r: Result(Int, String) = Result(Int, String).ok(42)

description = match r {
    ok(value) -> f"成功，值是 {value}",
    err(error) -> "失败：" + error,
}

print(description)    // Succeeded; the value is 42
```

### Wildcard Patterns

`_` matches any value. Placing it in the final branch covers all remaining cases:

```yaoxiang
command = "exit"

action = match command {
    "start" -> "启动服务",
    "stop" -> "停止服务",
    "restart" -> "重启服务",
    _ -> "未知指令：" + command,
}

print(action)    // Unknown command: exit
```

### Enum Variant Patterns

A variant pattern destructures the payload by variant name:

```yaoxiang
Direction: Type = { north: () -> Direction, south: () -> Direction, east: () -> Direction, west: () -> Direction }

opposite: (d: Direction) -> Direction = match d {
    north() -> Direction.south(),
    east() -> Direction.west(),
    south() -> Direction.north(),
    west() -> Direction.east(),
}

d: Direction = Direction.north()
print(opposite(d))
```

Variants without a payload are written as `name()` in a pattern.

## Covering All Cases

`match` requires every possible value to match at least one branch. Enums must list every variant,
while other types can use `_` as the final branch:

```yaoxiang
value = true

result = match value {
    true -> "是",
    false -> "否",
}

print(result)
```

The compiler reports uncovered cases when a branch is omitted:

```text
match value {
    true -> "是",
}
// Error: incomplete pattern, missing false
```

## Match Order

`match` tries branches from top to bottom. Place more specific patterns first and `_` last:

```yaoxiang
score = 85

grade = match score {
    n if n >= 90 -> "A",
    n if n >= 80 -> "B",
    n if n >= 60 -> "C",
    _ -> "D",
}

print(grade)    // B
```

## Combining Multiple Patterns

Use `|` to write multiple patterns in one branch:

```yaoxiang
day = "sunday"

kind = match day {
    "monday" | "tuesday" | "wednesday" | "thursday" | "friday" -> "工作日",
    "saturday" | "sunday" -> "休息日",
    _ -> "无效",
}

print(kind)    // Rest day
```

For more patterns (record destructuring, tuples, ranges, nesting, and guards), see
[pattern matching](../pattern-matching/index.md).
