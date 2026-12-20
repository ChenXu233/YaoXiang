---
title: 'Syntax Quick Reference'
description: 'Master the common syntax of YaoXiang on one page'
---

# Syntax Quick Reference

This page summarizes common syntax. For complete semantics, see the
[Language Specification](../reference/language-spec/index.md); for step-by-step learning, see the
[Tutorial](../tutorial/index.md).

## Variables

```yaoxiang
x = 42                    // Read-only binding
mut y = 0                 // Mutable binding
y = y + 1

name: String = "hello"    // Type annotation
```

## Functions

```yaoxiang
// Expression body
add: (a: Int, b: Int) -> Int = a + b

// Block body: the tail expression is the return value; return is used for early return
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1
    }
    n * factorial(n - 1)
}

// Lambda
double = (x) => x * 2
inc = x => x + 1

// Named arguments
result = add(a = 1, b = 2)
```

## Types

```yaoxiang
// Record types and default values
Point: Type = { x: Float, y: Float }
User: Type = { name: String, age: Int = 0 }

p = Point(x=1.0, y=2.0)
u = User(name="Alice")

// Variant type
Color: Type = {
    red: () -> Color,
    green: () -> Color,
    blue: () -> Color,
}

c: Color = Color.red()

// Interface
Named: Type = { get_name: () -> String }
Person: Type = { name: String, Named }
Person.get_name: (self: Person) -> String = self.name

// Generic type
Pair: (T: Type, U: Type) -> Type = { first: T, second: U }
pair = Pair(Int, String)(1, "hello")
```

## Methods

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

Point.length: (self: &Point) -> Float = {
    d = self.x * self.x + self.y * self.y
    math.sqrt(d)
}

Point.shift: (self: &mut Point, dx: Float) -> Void = {
    self.x = self.x + dx
}

mut p = Point(x=3.0, y=4.0)
print(p.length())
p.shift(1.0)
print(p.x)
```

## Control Flow

```yaoxiang
score = 82
grade = if score >= 90 { "A" } else if score >= 60 { "B" } else { "C" }

for i in 0..5 {
    print(i)
}

mut n = 0
while n < 3 {
    print(n)
    n = n + 1
}

use std.result
r: Result(Int, String) = Result(Int, String).ok(1)

text = match r {
    ok(value) -> f"成功：{value}",
    err(error) -> f"失败：{error}",
}
```

## Data Structures

```yaoxiang
use std.list

nums = [1, 2, 3, 4, 5]
first = nums[0]

evens = [x for x in nums if x % 2 == 0]
doubled = [x * 2 for x in nums]

scores = {"Alice": 90, "Bob": 85}
alice = scores["Alice"]

mut updated = list.push(nums, 6)
```

## Pattern Matching

```yaoxiang
Direction: Type = {
    north: () -> Direction,
    south: () -> Direction,
    east: () -> Direction,
    west: () -> Direction,
}

opposite: (d: Direction) -> Direction = match d {
    north() -> Direction.south(),
    south() -> Direction.north(),
    east() -> Direction.west(),
    west() -> Direction.east(),
}

// Records, tuples, and guards
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

area: (r: Rect) -> Float = match r {
    Rect { width, height, .. } -> width * height,
}

classify: (p: (Int, String)) -> String = match p {
    (0, _) -> "零",
    (n, label) if n > 0 -> label,
    _ -> "其他",
}
```

## Modules

```yaoxiang
// Import the entire module and access it through the module name
use std.io

// Import specific items
use std.math.{sqrt, sin, cos}

// Item alias
use std.io.{print as say}

// Module alias
use std.string as str

io.println("hello")
say("aliased")
```

All top-level bindings are visible to importers by default.

## Ownership

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

// Move: assignment transfers ownership
p1 = Point(x=1.0, y=2.0)
p2 = p1

// Borrowing: the function signature declares &T or &mut T
distance: (a: &Point, b: &Point) -> Float = {
    math.sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y))
}

// Shared: reference counting
data = [1, 2, 3]
shared = ref data
```

When calling a function, the compiler automatically creates borrow tokens based on the parameter
types.

## Concurrency

```yaoxiang
twice: (x: Int) -> Int = x * 2

result = spawn {
    a = twice(20)
    b = twice(22)
    a + b
}

print(result)    // 84
```

The direct child statements in a `spawn` block execute in parallel. The block's tail expression
provides the result, and the entire block waits for all tasks to finish.

## F-strings

```yaoxiang
name = "YaoXiang"
pi = 3.14159

print(f"Hello {name}")
print(f"Sum: {10 + 20}")
print(f"Pi: {pi:.2f}")
```

## Next Steps

- [Installation and Usage](../guide/installation.md)
- [Module System](modules.md)
- [Package Management](packaging.md)
- [Language Specification](../reference/language-spec/index.md)
