---
title: 'Type System'
description: 'Define record, variant, interface, and generic types'
---

# Type System

YaoXiang uses the same declaration syntax to define variables, functions, and types:

```text
name: type = value
```

```yaoxiang
x: Int = 42
add: (a: Int, b: Int) -> Int = a + b
Point: Type = { x: Float, y: Float }
```

## Record Types

Records consist of field names and field types:

```yaoxiang
Point: Type = { x: Float, y: Float }

p = Point(x=3.0, y=4.0)

print(p.x)    // 3.0
print(p.y)    // 4.0
```

Fields can have default values, which may be omitted when constructing a record:

```yaoxiang
User: Type = {
    name: String,
    age: Int = 0,
    active: Bool = true,
}

alice = User(name="Alice", age=25)
bob = User(name="Bob")

print(bob.age)       // 0
print(bob.active)    // true
```

## Methods

Define a method with `Type.method`, writing `self` as the first parameter:

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

Point.length: (self: Point) -> Float = {
    d = self.x * self.x + self.y * self.y
    math.sqrt(d)
}

p = Point(x=3.0, y=4.0)
print(p.length())    // 5.0
```

The call site is written as `p.length()`. Method definitions and regular functions follow the same
rules for parameters and return types.

## Variant Types

A variant type lists a set of constructors. Each variant can carry data:

```yaoxiang
Color: Type = {
    red: () -> Color,
    green: () -> Color,
    blue: () -> Color,
}

Shape: Type = {
    circle: (Float) -> Shape,
    rect: (Float, Float) -> Shape,
}
```

Constructing and matching values:

```yaoxiang
Shape: Type = {
    circle: (Float) -> Shape,
    rect: (Float, Float) -> Shape,
}

area: (s: Shape) -> Float = match s {
    circle(r) -> 3.14159 * r * r,
    rect(w, h) -> w * h,
}

s = Shape.circle(2.0)
print(area(s))
```

## Interfaces

An interface is a record type composed of function fields. A type implements an interface by writing
the interface name in its definition body:

```yaoxiang
Named: Type = {
    get_name: () -> String,
}

User: Type = {
    name: String,
    Named,
}

User.get_name: (self: User) -> String = self.name

u = User(name="Alice")
print(u.get_name())    // Alice
```

## Generics

Generic types declare type parameters after their name:

```yaoxiang
Pair: (T: Type, U: Type) -> Type = {
    first: T,
    second: U,
}

p = Pair(Int, String)(1, "hello")

print(p.first)     // 1
print(p.second)    // hello
```

`Option(T)`, `Result(T, E)`, and `Vec(T)` in the standard library are all generic types:

```yaoxiang
use std.result

r: Result(Int, String) = Result(Int, String).ok(42)
```

## Summary

| Concept   | Syntax                                       | Purpose                     |
| --------- | -------------------------------------------- | --------------------------- |
| Record    | `Point: Type = { x: Float, y: Float }`       | Organize related data       |
| Method    | `Point.length: (self: Point) -> Float = ...` | Add behavior to a type      |
| Variant   | `Color: Type = { red: () -> Color, ... }`    | Choose among several shapes |
| Interface | `Named: Type = { get_name: () -> String }`   | Constrain a set of methods  |
| Generic   | `Pair: (T: Type, U: Type) -> Type = { ... }` | Parameterize a type         |

Continue learning about [ownership](../ownership/index.md).
