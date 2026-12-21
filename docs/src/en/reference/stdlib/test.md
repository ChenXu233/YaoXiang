---
title: 'std.test'
description: 'Test assertion library (value semantics)'
---

# std.test

Test assertion library. YaoXiang's test library is written in YaoXiang itself—the first dogfooding
module (RFC-036 §3).

**Value-semantics contract**: An assertion failure is expressed as `Err(diagnostic message)` and
**does not abort the process**. Every assertion function returns `Result(Void, String)`, so multiple
assertions can run consecutively in a single program, with the caller deciding success or failure.
Process-level abort semantics remain in [`std.assert`](assert) (the runtime guard) and do not enter
the test assertion path.

```yaoxiang
use std.test
```

> **This page is hand-written**. This module is implemented entirely in YaoXiang source code
> (`src/std/test.yx`) and is not within the generation scope of `StdModule::exports()`, so it has no
> `<!-- stdlib:... -->` generated-section marker. The signatures in the table below are copied
> verbatim from the top-level binding declarations in that file.

## Exports

| Export             | Signature                                                              | Description                                   |
| ------------------ | ---------------------------------------------------------------------- | --------------------------------------------- |
| `assert_eq`        | `(a: Any, b: Any) -> Result(Void, String)`                             | Equality assertion                            |
| `assert_ne`        | `(a: Any, b: Any) -> Result(Void, String)`                             | Inequality assertion                          |
| `assert_true`      | `(cond: Bool) -> Result(Void, String)`                                 | True assertion                                |
| `assert_false`     | `(cond: Bool) -> Result(Void, String)`                                 | False assertion                               |
| `assert_not`       | `(cond: Bool) -> Result(Void, String)`                                 | Shares its implementation with `assert_false` |
| `assert_err`       | `(T: Type, E: Type)(r: Result(T, E)) -> Result(Void, String)`          | `Result` is `Err`                             |
| `assert_err_code`  | `(T: Type)(r: Result(T, Error), want: String) -> Result(Void, String)` | Error-code equality assertion                 |
| `assert_approx_eq` | `(a: Float, b: Float, eps: Float) -> Result(Void, String)`             | Floating-point approximate equality assertion |
| `suite`            | `(tests: Vec((String, () -> Result(Void, String)))) -> Void`           | Run individually and aggregate results        |

## Assertion Functions

The first five have the same shape: `Ok(void)` indicates a pass, `Err(message)` indicates a failure,
and execution is **not interrupted**.

| Function       | Failure message                      |
| -------------- | ------------------------------------ |
| `assert_eq`    | `Expected {b}, got {a}`              |
| `assert_ne`    | `Expected not equal to {b}, got {a}` |
| `assert_true`  | `Expected true, got {cond}`          |
| `assert_false` | `Expected false, got {cond}`         |
| `assert_not`   | Same as `assert_false`               |

`assert_not` and `assert_false` currently use the same implementation—the unary form `!assert` will
only be switched to after the `not` syntax is available (RFC-036 §8.1).

```yaoxiang
use std.assert
use std.result
use std.test

main: () -> Void = {
    assert(result.is_ok(test.assert_eq(1, 1)))
    assert(result.is_err(test.assert_eq(1, 2)))
    assert(result.unwrap_err(test.assert_eq(1, 2)) == "Expected 2, got 1")

    assert(result.is_ok(test.assert_ne(1, 2)))
    assert(result.is_err(test.assert_ne(1, 1)))

    assert(result.is_ok(test.assert_true(true)))
    assert(result.is_err(test.assert_true(false)))
    assert(result.is_ok(test.assert_false(false)))
    assert(result.is_ok(test.assert_not(false)))

    // Failure does not interrupt execution: the following lines still run as usual
    _ = test.assert_eq(1, 2)
    println("still running")
}
```

The argument types of `assert_eq` / `assert_ne` are `Any`—comparison is performed at the value level
using `==`, and the element types must support equality comparison (primitive types support it
natively).

