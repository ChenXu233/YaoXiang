---
title: 'Standard Library Overview'
description: 'Overview of YaoXiang standard library modules and usage conventions'
---

# Standard Library Reference

The YaoXiang standard library (`std`) is organized into modules. Each module is imported with `use`
and then called as `module_name.function_name(...)`. This directory contains API reference
documentation split by module.

## Module Index

<!-- stdlib:index:modules start -->

| Module                           | Export Count | Description                                                                      |
| -------------------------------- | ------------ | -------------------------------------------------------------------------------- |
| [`std.convert`](./convert)       | 11           | Conversion of arbitrary values to String                                         |
| [`std.dict`](./dict)             | 11           | Dictionary access, key-value views, and merging                                  |
| [`std.fs`](./fs)                 | 22           | File, directory, and path operations                                             |
| [`std.io`](./io)                 | 4            | Standard output, standard input, and formatting                                  |
| [`std.math`](./math)             | 18           | Integers, floating-point numbers, and trigonometry, including PI/E/TAU constants |
| [`std.string`](./string)         | 21           | String searching, splitting, formatting, and parsing                             |
| [`std.time`](./time)             | 14           | Timestamps, formatting, and date component access                                |
| [`std.result`](./result)         | 8            | Construction and unwrapping of Result and Error                                  |
| [`std.range`](./range)           | 10           | Range iteration, predicates, and lazy adapters                                   |
| [`std.assert`](./assert)         | 1            | Assertions                                                                       |
| [`std.net`](./net)               | 4            | HTTP requests and URL percent encoding/decoding                                  |
| [`std.concurrent`](./concurrent) | 3            | Sleeping, yielding the scheduler, and thread identification                      |
| [`std.os`](./os)                 | 12           | File handles, environment variables, and the working directory                   |
| [`std.weak`](./weak)             | 2            | Arc / Weak weak references                                                       |

<!-- stdlib:index:modules end -->

### Modules Implemented Purely in YaoXiang

The following modules are implemented in `.yx` source code and embedded in the binary
(`src/std/yx_sources.rs`). They are **not** native `StdModule` implementations and therefore fall
outside the generated scope of the table above (`modules_for_docs()` at `src/std/gen_docs.rs:43`
explicitly excludes them). Their pages are handwritten, and their signatures are copied verbatim
from the `.yx` source files.

| Module                 | Source              | Description                                                                             |
| ---------------------- | ------------------- | --------------------------------------------------------------------------------------- |
| [`std.list`](list)     | `src/std/list.yx`   | List insertion and deletion, slicing, higher-order functions, and the iterator protocol |
| [`std.json`](json)     | `src/std/json.yx`   | JSON parsing and serialization (RFC 8259)                                               |
| [`std.option`](option) | `src/std/option.yx` | `Option(T)` optional values and sum types                                               |
| [`std.test`](test)     | `src/std/test.yx`   | Test assertion library (value semantics, RFC-036 §3)                                    |

> `std.result` is a **dual-implementation** module: the native utility family (`src/std/result.rs`)
> and the pure-yx `Result` type (`src/std/result.yx`) are merged into a single export
> surface—`Result` variant construction uses yx, while utilities such as `is_ok` / `unwrap` / `code`
> use native. See [`std.result`](result).

## Import Conventions

Importing an entire module:

```yaoxiang
use std.list
use std.string

main: () -> Void = {
    parts = string.split("a,b,c", ",")
    println(list.len(parts))
}
```

You can also import individual names from a module, including constants:

```yaoxiang
use std.assert
use std.math.{E, PI, TAU}

main: () -> Void = {
    assert(PI > 3.14)
}
```

## Parameter Borrowing Conventions

In signatures, `&` denotes a **read-only automatic borrow** (RFC-009 §2.8): variables supplied by
the caller are not moved and remain usable after the call. This is the default form for many
read-only functions in the standard library.

```yaoxiang
use std.assert
use std.list

main: () -> Void = {
    nums = [1, 2, 3]

    // All three calls borrow nums read-only, and it remains usable afterward
    assert(list.len(nums) == 3)
    assert(list.len(nums) == 3)
    assert(list.contains(nums, 2))
}
```

Parameters without `&` are **passed by value**. Consequently, most “modifying” functions use a
**functional form that consumes the source value and returns a new value**, rather than modifying it
in place:

