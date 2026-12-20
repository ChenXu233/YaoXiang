---
title: 'Quick Start'
description: 'Install YaoXiang, run your first program, and learn the core syntax'
---

# Quick Start

## Installation

Download the installer for your platform from
[GitHub Releases](https://github.com/ChenXu233/YaoXiang/releases), or run the installation script.
For the complete steps, see the [Installation Guide](../guide/installation.md).

After installation, check the version:

```sh
yx --version
```

## Your First Program

Create hello.yx:

```yaoxiang
use std.io

io.println("Hello, YaoXiang!")
```

Run it:

```sh
yx run hello.yx
```

Output:

```text
Hello, YaoXiang!
```

Single files without a yaoxiang.toml are executed as scripts, with top-level statements running in
order. Project programs use `main` as the entry point:

```yaoxiang
use std.io

main: () -> Void = {
    io.println("Hello, YaoXiang!")
}
```

## Variables

Declare a binding with `name = value`; when a type must be specified, use `name: Type = value`.
Bindings are read-only by default; use `mut` to declare a binding that can be reassigned:

```yaoxiang
x = 42
name = "YaoXiang"
ratio: Float = 0.5

mut count = 0
count = count + 1
```

## Functions

A function is a typed binding. A single-expression function directly provides the return value; a
block function uses its tail expression as the return value, while `return` is used for an early
return:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1
    }
    n * factorial(n - 1)
}
```

## Types

Record types, enum types, interface types, and generics all use the unified `name: Type = ...`
syntax:

```yaoxiang
Point: Type = { x: Float, y: Float }

p = Point(x=3.0, y=4.0)
print(p.x)
```

## Control Flow

`if`, `match`, and blocks are expressions and can directly produce a value:

```yaoxiang
score = 82
grade = if score >= 60 { "及格" } else { "继续加油" }

for i in 0..3 {
    print(i)
}
```

## Lists and Dictionaries

```yaoxiang
use std.list

numbers = [1, 2, 3, 4]
print(list.len(numbers))

scores = {"Alice": 90, "Bob": 85}
print(scores["Alice"])
```

## Pattern Matching

`match` branches according to the shape of the value and checks whether all cases are covered:

```yaoxiang
use std.result

r: Result(Int, String) = Result(Int, String).ok(42)

message = match r {
    ok(value) -> f"成功：{value}",
    err(error) -> f"失败：{error}",
}
print(message)
```

## Concurrency

The expressions in a `spawn` block are evaluated in parallel, and the entire block waits for all
results:

```yaoxiang
twice: (x: Int) -> Int = x * 2

result = spawn {
    a = twice(20)
    b = twice(22)
    a + b
}
print(result)    // 84
```

## Modules

Use `use` to import a standard library module, then access its bindings through the module name:

```yaoxiang
use std.io
use std.string

io.println(string.upper("yaoxiang"))
```

See the [Module System Guide](../guide/modules.md) for module paths, aliases, and directory
conventions.

## Next Steps

- [Variables and Declarations](basics/variables/index.md)
- [Functions](basics/functions/index.md)
- [Language Specification](../reference/language-spec/index.md)
- [Syntax Quick Reference](../guide/language-overview.md)
