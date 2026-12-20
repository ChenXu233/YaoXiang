---
title: 'RFC-030: assert Assertion Mechanism'
status: 'Accepted'
author: '晨煦'
created: '2026-06-15'
updated: '2026-07-14'
decision:
  'assert and Assert are two sides of the same coin, with dispatch automatically routing between
  them. All 6 phases are complete (#157-#162 are closed). The std.assert module is centrally
  registered (#169 is closed), and the assert native function and the Assert/IsTrue type families
  use the same code path.'
issue: '#97'
issues_impl:
  - '#155'
  - '#157'
  - '#158'
  - '#159'
  - '#160'
  - '#161'
  - '#162'
  - '#169'
---

# RFC-030: assert Assertion Mechanism

## Summary

Introduce `assert` to YaoXiang as an assertion mechanism for testing, precondition checks, and
runtime panics. `assert` and the compile-time refinement type `Assert(C)` (see RFC-011 §4.3) are
**two sides of the same refinement primitive**—dispatch automatically selects a compile-time proof
or runtime check based on whether the predicate's free variables are available at compile time.
`assert(false, "msg")` is equivalent to `raise`, with no separate `throw`/`raise` keyword required.

## Motivation

### Why is this feature needed?

YaoXiang's current E2E tests can only simulate assertions using `if` + `io.println` + `return`:

```yaoxiang
val = some_func()
if val != 42 {
    io.println("FAIL: expected 42")
    return
}
```

This approach has three problems:

1. **Excessive boilerplate**: each assertion requires 4 lines, bloating test files
2. **Weak error messages**: strings must be concatenated manually, and source locations are missing
3. **Not composable**: assertions cannot be registered in bulk or passed as arguments to a testing
   framework

### Design Principles

`assert` is the only user-space panic mechanism in YaoXiang. `assert(false, "msg")` is equivalent to
`raise`, so no separate `throw`/`raise` keyword is needed. The `assert` function itself is the ideal
wrapper for `if raise`.

**No new keywords and no new syntax. Everything is a function call.**

## Design: native Function

Implement `assert` as a native function without introducing any new keywords.

```yaoxiang
use std.assert.assert

main: () -> Void = {
    assert(1 + 1 == 2, "math is broken")
    assert(get_name() == "YaoXiang", "name mismatch")
}
```

### Overload Signatures

`assert` has two overloads:

```
// Core signature: assert is the value-universe introduction for Assert
assert: (cond: Bool, ?msg: String | Error) -> Assert(IsTrue(cond))
//                                       ^^^^^^^^^^^^^^^^^^^^^^^^
//                                       Returns a refinement type, not ()
//
// IsTrue: Bool -> Type is the bridge from a truth value to a type:
//   IsTrue(true)  = Void   (⊤, program continues)
//   IsTrue(false) = Never  (⊥, divergence/compile error)
```

The actual behavior of `assert` is determined by dispatch:

- All free variables are known at compile time → **CompileTime**: the compiler evaluates cond; true
  → erased to `Void`, false → compile error (`Never` is uninhabited)
- Runtime free variables exist → **Runtime**: insert a check and inject a refinement fact into the
  flow-sensitive assumption set Γ

The optional message `?msg` and the Result overload (see below) are retained as runtime raise
payloads.

#### Overload 1: Conditional Assertion `(Bool, ?String | Error)`

`Bool` plus an optional message. The message may be a `String` or an `Error` value:

```yaoxiang
assert(1 + 1 == 2)                    // No message; default panic message
assert(1 + 1 == 2, "math is broken")   // String message
assert(x > 0, my_error)                // Raise the Error value directly
```

`assert(false, "msg")` is YaoXiang's equivalent of `raise`/`throw`; no separate keyword is required.

#### Overload 2: Result Assertion `(Result)`

A single `Result` argument, automatically checking whether it is `Err`:

### Runtime Behavior

1. Evaluate the first argument, `condition: Bool`
2. If it is `true`, return `Unit`
3. If it is `false`, trigger a runtime panic:
   - Output the `message` contents, if present
   - Output the call stack (in debug mode)
   - Terminate the current execution

#### Failure Behavior of Each Overload

| Signature                  | Behavior on Failure                   |
| -------------------------- | ------------------------------------- |
| `assert(false)`            | Default panic message                 |
| `assert(false, "msg")`     | Output the string message, then panic |
| `assert(false, error_val)` | Raise the Error value                 |
| `assert(Err(x))`           | Extract the Err contents and panic    |

### Relationship with Compile-Time Assert

`assert` and `Assert` are **two sides of the same refinement primitive**—the dispatch routing
pipeline automatically selects one of them based on whether the predicate's free variables are
available at compile time:

| Condition                                    | Dispatch                     | Behavior                                                                       |
| -------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------ |
| All free variables are known at compile time | CompileTime → proof pipeline | Proved → erased, Disproved → compile error, Unknown → proof required           |
| Runtime free variables exist                 | Runtime → insert check       | Bool check + inject a refinement fact into the flow-sensitive assumption set Γ |

```yaoxiang
use std.assert

# Known at compile time (generic parameter) — uses CompileTime, with zero runtime overhead
Array: (T: Type, N: Int) -> Type = {
    data: Array(T, N),
    length: assert.Assert(N > 0),   # N is a generic parameter, evaluated at compile time
}

# Runtime value — uses Runtime and inserts a Bool check
x = read_int()
assert.assert(x > 0, "expected positive")  # Runtime check
```

### Implementation

`assert` is registered as a native function in `std.assert`; `Assert` / `IsTrue` are provided as
type families in the same module. Runtime failures use `E6005`, and diagnostics include the source
location and call stack.

## Appendix B: Design Decision Record

| Design Decision                               | Resolution                                                                                                                        | Date       | Recorder |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ---------- | -------- |
| Form of assert                                | The `assert` function and the `Assert` refinement type are two sides of the same primitive, with dispatch selecting automatically | 2026-07-12 | 晨煦     |
| Is the message optional?                      | **Yes**: `assert(cond, ?msg)`, String or Error                                                                                    | 2026-07-11 | 晨煦     |
| Are variants such as `assert_eq` needed?      | **No**. YAGNI; revisit when we have a testing framework                                                                           | 2026-07-11 | 晨煦     |
| Is a separate `raise`/`throw` keyword needed? | **No**. `assert(false, msg)` is equivalent to `raise`                                                                             | 2026-07-11 | 晨煦     |
| Relationship between `assert` and `Assert`    | **Two sides of the same coin**. `assert: (Bool) -> Assert(IsTrue(cond))`, with dispatch selecting automatically                   | 2026-07-12 | 晨煦     |

## References

- [RFC-007: Unified Function Definition Syntax](007-function-syntax-unification.md) — the
  `name: type = value` model
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — foundations of the type system
- [RFC-011: Generics System Design §4.3](011-generic-type-system.md) — compile-time validation and
  the `Assert(C)` conditional type
- [RFC-026: FFI Core Mechanism](026-ffi-core-mechanism.md) — native function registration mechanism
- [RFC-027: Compile-Time Predicates and Unified Static Validation](027-compile-time-evaluation-types.md)
  — compile-time evaluation system
