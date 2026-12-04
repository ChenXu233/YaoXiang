---
title: 'std.convert'
description: 'Conversion from any value to String'
---

# std.convert

The type conversion module currently provides conversion of values to `String`.

```yaoxiang
use std.convert
```

## Conversion rules

`to_string` formats a value according to its runtime representation:

| Type     | Output form                           | Example                             |
| -------- | ------------------------------------- | ----------------------------------- |
| `Void`   | `void`                                | `void`                              |
| `Bool`   | `true` / `false`                      | `true`                              |
| `Int`    | Decimal                               | `42`                                |
| `Float`  | See below                             | `3.14` / `2.0`                      |
| `Char`   | The character itself                  | `a`                                 |
| `String` | Original content (**without quotes**) | `hello`                             |
| `List`   | `[element, ...]`                      | `[1, 2, 3]`                         |
| `Dict`   | `{k: v, ...}`                         | `{a: 1}`                            |
| `Tuple`  | `(element, ...)`                      | `(1, hello)`                        |
| `Array`  | `[element, ...]`                      | `[1, 2]`                            |
| `Range`  | `start..end`                          | `1..5` (omitted when the step is 1) |
| `Bytes`  | `bytes[length]`                       | `bytes[3]`                          |

An integral `Float` is rendered with one decimal place (`2.0` rather than `2`), making it easy to
distinguish `Int` from `Float`.

## Function overview

<!-- stdlib:table:convert start -->

| Function           | Signature           |
| ------------------ | ------------------- |
| `to_string`        | `(value) -> String` |
| `int.to_string`    | `(self) -> String`  |
| `float.to_string`  | `(self) -> String`  |
| `bool.to_string`   | `(self) -> String`  |
| `char.to_string`   | `(self) -> String`  |
| `string.to_string` | `(self) -> String`  |
| `list.to_string`   | `(self) -> String`  |
| `dict.to_string`   | `(self) -> String`  |
| `tuple.to_string`  | `(self) -> String`  |
| `set.to_string`    | `(self) -> String`  |
| `range.to_string`  | `(self) -> String`  |

<!-- stdlib:table:convert end -->## Functions

### to_string

<!-- stdlib:sig:convert.to_string start -->

```yaoxiang
to_string: (value) -> String
```

<!-- stdlib:sig:convert.to_string end -->

Converts any value to its string representation.

- `value` — a value of any type

Returns: the formatted string. If the argument is omitted, it returns `"()"`.

```yaoxiang
use std.assert
use std.convert

main: () -> Void = {
    assert(convert.to_string(42) == "42")
    assert(convert.to_string(true) == "true")
    assert(convert.to_string(false) == "false")
}
```

Strings themselves are not quoted:

```yaoxiang
use std.assert
use std.convert

main: () -> Void = {
    assert(convert.to_string("hi") == "hi")
}
```

Composite types are expanded recursively (the format is not asserted to avoid brittleness):

```yaoxiang
use std.assert
use std.convert
use std.string

main: () -> Void = {
    s_list = convert.to_string([1, 2, 3])
    assert(string.len(s_list) > 0)

    s_dict = convert.to_string({})
    assert(string.len(s_dict) > 0)
}
```

### Type-method form

In addition to the generic `convert.to_string`, the module exports the following same-named,
type-bound functions, whose behavior is exactly the same:

| Export name        | Signature          |
| ------------------ | ------------------ |
| `int.to_string`    | `(self) -> String` |
| `float.to_string`  | `(self) -> String` |
| `bool.to_string`   | `(self) -> String` |
| `char.to_string`   | `(self) -> String` |
| `string.to_string` | `(self) -> String` |
| `list.to_string`   | `(self) -> String` |
| `dict.to_string`   | `(self) -> String` |
| `tuple.to_string`  | `(self) -> String` |
| `set.to_string`    | `(self) -> String` |
| `range.to_string`  | `(self) -> String` |

These bindings are used for runtime `Stringable` dispatch. In ordinary code, use
[`convert.to_string`](#to-string) directly.

> The `Set` type has been removed at the language level; `set.to_string` is retained as a
> compatibility placeholder.

## Related

- [`std.io`](io) — internal formatting for `print` / `println` follows the same rules
- [`std.string`](string) — string operations
