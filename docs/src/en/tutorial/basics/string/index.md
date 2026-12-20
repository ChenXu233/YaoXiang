---
title: 'Strings and f-strings'
description:
  'Interpolate expressions with f-strings and control how numbers and strings are displayed'
---

# Strings and f-strings

String literals are written with double quotes. With the `f` prefix, expressions inside braces are
evaluated when the string is constructed:

```yaoxiang
name = "Alice"
age = 25

greeting = f"Hello {name}, you are {age} years old"
print(greeting)
```

You can write any expression inside `{}`:

```yaoxiang
x = 10
y = 20

print(f"Sum: {x + y}")
print(f"Product: {x * y}")
print(f"Is positive? {x > 0}")
```

## Format specifiers

Write `:` and a format specifier after an expression to control the output format:

```yaoxiang
pi = 3.14159265
name = "hello"

print(f"Pi: {pi:.2f}")    // 3.14
print(f"{255:x}")         // ff
print(f"{1000:e}")        // 1.000000e+03
print(f"{name:s}")        // hello
```

Common format specifiers:

| Specifier | Meaning                     | Example            | Output         |
| --------- | --------------------------- | ------------------ | -------------- |
| `:.2f`    | Float with 2 decimal places | `f"{3.14159:.2f}"` | `3.14`         |
| `:d`      | Decimal integer             | `f"{42:d}"`        | `42`           |
| `:x`      | Hexadecimal integer         | `f"{255:x}"`       | `ff`           |
| `:e`      | Scientific notation         | `f"{1000:e}"`      | `1.000000e+03` |
| `:s`      | String                      | `f"{name:s}"`      | `hello`        |

## Escaping braces

To output a literal `{` or `}`, double the corresponding brace:

```yaoxiang
print(f"{{literal braces}}")     // {literal braces}
print(f"Set: {{1, 2, 3}}")       // Set: {1, 2, 3}

name = "YaoXiang"
print(f"{{name}} is {name}")     // {name} is YaoXiang
```

## Multiline f-strings

Triple-quoted `f"""..."""` supports text spanning multiple lines, with line breaks preserved in the
string:

```yaoxiang
name = "Alice"
age = 25

info = f"""Name: {name}
Age: {age}"""

print(info)
```

## Calling methods and standard library functions

You can call methods inside an interpolated expression. For example, `name.len()` returns the string
length, and `std.string` provides a set of string functions:

```yaoxiang
use std.string

name = "alice"

print(f"Upper: {string.upper(name)}")
print(f"Length: {name.len()}")
```

See [std.string](../../../reference/stdlib/string.md) for a more complete list of string functions.

## Summary

| Key point           | Syntax                     |
| ------------------- | -------------------------- |
| Basic interpolation | `f"text {var}"`            |
| Expressions         | `f"result: {x + y}"`       |
| Formatting          | `f"value: {pi:.2f}"`       |
| Literal braces      | `f"{{not interpolation}}"` |
| Multiline           | `f"""..."""`               |

Next, learn about [functions](../functions/index.md).