```yaoxiang
use std.assert
use std.list

main: () -> Void = {
    base = [1, 2]
    extended = list.push(base, 3)   // Returns a new list; base has been moved
    assert(list.len(extended) == 3)
}
```

The “Semantic Classification” section on each module page lists which functions in the module
borrow, consume, or modify in place. Pay particular attention to **value access and bounds**:
`list.get` / `list.first` / `list.last` / `list.slice` use `[]` bounds checks and report `E6003` for
out-of-range indexes or empty lists; they **do not return a sentinel value**.

## Error Model

The standard library has two forms of failure, labeled “Error” and “Returns …” in the entries for
individual functions:

| Form                    | Behavior                                                   | Typical Scenario                                                                                    |
| ----------------------- | ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Raise a runtime error   | Terminates the current execution with an `E6xxx` code      | Missing dictionary key `E6008`, out-of-bounds index `E6003`, assertion failure `E6005`              |
| Return a sentinel value | Does not interrupt execution; returns `Void` / `-1` / `""` | `list.find_index` finds no match, `string.index_of` finds no match, environment variable is missing |

`list` is a **pure YaoXiang implementation** (`src/std/list.yx`): value-access functions use `[]`
indexing directly without clamping bounds, so an out-of-range access immediately reports `E6003`
(`src/std/list.yx:77-79`). Accessing the first or last element of an empty list behaves the same way
(`src/std/list.yx:82-99`).

Common runtime error codes:

| Error Code | Meaning                                            | Trigger Example                            |
| ---------- | -------------------------------------------------- | ------------------------------------------ |
| `E6003`    | Index out of bounds                                | `list.set(l, 99, v)`                       |
| `E6005`    | Assertion failure                                  | `assert(false)`                            |
| `E6007`    | Generic runtime error                              | File does not exist, `result.unwrap` fails |
| `E6008`    | Missing key                                        | `dict.get(d, "nope")`                      |
| `E6010`    | Integer parsing failure (as an `Err` value)        | `string.parse_int("abc")`                  |
| `E6011`    | Floating-point parsing failure (as an `Err` value) | `string.parse_float("abc")`                |

See the [error code reference](../error-code/) for the complete table of error codes.

`string.parse_int` / `string.parse_float` represent a third form: they **do not throw**, but wrap
failures in a `Result` as `Err` values and return them. You can unwrap them with
[`std.result`](result) or propagate them with `?`.

```yaoxiang
use std.assert
use std.result
use std.string

main: () -> Void = {
    assert(result.is_ok(string.parse_int("42")))
    assert(result.is_err(string.parse_int("abc")))
}
```

## Iteration Protocol

Both `std.list` and `std.range` provide `iter` / `has_next` / `next`, but **the parameter forms on
the two sides are opposite**. Copying the form used on either side to the other will result in a
mismatch:

| Function   | `std.list` (`src/std/list.yx`) | `std.range` (`src/std/range.rs`) |
| ---------- | ------------------------------ | -------------------------------- |
| `has_next` | `(it: &Iter(T)) -> Bool`       | `(it: Iterator(Any)) -> Bool`    |
| `next`     | `(it: &mut Iter(T)) -> T`      | `(it: &Iterator(Any)) -> Any`    |

In other words, the `list` side **borrows** the iterator (`next` takes `&mut`, while `has_next`
takes `&`), allowing the same iterator to yield consecutive elements. On the `range` side,
`has_next` **consumes the iterator by value** (there is no `&` in its signature), so the iterator
must be recreated for every check; only `next` borrows it. For everyday traversal, use `for ... in`
directly; neither form requires special handling.

```yaoxiang
use std.assert
use std.list

main: () -> Void = {
    it = list.iter([1, 2, 3])
    assert(list.has_next(it))

    // The list side borrows: the same iterator can yield consecutive values
    assert(list.next(it) == 1)
    assert(list.next(it) == 2)
}
```

For everyday traversal, use `for ... in` directly:

```yaoxiang
use std.assert

main: () -> Void = {
    mut sum = 0
    for x in [1, 2, 3] {
        sum = sum + x
    }
    assert(sum == 6)
}
```