## assert_err

Determines whether a `Result` is the `Err` variant. `T` / `E` are inferred from the arguments at the
call site and do not need to be specified explicitly.

```yaoxiang
use std.assert
use std.result
use std.string
use std.test

main: () -> Void = {
    // Parse failure → Err
    assert(result.is_ok(test.assert_err(string.parse_int("abc"))))

    // Parse success → Ok, assertion failure
    assert(result.is_err(test.assert_err(string.parse_int("12"))))
}
```

## assert_err_code

Further asserts that the **error code** carried by `Err` equals the expected value. `E` is fixed to
`Error`—the code exists only on the standard library's `Error` payload (the two fields `code` /
`message`; see [`std.result`](result)).

The failure message is `Expected code {want}, got {c}`.

```yaoxiang
use std.assert
use std.result
use std.string
use std.test

main: () -> Void = {
    // The failure code for string.parse_int is E6010
    assert(result.is_ok(test.assert_err_code(string.parse_int("abc"), "E6010")))

    r = test.assert_err_code(string.parse_int("abc"), "E9999")
    assert(result.is_err(r))
    assert(result.unwrap_err(r) == "Expected code E9999, got E6010")
}
```

## assert_approx_eq

Determines approximate floating-point equality using `|a - b| <= eps`.

- `eps` — **must be explicitly supplied by the caller**; the tolerance is part of the test contract,
  and there is no hidden default value
- `eps < 0` — always `Err` (a contract that can never pass should not go unnoticed until an
  assertion fails)
- `NaN` — always `Err` (`NaN` minus any value is `NaN`, so the comparison is always false)

The failure message is `Expected {b} (±{eps}), got {a} (diff {d})`.

```yaoxiang
use std.assert
use std.result
use std.test

main: () -> Void = {
    assert(result.is_ok(test.assert_approx_eq(1.0, 1.05, 0.1)))
    assert(result.is_err(test.assert_approx_eq(1.0, 1.5, 0.1)))
    assert(result.is_err(test.assert_approx_eq(1.0, 1.0, -1.0)))
}
```

## suite

Calls each test function in turn and collects the per-test verdict (RFC-036 §7 value-based model).

```
suite: (tests: Vec((String, () -> Result(Void, String)))) -> Void
```

- `tests` — a list of `(name, test function)` pairs; test functions take **no arguments** and return
  `Result(Void, String)`

Behavior:

- **All Ok: silent**, with file exit code `0`
- If any is `Err`: aggregate the failure details (name + diagnostic), then abort; the file exit code
  is nonzero—here, abort is a **runtime guard in the test binary** (via
  `assert.assert(failed == 0, …)`), not part of the assertion path
- After one test fails, the remaining tests **continue to run as usual**

> Top-level test function names cannot yet be referenced as values (an IR-layer limitation), so use
> a closure when adding them to the list: `("name", () => test_fn())`.

```yaoxiang
use std.test

t_add: () -> Result(Void, String) = () => test.assert_eq(1 + 1, 2)

main: () -> Void = {
    test.suite([
        ("add", () => t_add()),
        ("truth", () => test.assert_true(true)),
    ])
    println("all passed")
}
```

If a suite contains a failing item, it reports `E6005` with a message such as:

```
1 of 1 test(s) failed
  [FAIL] bad: Expected 2, got 1
```

—**failure example, for illustrating behavior only** (deliberately not using a `yaoxiang` fence
because the example gate only runs executable blocks):

```
test.suite([("bad", () => test.assert_eq(1, 2))])
// → E6005: assertion failed: 1 of 1 test(s) failed
//              [FAIL] bad: Expected 2, got 1
```

## Related

- [`std.assert`](assert) — process-level runtime guard (`E6005`), complementary to this module's
  value semantics
- [`std.result`](result) — a family of `Result` unwrapping utilities
- [Error Code Reference](../error-code/) — error codes carried by `Err`, such as `E6010` / `E6011`
