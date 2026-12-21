---
title: 'std.io'
description: 'Standard output, standard input, and formatting'
---

# std.io

The input/output module. Provides standard output and standard input reading. For whole-file I/O and
directory and path operations, see [`std.fs`](fs); for handle-level incremental I/O, see
[`std.os`](os).

```yaoxiang
use std.io
```

## Platform Availability

`read_line` depends on OS I/O and is **not exported** on `wasm32` targets. `print` / `println` /
`format_fallback` are available on all targets.

## Function Overview

<!-- stdlib:table:io start -->

| Function          | Signature                               |
| ----------------- | --------------------------------------- |
| `print`           | `(...args) -> Void`                     |
| `println`         | `(...args) -> ()`                       |
| `read_line`       | `() -> String`                          |
| `format_fallback` | `(value, type_name: &String) -> String` |

<!-- stdlib:table:io end -->

## Functions

### print

<!-- stdlib:sig:io.print start -->

```yaoxiang
print: (...args) -> Void
```

<!-- stdlib:sig:io.print end -->

Outputs all arguments in order, **without a trailing newline**. Multiple arguments are separated by
a single space.

Arguments are formatted: `String` values are output directly; `List` / `Dict` / `Tuple` values are
expanded recursively; all other values are output as literals.

```yaoxiang

main: () -> Void = {
    print("hello")
    print(" ")
    print("world")
    println("")
}
```

### println

<!-- stdlib:sig:io.println start -->

```yaoxiang
println: (...args) -> ()
```

<!-- stdlib:sig:io.println end -->

Same as [`print`](#print), but appends a newline at the end of the output.

When called without arguments, `println()` outputs a blank line:

```yaoxiang
main: () -> Void = {
    println("Hello, YaoXiang!")
}
```

### read_line

<!-- stdlib:sig:io.read_line start -->

```yaoxiang
read_line: () -> String
```

<!-- stdlib:sig:io.read_line end -->

Reads a line from standard input.

Returns: the entire line read, **with the trailing newline removed** (`\n` or `\r\n`). Error: throws
`E6007` if the read fails.

> Interactive examples cannot be run automatically in the documentation; the following is for
> reference only.

```yaoxiang
use std.io

main: () -> Void = {
    println("请输入你的名字：")
    name = io.read_line()
    println("你好，" + name)
}
```

### format_fallback

<!-- stdlib:sig:io.format_fallback start -->

```yaoxiang
format_fallback: (value, type_name: &String) -> String
```

<!-- stdlib:sig:io.format_fallback end -->

Formats a value according to its type name, producing a type-prefixed representation such as
`int(42)` / `array([1, 2, 3])`. Structs are output by **field values** (`Point(1, 2)`), not heap
addresses—the address differs on every run, and printing it would make the program's output
non-reproducible.

This is an internal helper invoked as a callback by the runtime's generic formatting path; ordinary
code should use [`std.convert.to_string`](convert#to_string) directly.

- `value` — any value
- `type_name` — type name string

Returns: a string representation with a type prefix.

```yaoxiang
use std.assert
use std.io
use std.string

main: () -> Void = {
    s = io.format_fallback(42, "int")
    assert(string.contains(s, "42"))
}
```

## Related

- [`std.fs`](fs) — File, directory, and path operations
- [`std.os`](os) — File handles and environment variables
- [`std.convert`](convert) — Value-to-string conversion
