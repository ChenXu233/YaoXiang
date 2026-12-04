---
title: 'std.range'
description: 'Range iteration, predicates, and lazy adapters'
---

# std.range

Range (`Range`) iteration and adapters.

```yaoxiang
use std.range
```

## Range Literals

| Form      | Meaning                   |
| --------- | ------------------------- |
| `a..b`    | From `a` to `b`, step `1` |
| `a..b..s` | From `a` to `b`, step `s` |

Ranges **exclude the ending value** (closed on the left and open on the right). The step may be
negative, indicating a descending range.

## Iterator Protocol

[`iter`](#iter) returns a `Result`—a step of `0` takes the error path (`E6009`), so you must either
`unwrap` it or handle the error explicitly:

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    it = result.unwrap(range.iter(1..4))
    assert(range.has_next(it))
}
```

> **The two forms are opposites**: the signature of `has_next` has **no `&`**
> (`src/std/range.rs:40`) and consumes the iterator by value, so every check requires a new `iter`;
> the signature of `next` **has `&`** (`src/std/range.rs:46`) and borrows it. [`std.list`](list) is
> exactly the opposite—both of its methods borrow (`&Iter(T)` / `&mut Iter(T)`), so the same
> iterator can be used to retrieve elements repeatedly. Copying either form to the other will cause
> a mismatch.

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    // has_next has no &: each check creates a new iterator
    a = result.unwrap(range.iter(1..3))
    assert(range.has_next(a))

    b = result.unwrap(range.iter(1..3))
    assert(range.next(b) == 1)
}
```

For routine iteration, use `for ... in` directly:

```yaoxiang
use std.assert

main: () -> Void = {
    nums = [1, 2, 3]
    mut sum = 0
    for x in nums {
        sum = sum + x
    }
    assert(sum == 6)
}
```

## Function Overview

<!-- stdlib:table:range start -->

| Function             | Signature                                                     |
| -------------------- | ------------------------------------------------------------- |
| `iter`               | `(r: Range(Int)) -> Result(Iterator(Any), Error)`             |
| `has_next`           | `(it: Iterator(Any)) -> Bool`                                 |
| `next`               | `(it: &Iterator(Any)) -> Any`                                 |
| `contains`           | `(r: Range(Int), x: Int) -> Result(Bool, Error)`              |
| `abort_invalid_step` | `(r: Range(Int)) -> Any`                                      |
| `map`                | `(it: Iterator(Any), f: (Any) -> Any) -> Iterator(Any)`       |
| `filter`             | `(it: Iterator(Any), p: (Any) -> Bool) -> Iterator(Any)`      |
| `collect`            | `(it: Iterator(Any)) -> Vec(Any)`                             |
| `reduce`             | `(it: Iterator(Any), init: Any, f: (Any, Any) -> Any) -> Any` |
| `for_each`           | `(it: Iterator(Any), f: (Any) -> Void) -> Void`               |

<!-- stdlib:table:range end -->## Iterator Protocol

### iter

<!-- stdlib:sig:range.iter start -->

```yaoxiang
iter: (r: Range(Int)) -> Result(Iterator(Any), Error)
```

<!-- stdlib:sig:range.iter end -->

Creates an iterator from a range.

- `r` — the range, such as `1..6` or `3..0..-1`

Returns: `Result.ok(iterator)` on success; if the step is `0`, it returns `Result.err` with `code`
set to `E6009`.

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    it = result.unwrap(range.iter(1..4))
    assert(range.has_next(it))
}
```

### has_next

<!-- stdlib:sig:range.has_next start -->

```yaoxiang
has_next: (it: Iterator(Any)) -> Bool
```

<!-- stdlib:sig:range.has_next end -->

Whether any unconsumed elements remain.

> **Consumes the iterator by value** (the signature has no `&`)—after one check, the original
> iterator is invalid, so the next check requires a new [`iter`](#iter).

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    it = result.unwrap(range.iter(1..4))
    assert(range.has_next(it))
}
```

### next

<!-- stdlib:sig:range.next start -->

```yaoxiang
next: (it: &Iterator(Any)) -> Any
```

<!-- stdlib:sig:range.next end -->

Takes the current element and advances the internal cursor by one position.

Returns: the current element; `Void` when iteration ends.

> **Borrows** the iterator (the signature has `&`, `src/std/range.rs:46`) rather than consuming it.
> This is the opposite of [`has_next`](#has-next), and also the opposite of [`std.list`](list),
> where “both methods borrow.”

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    it = result.unwrap(range.iter(1..4))
    assert(range.next(it) == 1)
}
```

Descending ranges are supported as well:

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    desc = result.unwrap(range.iter(3..0..-1))
    assert(range.next(desc) == 3)
}
```

### contains

<!-- stdlib:sig:range.contains start -->

```yaoxiang
contains: (r: Range(Int), x: Int) -> Result(Bool, Error)
```

<!-- stdlib:sig:range.contains end -->

Determines whether `x` falls within the range.

