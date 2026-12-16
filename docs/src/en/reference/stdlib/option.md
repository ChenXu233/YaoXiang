---
title: 'std.option'
description: 'Optional values and sum types'
---

# std.option

`Option(T)`—an optional value type that is either “a value (`some`) or no value (`none`)”. It is the
**record-style sum type** (RFC-010) exported by this module, using the same mechanism as
user-defined sum types: variant construction, match-based variant destructuring, and exhaustiveness
checking. Use `use std.option` before using it.

```yaoxiang
use std.option
```

> **This page is handwritten.** This module is implemented in pure YaoXiang source code
> (`src/std/option.yx`) and is outside the generation scope of `StdModule::exports()`, so it has no
> `<!-- stdlib:... -->` generated-section marker. The signatures in the table below are copied
> verbatim from the export declarations in that file.

## Exports

| Export   | Signature           | Description                                |
| -------- | ------------------- | ------------------------------------------ |
| `Option` | `(T: Type) -> Type` | Sum type with the `some` / `none` variants |

The module **exports only the single binding `Option`**. The four methods of `Try` are declared in
the type body (see below), **not as module-level exports**—`option.is_failure(...)` reports
`E1042 field 'is_failure' not found in struct 'option'`. They are accessed using **method call**
syntax `o.is_failure()`.

## Type Body

```
Option: (T: Type) -> Type = {
    some: (T) -> Option(T),
    none: () -> Option(T),
    Try(Option(T), T, Void),
}
```

- `some` — the value variant carrying a `T`
- `none` — the no-value variant carrying no payload
- `Try(Option(T), T, Void)` — on failure, the residual type is `Void` (corresponding to the `NoneT`
  semantics of Rust's `Try` experiment)

Variant construction in expression position **must be type-qualified**: `Option(Int).some(5)`,
`Option(Int).none()`; the bare name `some(5)` is not a constructor call (see
[Syntax Specification §1.4.2](../language-spec/syntax.md)).

## Methods

The methods defined in the type body (`src/std/option.yx`):

| Method                  | Signature                             | On `some`                     | On `none`                     |
| ----------------------- | ------------------------------------- | ----------------------------- | ----------------------------- |
| `is_failure()`          | `(self: &Option(T)) -> Bool`          | `false`                       | `true`                        |
| `success()`             | `(self: &Option(T)) -> T`             | Returns the payload           | `E6005` (dead end)            |
| `residual()`            | `(self: &Option(T)) -> Void`          | `E6005` (dead end)            | Returns `void`                |
| `from_error(v: Void)`   | `(v: Void) -> Option(T)`              | See [Known Gaps](#known-gaps) | See [Known Gaps](#known-gaps) |
| `is_some()`             | `(self: &Option(T)) -> Bool`          | `true`                        | `false`                       |
| `is_none()`             | `(self: &Option(T)) -> Bool`          | `false`                       | `true`                        |
| `unwrap()`              | `(self: &Option(T)) -> T`             | Returns the payload           | `E6005` (dead end)            |
| `unwrap_or(default: T)` | `(self: &Option(T), default: T) -> T` | Returns the payload           | Returns `default`             |

The `none` branch of `success()`, the `some` branch of `residual()`, and the `none` branch of
`unwrap()` all explicitly contain `assert(false)` in the type body. `Never <: T` makes these
branches valid at the type level while terminating at runtime with `E6005`.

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

## Match-Based Variant Destructuring

Destructuring an `Option` requires the variant set to be in scope, so first `use std.option` (see
[Syntax Specification §2.8](../language-spec/syntax.md)). Exhaustiveness checking examines the
entire variant set—both the `some` and `none` arms must be written, while the catch-all arm `_` can
be used to bypass this requirement.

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

## Known Gaps

The following three items are “declared but currently not runnable”; each was verified individually
with `yaoxiang-rs run`:

1. **`?` propagation does not apply to `Option`.** The type body instantiates
   `Try(Option(T), T, Void)`, but the type checker only accepts `Result`: `o?` reports
   `E1081 ? is only allowed in functions returning a type that implements Try`. `?` propagation
   works correctly on `Result`, which can serve as a comparison.
2. **`from_error` cannot be called.** Written as the method `o.from_error()`, it compiles but
   reports `E6006 Function not found: from_error` at runtime; written as
   `Option(T).from_error(...)`, it reports `E1042` at compile time. It is the internal bridge for
   `?` propagation; because `?` is unavailable, this bridge has no call site.
3. **There is no `map`.** To transform the payload value, use match-based variant destructuring.

## Related

- [`std.result`](result) — `Result(T, E)`; `?` propagation is currently available **only** on it
- [`std.assert`](assert) — the source of `assert(false)` in dead-end branches
- [Syntax Specification §2.8](../language-spec/syntax.md) — variant destructuring and exhaustiveness
  checking
