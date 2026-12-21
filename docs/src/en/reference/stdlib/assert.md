---
title: 'std.assert'
description: 'Assertions'
---

# std.assert

The assertion module. The most commonly used tool in tests and examples.

```yaoxiang
use std.assert
```

## Function Overview

<!-- stdlib:table:assert start -->

| Function | Signature                             |
| -------- | ------------------------------------- |
| `assert` | `(cond: Bool, ?msg: String) -> Never` |

<!-- stdlib:table:assert end -->

## Functions

### assert

<!-- stdlib:sig:assert.assert start -->

```yaoxiang
assert: (cond: Bool, ?msg: String) -> Never
```

<!-- stdlib:sig:assert.assert end -->

Asserts that `cond` is true.

- `cond` — The Boolean expression to evaluate
- `msg` — An optional message; `?` indicates that it may be omitted; it is output with the
  diagnostic when the condition does not hold

Returns: When the condition holds, returns `Void` without interrupting execution (the implementation
at `src/std/assert.rs:82-83` returns `RuntimeValue::Void` in the passing branch). **However, the
declared return type is `Never`**—the signature `(cond: Bool, ?msg: String) -> Never` comes from
`src/std/assert.rs:24-29`; the two are not contradictory: sites expecting `Void` (such as
`x = assert(true)`) already accept `Never <: T` (principle of explosion, see
[Type System §2.2](../language-spec/type-system.md)).

Error: When the condition is false, throws `E6005` (assertion failure), and the program exits with a
non-zero exit code.

```yaoxiang
use std.assert

main: () -> Void = {
    assert(1 > 0)
    assert(1 > 0, "这个字面断言必然成立")
}
```

Assertions are the **primary mechanism for determining test outcomes**—both `src/std/tests/*.yx` and
`tests/yaoxiang/**` work by having an `assert` failure immediately produce a process error:

```yaoxiang
use std.assert
use std.list

main: () -> Void = {
    list.len([1, 2, 3]) == 3
    assert(list.len([1, 2, 3]) == 3, "len == 3")
}
```

## Type Families (Undocumented)

Besides one native export, `std.assert` also registers two **type families** (`TypeFamilyExport`).
They belong to the type universe rather than the value universe, so they are **not included in the
“Function Overview” above**:

| Name     | Definition                                             | Source                    |
| -------- | ------------------------------------------------------ | ------------------------- |
| `IsTrue` | `(b: Bool) -> Type`, `true => Void` / `false => Never` | `src/std/assert.rs:34-44` |
| `Assert` | `(cond: Bool) -> Type`, i.e., `IsTrue(cond)`           | `src/std/assert.rs:45-49` |

There is also `EffectSpec::new("assert", [GammaAssume { predicate_arg: 0 }], true)`
(`src/std/assert.rs:53-59`), used to inject into the flow-sensitive assumption set `Γ`.

> **These two names currently cannot be written in type position**: `Assert(true)` reports
> `E0010 Expected a type, found BoolLiteral(true)`, while `assert.Assert(true)` reports
> `E0012 Invalid syntax: declaration requires an initializer`. In other words, **only the runtime
> `assert` is available; the compile-time refinement primitives have not yet been wired up**. For
> the notation at the specification level, see
> [Standard Library Specification §1.5](../language-spec/stdlib.md).

## Related

- [Test Specification](../../dev/test-specification.md) — Corpus organization and evaluation
  conventions
- [Error Code Reference](../error-code/) — `E6005` assertion failure