- `r` — the range
- `x` — the value to test

Returns: `Result.ok(Bool)`. The end value is **exclusive** (not included); when a step is specified,
only elements aligned with the step match.

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    assert(result.unwrap(range.contains(1..10, 5)))
    assert(!result.unwrap(range.contains(1..10, 10)))     // End value is excluded

    assert(result.unwrap(range.contains(0..10..2, 4)))    // Aligned with the step
    assert(!result.unwrap(range.contains(0..10..2, 3)))   // Not aligned
}
```

### abort_invalid_step

<!-- stdlib:sig:range.abort_invalid_step start -->

```yaoxiang
abort_invalid_step: (r: Range(Int)) -> Any
```

<!-- stdlib:sig:range.abort_invalid_step end -->

An abort hook for an invalid step, called when `for ... in` consumes a range with a step of `0`.

**Always** throws `E6007`, with the message `Range step must be non-zero (for/in consumption)`.
Normal code does not need to call this directly.

```yaoxiang
use std.range

main: () -> Void = {
    // Using iter directly returns Err; this hook is unnecessary
    r = range.iter(1..3)
}
```

## Adapters

`map` and `filter` return **lazy** adapters—they do not compute immediately; they produce results
only after being consumed by [`collect`](#collect) / [`reduce`](#reduce) / [`for_each`](#for-each) /
`for ... in`.

### map

<!-- stdlib:sig:range.map start -->

```yaoxiang
map: (it: Iterator(Any), f: (Any) -> Any) -> Iterator(Any)
```

<!-- stdlib:sig:range.map end -->

Applies `f` to each element and returns a new lazy iterator.

```yaoxiang
use std.assert
use std.list
use std.range
use std.result

main: () -> Void = {
    doubled = range.collect(range.map(result.unwrap(range.iter(1..4)), x => x * 2))
    assert(list.len(doubled) == 3)
    assert(doubled[0] == 2)
}
```

### filter

<!-- stdlib:sig:range.filter start -->

```yaoxiang
filter: (it: Iterator(Any), p: (Any) -> Bool) -> Iterator(Any)
```

<!-- stdlib:sig:range.filter end -->

Keeps elements for which `p` is true and returns a new lazy iterator.

```yaoxiang
use std.assert
use std.list
use std.range
use std.result

main: () -> Void = {
    big = range.collect(range.filter(result.unwrap(range.iter(1..6)), x => x > 3))
    assert(list.len(big) == 2)
    assert(big[0] == 4)
}
```

Adapters can be chained:

```yaoxiang
use std.assert
use std.list
use std.range
use std.result

main: () -> Void = {
    r = 1..6
    chained = range.collect(range.map(range.filter(result.unwrap(range.iter(r)), x => x % 2 == 0), x => x * 10))
    // Value semantics: indexing consumes `chained`; bind each element to a local variable one at a time
    first = chained[0]
    second = chained[1]
    assert(first == 20)
    assert(second == 40)
}
```

### collect

<!-- stdlib:sig:range.collect start -->

```yaoxiang
collect: (it: Iterator(Any)) -> Vec(Any)
```

<!-- stdlib:sig:range.collect end -->

Consumes the iterator and collects all elements into a `List`.

```yaoxiang
use std.assert
use std.list
use std.range
use std.result

main: () -> Void = {
    xs = range.collect(result.unwrap(range.iter(1..4)))
    assert(list.len(xs) == 3)
}
```

### reduce

<!-- stdlib:sig:range.reduce start -->

```yaoxiang
reduce: (it: Iterator(Any), init: Any, f: (Any, Any) -> Any) -> Any
```

<!-- stdlib:sig:range.reduce end -->

Consumes the iterator and folds it.

- `it` — the iterator
- `init` — the initial accumulator value
- `f` — the reduction function `(accumulator, element) -> new accumulator`

> Note that the argument order differs from [`std.list.reduce`](list#reduce): this module uses
> `(iterator, initial value, function)`, whereas `std.list` uses `(list, function, initial value)`.

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    total = range.reduce(result.unwrap(range.iter(1..6)), 0, (acc, x) => acc + x)
    assert(total == 15)
}
```

### for_each

<!-- stdlib:sig:range.for_each start -->

```yaoxiang
for_each: (it: Iterator(Any), f: (Any) -> Void) -> Void
```

<!-- stdlib:sig:range.for_each end -->

Executes `f` for each element, for its side effects.

```yaoxiang
use std.assert
use std.range
use std.result

main: () -> Void = {
    // Prints 1, 2, and 3
    range.for_each(result.unwrap(range.iter(1..4)), x => println(x))
    assert(true)
}
```

> Closures currently **cannot capture and mutate** an outer `mut` variable, so using `for_each` for
> accumulation does not work (it reports `E1001`)—use [`reduce`](#reduce) for accumulation.

## Related

- [`std.list`](list) — lists and their iterators
- [`std.result`](result) — unwrapping the return values of `iter` / `contains`
- [Error code reference](../error-code/) — `E6009` invalid step
