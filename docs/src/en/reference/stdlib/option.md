---
title: 'std.option'
description: 'Option optional values and sum types'
---

# std.option

`Option(T)`—an optional value type that is “either present (`some`) or absent (`none`)”. It is the
**record-style sum type** exported by this module (RFC-010), using the same mechanism as
user-defined sum types: variant construction, match variant destructuring, and exhaustiveness
checking. Use `use std.option` before using it.

```yaoxiang
use std.option
```

> **This page is hand-written.** This module is implemented in pure YaoXiang source
> (`src/std/option.yx`) and is not within the generation scope of `StdModule::exports()`, so it does
> not have `<!-- stdlib:... -->` generated-section markers. The signatures below are copied verbatim
> from the export declarations in that file.

## Exports

| Export   | Signature           | Description                                |
| -------- | ------------------- | ------------------------------------------ |
| `Option` | `(T: Type) -> Type` | Sum type with the `some` / `none` variants |

The module **exports only one binding, `Option`**. The four methods of `Try` are declared in the
type body (see below) and are **not module-level exports**—`option.is_failure(...)` reports
`E1042 field 'is_failure' not found in struct 'option'`. They are accessed using **method call**
syntax: `o.is_failure()`.

## Type body

```
Option: (T: Type) -> Type = {
    some: (T) -> Option(T),
    none: () -> Option(T),
    Try(Option(T), T, Void),
}
```

- `some` — a present variant carrying one `T`
- `none` — an absent variant carrying no payload
- `Try(Option(T), T, Void)` — the residual type is `Void` on failure (corresponding to the `NoneT`
  semantics of Rust’s experimental `Try`)

Variant constructors **must be type-qualified** in expression positions: `Option(Int).some(5)`,
`Option(Int).none()`. The bare name `some(5)` is not a constructor invocation (see
[Syntax Specification §1.4.2](../language-spec/syntax.md)).

## Methods

Methods defined in the type body (`src/std/option.yx`):

| Method                  | Signature                             | On `some`                     | On `none`                     |
| ----------------------- | ------------------------------------- | ----------------------------- | ----------------------------- |
| `is_failure()`          | `(self: &Option(T)) -> Bool`          | `false`                       | `true`                        |
| `success()`             | `(self: &Option(T)) -> T`             | Returns the payload           | `E6005` (dead end)            |
| `residual()`            | `(self: &Option(T)) -> Void`          | `E6005` (dead end)            | Returns `void`                |
| `from_error(v: Void)`   | `(v: Void) -> Option(T)`              | See [Known gaps](#known-gaps) | See [Known gaps](#known-gaps) |
| `is_some()`             | `(self: &Option(T)) -> Bool`          | `true`                        | `false`                       |
| `is_none()`             | `(self: &Option(T)) -> Bool`          | `false`                       | `true`                        |
| `unwrap()`              | `(self: &Option(T)) -> T`             | Returns the payload           | `E6005` (dead end)            |
| `unwrap_or(default: T)` | `(self: &Option(T), default: T) -> T` | Returns the payload           | Returns `default`             |

The `none` branch of `success()`, the `some` branch of `residual()`, and the `none` branch of
`unwrap()` all explicitly use `assert(false)` in the type body. `Never <: T` makes these branches
valid at the type level while terminating at runtime with `E6005`.

```yaoxiang
use std.option

main: () -> Void = {
    s = Option(Int).some(7)
    println(s.is_failure())   // false
    println(s.success())      // 7
    // s.residual() diverges: the some arm is a dead end (E6005) and cannot be called

    n = Option(Int).none()
    println(n.is_failure())   // true
    println(n.residual())     // void
    // n.success() likewise diverges: the none arm is a dead end (E6005)
}
```

## match variant destructuring

Destructuring `Option` requires the variant set to be in scope, so first use `use std.option` (see
[Syntax Specification §2.8](../language-spec/syntax.md)). Exhaustiveness checking covers the full
variant set—both the `some` and `none` arms must be written, unless exempted by a `_` fallback arm.

```yaoxiang
use std.option

name_of: (Int) -> Option(Int) = (x) => {
    if x > 0 {
        return Option(Int).some(x)
    }
    return Option(Int).none()
}

main: () -> Void = {
    for x in [1, -1] {
        v = name_of(x)
        match v {
            some(n) -> println(n),
            none() -> println("no value"),
        }
    }
}
```

## Known gaps

The following three items are “declared but currently unusable”, and each was confirmed through
actual testing with `yaoxiang-rs run`:

1. **`?` propagation does not apply to `Option`.** The type body instantiates
   `Try(Option(T), T, Void)`, but the type checker recognizes only `Result`: `o?` reports
   `E1081 ? is only allowed in functions returning a type that implements Try`. `?` works normally
   with `Result`, which can be used for comparison.
2. **`from_error` cannot be called.** When written as the method `o.from_error()`, it compiles but
   reports `E6006 Function not found: from_error` at runtime; when written as
   `Option(T).from_error(...)`, it reports `E1042` at compile time. It is the internal bridge for
   `?` propagation, so with `?` unavailable, this bridge has no call site.
3. **There is no `map`.** Use `match` variant destructuring to transform the payload value.

## Related

- [`std.result`](result) — `Result(T, E)`; `?` propagation currently works **only** with it
- [`std.assert`](assert) — the source of `assert(false)` in dead-end branches
- [Syntax Specification §2.8](../language-spec/syntax.md) — variant destructuring and exhaustiveness
  checking
