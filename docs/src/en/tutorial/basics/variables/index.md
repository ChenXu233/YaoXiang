---
title: 'Variables and Declarations'
description: 'Bindings, mutability, type annotations, and scope'
---

# Variables and Declarations

Variables are declared through assignment. When a type annotation is needed, write the type after
the name:

```text
name: type = value
```

```yaoxiang
x = 42
name: String = "YaoXiang"
ratio: Float = 0.5
```

Variables, functions, and types all follow the same `name: type = value` form:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

Point: Type = { x: Float, y: Float }
```

## Read-Only and Mutable

Bindings are read-only by default:

<!-- docs-example: skip -->

```yaoxiang
x = 10
x = 20    // Error: x is a read-only binding
```

When reassignment is needed, declare a mutable binding with `mut`:

```yaoxiang
mut counter = 0
counter = counter + 1
counter = 100
```

An assignment statement `x = value` first searches for an existing `x` through the scope chain: if
found, it assigns to that binding; otherwise, it creates a new binding in the current scope.
`mut x = value` always creates a new mutable declaration.

## Type Annotations

The compiler can infer a type from the initial value; writing a type annotation makes the constraint
explicit:

```yaoxiang
x = 42                 // Int
name = "YaoXiang"      // String
pi = 3.14159           // Float
is_valid = true        // Bool

count: Int = 100
greeting: String = "Hello"
```

## Primitive Types

```yaoxiang
// Integers: decimal, prefixed bases, and underscore separators
a = 42
b = 0o52
c = 0x2A
d = 0b101010
e = 1_000_000

// Floating-point numbers
pi = 3.14159
speed = 2.998e8

// Strings
text = "Hello\nWorld"
unicode = "\u{4F60}\u{597D}"

// Booleans
is_ready = true
is_done = false
```

## Scope

Every `{}` block creates a scope. Inner scopes can access bindings from outer scopes, but outer
scopes cannot see bindings from inner scopes:

```yaoxiang
outer = "外层"
{
    inner = "内层"
    print(outer)
    print(inner)
}

print(outer)
```

A name may only be declared once in the same scope. When you need a new mutable binding, choose a
name that differs from the other bindings in that scope.

```yaoxiang
x = 10
mut y = 20
y = y + x
```

Function parameters are located within the function body's own scope:

```yaoxiang
greet: (name: String) -> Void = {
    print("你好, " + name)
}
```

## Block Expressions

The value of a `{}` block is determined by its last expression:

```yaoxiang
result = {
    x = 10
    y = 20
    x + y
}
print(result)    // 30
```

## Summary

| Concept             | Syntax                         |
| ------------------- | ------------------------------ |
| Binding declaration | `x = 10`                       |
| Type annotation     | `count: Int = 100`             |
| Mutable binding     | `mut counter = 0`              |
| Scope               | `{}` blocks create a new scope |
| Block value         | The last expression            |

Continue with [Strings and f-strings](../string/index.md), or revisit
[Getting Started](../../getting-started.md).
