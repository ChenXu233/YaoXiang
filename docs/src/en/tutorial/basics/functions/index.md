---
title: 'Function Definitions and Calls'
description:
  'Define functions with a unified binding syntax and understand expression bodies, block bodies,
  and return'
---

# Function Definitions and Calls

A function is a binding whose type is a function type:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b
```

It uses the same `name: type = value` form: the name is `add`, the type is
`(a: Int, b: Int) -> Int`, and the value is the function body.

## Expression Form

When the value is an expression, the expression's value is the return value:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b
square: (x: Int) -> Int = x * x
greet: (name: String) -> String = "你好, " + name
```

## Block Form

When the function body is a `{}` block, the last expression in the block provides the return value;
`return` is used to end the function early:

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1
    }
    n * factorial(n - 1)
}
```

`return` exits the nearest function boundary, passing through the `if`, loop, or other block
containing it.

## Calls

Pass arguments positionally:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

result = add(1, 2)       // 3
```

Arguments can also be passed by name:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

result = add(a = 3, b = 5)     // 8
result2 = add(b = 5, a = 3)    // 8
result3 = add(3, b = 5)        // 8
```

## Parameters and Types

Parameters are written in the signature with a name and type:

```yaoxiang
multiply: (a: Int, b: Int) -> Int = a * b
```

The parameter names in a Lambda header are chosen by the implementer; when parameter types can be
inferred from the signature or call context, they may be omitted:

```yaoxiang
double = (x) => x * 2

apply: (op: (Int) -> Int, value: Int) -> Int = op(value)
result = apply((x) => x + 10, 5)
```

## Functions Without Parameters and the Entry Point

```yaoxiang
hello: () -> Void = {
    print("Hello!")
}

hello()
```

In a single-file script without yaoxiang.toml, top-level statements execute in order, and `main` is
also an ordinary binding. Once a project has been created, `main` is the executable entry point:

```yaoxiang
main: () -> Void = {
    print("Hello, YaoXiang!")
}
```

## Methods

When defining a method for a type, write the method name as `Type.method` and write `self` as the
first parameter:

```yaoxiang
Point: Type = { x: Float, y: Float }

Point.show: (self: Point) -> String = {
    f"({self.x}, {self.y})"
}

p = Point(x=3.0, y=4.0)
print(p.show())    // (3.0, 4.0)
```

Use `p.show()` at the call site. For the complete rules on methods, see the
[Type System](../../advanced/type-system/index.md).

## Summary

| Form                 | Syntax                                                           |
| -------------------- | ---------------------------------------------------------------- |
| Expression body      | `add: (a: Int, b: Int) -> Int = a + b`                           |
| Block body           | The last expression is used as the value; `return` returns early |
| Positional arguments | `add(1, 2)`                                                      |
| Named arguments      | `add(a = 1, b = 2)`                                              |
| Method               | `Type.method: (self: Type, ...) -> ...`                          |

Continue learning about [Lambda](../lambda/index.md).
