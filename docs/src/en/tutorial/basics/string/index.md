---
title: 'F-string'
---

# F-string

An f-string is a **template string** in YaoXiang—you can embed variables and expressions directly in
the string, and the compiler automatically performs type conversion and concatenation.

## Basic Usage

Add the `f` prefix before a string and use `{expression}` to insert a value:

```yaoxiang
name = "Alice"
age = 25

greeting = f"Hello {name}, you are {age} years old"
print(greeting)  // Hello Alice, you are 25 years old
```

Compared with traditional concatenation, the advantages of f-strings are immediately apparent:

```yaoxiang
use std.string

name = "Alice"
age = 25

// ❌ Traditional concatenation: verbose and error-prone
// Note: String has no .concat() instance method, and Int.to_string() does not exist either—both report E1053
message = "Hello, age: " + string.format("{0}", age)

// ✅ f-string: intuitive and concise
message2 = f"Hello {name}, age: {age}"
```

## Expression Interpolation

`{}` is not limited to variables—you can put any expression inside it:

```yaoxiang
x = 10
y = 20

print(f"Sum: {x + y}")         // Sum: 30
print(f"Product: {x * y}")     // Product: 200
print(f"Is positive? {x > 0}") // Is positive? true
```

## Format Specifiers

Add `:` and a format specifier after the expression to control the output format:

```yaoxiang
pi = 3.14159265
name = "hello"

print(f"Pi: {pi}")       // Pi: 3.14159265
print(f"Pi: {pi:.2f}")   // Pi: 3.14 (2 decimal places)
print(f"{255:x}")        // ff (hexadecimal)
print(f"{1000:e}")       // 1.000000e+03 (scientific notation)
print(f"{name:s}")       // hello (string representation)
```

Common format specifiers:

| Specifier | Meaning                 | Example            | Output         |
| --------- | ----------------------- | ------------------ | -------------- |
| `:.2f`    | Float, 2 decimal places | `f"{3.14159:.2f}"` | `3.14`         |
| `:d`      | Decimal integer         | `f"{42:d}"`        | `42`           |
| `:x`      | Hexadecimal             | `f"{255:x}"`       | `ff`           |
| `:e`      | Scientific notation     | `f"{1000:e}"`      | `1.000000e+03` |
| `:s`      | String                  | `f"{name:s}"`      | `hello`        |

## Calling Methods

You can call methods inside `{}`:

```yaoxiang
use std.string

// The string length can be obtained directly via name.len()
name = "alice"

print(f"Upper: {string.upper(name)}")  // Upper: ALICE
print(f"Length: {name.len()}")         // Length: 5
```

## Escaping Braces

To output a literal `{` or `}`, **double it** (consistent with Python):

```yaoxiang
print(f"{{literal braces}}")     // {literal braces}
print(f"Set: {{1, 2, 3}}")       // Set: {1, 2, 3}
```

Mixed usage: doubling outputs a literal `{`, while a single brace indicates interpolation:

```yaoxiang
name = "YaoXiang"

print(f"{{name}} is {name}")     // {name} is YaoXiang
```

## Multiline f-strings

Triple quotes `f"""..."""` support multiline templates, and line breaks are part of the content (the
same as ordinary `"""` multiline strings):

```yaoxiang
name = "Alice"
age = 25
city = "Beijing"

info = f"""Name: {name}
Age: {age}
City: {city}"""

print(info)
// Name: Alice
// Age: 25
// City: Beijing
```

Interpolation and escaped braces work as usual in multiline templates, as do string escapes (`\n`,
etc.).

## How f-strings Work

When the compiler encounters an f-string, it converts it into string concatenation. Semantically,
this is equivalent to:

```yaoxiang
use std.string

name = "Alice"
age = 25

// What you wrote
f"Hello {name}, age: {age}"

// Equivalent hand-written form (note: there are no .concat() / .to_string() instance methods,
// and no implicit Int→String conversion)
"Hello " + string.format("{0}", name) + ", age: " + string.format("{0}", age)
```

This means f-strings are not only more concise to write, but also have runtime performance
comparable to manual concatenation—**with zero additional overhead**.

## Summary

:::: v-pre

| Key Point           | Syntax                     |
| ------------------- | -------------------------- |
| Basic interpolation | `f"text {var}"`            |
| Expression          | `f"result: {x + y}"`       |
| Formatting          | `f"value: {pi:.2f}"`       |
| Escaped braces      | `f"{{not interpolation}}"` |
| Multiline           | `f"""..."""`               |