[`range.map`](range#map) / [`range.filter`](range#filter) return **lazy** adapters, which produce
results only after being consumed by `collect` / `reduce` / `for_each` / `for ... in`:

```yaoxiang
use std.assert
use std.list
use std.range
use std.result

main: () -> Void = {
    doubled = range.collect(range.map(result.unwrap(range.iter(1..4)), x => x * 2))
    assert(list.get(doubled, 0) == 2)
    assert(list.len(doubled) == 3)
}
```

## Platform Availability

The following depend on operating system capabilities and are **not exported** for `wasm32` targets:

| Scope                                                | Requirement  |
| ---------------------------------------------------- | ------------ |
| All of `std.os`, all of `std.net`, all of `std.weak` | File/network |
| All of `std.concurrent`                              | Threads      |
| `std.io.read_line`                                   | Standard I/O |
| All of `std.fs`                                      | File system  |
| `std.time.sleep`                                     | Thread sleep |

`std.string` / `std.dict` / `std.math` / `std.convert` / `std.result` / `std.range` / `std.assert`,
the pure-yx `std.list` / `std.json` / `std.option` / `std.test`, and `std.io.print` / `println` /
`format_fallback` are available on all targets.

## Known Gaps

The examples for the following entries have been individually verified by running them:

| Location                                                      | Original Issue                                                                                 | Current Status                                                                     |
| ------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| [`os.open`](os#open)                                          | The handle is single-use, so `open`→`write`→`close` cannot compile                             | Handles are now passed by reference ✅                                             |
| [`time.datetime_*`](time#日期分量访问)                        | Eight accessors could not be called from source code because their exported names contain `::` | Switched to flat names such as `datetime_year` ✅                                  |
| [`time.parse_time`](time#parse_time)                          | The `fmt` argument was ignored, and the return value could not be used further                 | Now parses incrementally according to `fmt` and returns `Int` ✅                   |
| [`math.clamp`](math#clamp)                                    | `min > max` caused the interpreter to panic instead of returning an error                      | Now returns `E6007` ✅                                                             |
| [`net.http_get`](net#http_get) / [`http_post`](net#http_post) | Previously a placeholder implementation that did not send requests                             | Now a real implementation (`ureq` synchronous blocking + rustls TLS, issue #56) ✅ |

Open issues:

| Location                        | Issue                                                                                                                                             | Tracking                                 |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| [`std.option`](option#已知缺口) | The type checker does not recognize the `Try(Option(T), T, Void)` instantiation; `?` reports `E1081`, and `from_error` reports `E6006` at runtime | See “Known Gaps” on that page            |
| [`list.slice`](list#slice)      | Out-of-range indexes are not clamped and directly report `E6003`                                                                                  | See the corresponding entry on that page |

## Documentation Maintenance

This directory has a hybrid **generated + handwritten** structure:

- **Generated sections** (between `<!-- stdlib:KEY start/end -->` markers): function overview tables
  and signature blocks derived from `StdModule::exports()`. Signatures are copied byte-for-byte from
  `NativeExport::signature`, so they cannot drift from the implementation.
- **Handwritten sections** (outside the markers): module overviews, borrow/move semantics, the error
  model, known gaps, and examples.

CI gates (run in CI alongside `cargo test --lib`):

| Gate              | Test                                          | Purpose                                                         |
| ----------------- | --------------------------------------------- | --------------------------------------------------------------- |
| Drift detection   | `test_stdlib_docs_match_generation`           | Generated sections must match `exports()`                       |
| Orphan detection  | `test_stdlib_docs_has_no_orphan_module_pages` | Module pages must not outnumber those produced by the generator |
| Coverage          | `test_stdlib_docs_covers_interface_modules`   | The documented module set must cover the interface view         |
| Runnable examples | `test_stdlib_docs_examples_run`               | Every ```yaoxiang example must actually run                     |

> The generator covers only native `StdModule`; pages for pure-yx modules (`list` / `json` /
> `option` / `test`) contain no generated sections. Their validity is jointly ensured by the
> runnable-example gate and orphan detection (the page names are included in the allowlist in
> `src/std/yx_sources.rs`).

After `exports()` changes, use the healing tool to rewrite the generated sections:

```bash
cargo run --example gen-stdlib-docs
```

This follows the same pattern as `gen-std-interfaces` (RFC-037 interface view) and
`tools/code-tables --fix` (RFC-013 code tables).

## Related Documentation

- [Standard Library Specification](../language-spec/stdlib.md) — Standard library design conventions
  at the language level
- [FFI Specification](../language-spec/ffi.md) — User-facing `native` extensions and C ABI bindings
- [Error Code Reference](../error-code/) — Complete table of `E6xxx` runtime error codes
