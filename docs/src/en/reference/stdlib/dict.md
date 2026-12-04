---
title: 'std.dict'
description: 'Dictionary read/write, key-value views, and merging'
---

# std.dict

Dictionary (`Dict(K, V)`) operations module.

```yaoxiang
use std.dict
```

## Semantic Classification

| Category                           | Functions                                                      | Behavior                                                    |
| ---------------------------------- | -------------------------------------------------------------- | ----------------------------------------------------------- |
| Read-only borrow                   | `get` `has` `values` `keys` `entries` `len` `is_empty` `merge` | The source dictionary can be reused repeatedly              |
| No arguments                       | `new`                                                          | Constructs an empty dictionary                              |
| **Consumes the source dictionary** | `set` `delete`                                                 | The source dictionary is moved and cannot be used afterward |

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)

    // Read-only borrow: d can be reused
    assert(dict.get(d, "a") == 1)
    assert(dict.len(d) == 1)
    assert(dict.has(d, "a"))
}
```

## Function Overview

<!-- stdlib:table:dict start -->

| Function   | Signature                                                                  |
| ---------- | -------------------------------------------------------------------------- |
| `get`      | `(K: Type, V: Type)(dict: &Dict(K, V), key: Any) -> Any`                   |
| `set`      | `(K: Type, V: Type)(dict: Dict(K, V), key: Any, value: Any) -> Dict(K, V)` |
| `has`      | `(K: Type, V: Type)(dict: &Dict(K, V), key: Any) -> Bool`                  |
| `values`   | `(A: Type, B: Type, C: Type)(dict: &Dict(A, B)) -> Vec(C)`                 |
| `keys`     | `(A: Type, B: Type, C: Type)(dict: &Dict(A, B)) -> Vec(C)`                 |
| `entries`  | `(A: Type, B: Type, C: Type)(dict: &Dict(A, B)) -> Vec(C)`                 |
| `delete`   | `(K: Type, V: Type)(dict: Dict(K, V), key: Any) -> Dict(K, V)`             |
| `len`      | `(K: Type, V: Type)(dict: &Dict(K, V)) -> Int`                             |
| `is_empty` | `(K: Type, V: Type)(dict: &Dict(K, V)) -> Bool`                            |
| `merge`    | `(A: Type, B: Type)(a: &Dict(A, B), b: &Dict(A, B)) -> Dict(A, B)`         |
| `new`      | `(K: Type, V: Type)() -> Dict(K, V)`                                       |

<!-- stdlib:table:dict end -->## Functions

### new

<!-- stdlib:sig:dict.new start -->

```yaoxiang
new: (K: Type, V: Type)() -> Dict(K, V)
```

<!-- stdlib:sig:dict.new end -->

Creates an empty dictionary. The types `K` / `V` are inferred from context.

> **You must use it; do not use `{}`**: `{}` is an **empty block** (with the value `Void`), not an
> empty dictionary (`src/std/dict.rs:97-100`). The only way to construct an empty dictionary is
> `dict.new()`. Dictionary literals `{ "k": v, … }` are still available; see
> [Syntax Specification §1.6.4](../language-spec/syntax.md).

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d = dict.new()
    assert(dict.is_empty(d))
    assert(dict.len(d) == 0)

    d2 = dict.set(d, "a", 1)
    assert(!dict.is_empty(d2))
}
```

### set

<!-- stdlib:sig:dict.set start -->

```yaoxiang
set: (K: Type, V: Type)(dict: Dict(K, V), key: Any, value: Any) -> Dict(K, V)
```

<!-- stdlib:sig:dict.set end -->

Returns a **new dictionary** with `key` → `value` written to it. `dict` is passed by value and is
therefore **moved** after the call.

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d1 = dict.set(dict.new(), "a", 1)
    d2 = dict.set(d1, "b", 2)
    assert(dict.len(d2) == 2)
}
```

### get

<!-- stdlib:sig:dict.get start -->

```yaoxiang
get: (K: Type, V: Type)(dict: &Dict(K, V), key: Any) -> Any
```

<!-- stdlib:sig:dict.get end -->

Gets a value by key (read-only borrow; `dict` can be reused).

Returns: The value associated with the key. Error: **Throws `E6008` when the key does not exist**
(missing key). Before retrieving the value, you can use [`has`](#has) to check first.

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    assert(dict.get(d, "a") == 1)
}
```

Retrieve the value after checking existence:

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    assert(!dict.has(d, "nope"))
    if dict.has(d, "a") {
        assert(dict.get(d, "a") == 1)
    }
}
```

### has

<!-- stdlib:sig:dict.has start -->

```yaoxiang
has: (K: Type, V: Type)(dict: &Dict(K, V), key: Any) -> Bool
```

<!-- stdlib:sig:dict.has end -->

Whether `key` exists in the dictionary.

Error: Throws `E6007` when the first argument is not a dictionary.

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    assert(dict.has(d, "a"))
    assert(!dict.has(d, "zzz"))
}
```

### delete

<!-- stdlib:sig:dict.delete start -->

```yaoxiang
delete: (K: Type, V: Type)(dict: Dict(K, V), key: Any) -> Dict(K, V)
```

<!-- stdlib:sig:dict.delete end -->

Returns a **new dictionary** with `key` removed. `dict` is passed by value and is therefore
**moved** after the call.

Returns: A new dictionary. Deleting a nonexistent key does not raise an error; the dictionary
remains unchanged.

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    deleted = dict.delete(d, "a")
    assert(!dict.has(deleted, "a"))
}
```

### keys

<!-- stdlib:sig:dict.keys start -->

```yaoxiang
keys: (A: Type, B: Type, C: Type)(dict: &Dict(A, B)) -> Vec(C)
```

<!-- stdlib:sig:dict.keys end -->

Returns a list containing all keys (read-only borrow).

> The return order depends on the hash implementation and is **not guaranteed to be stable**. Sort
> the result yourself when ordered output is required.

```yaoxiang
use std.assert
use std.dict
use std.list

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    ks = dict.keys(d)
    assert(list.len(ks) == 1)
}
```

### values

<!-- stdlib:sig:dict.values start -->

```yaoxiang
values: (A: Type, B: Type, C: Type)(dict: &Dict(A, B)) -> Vec(C)
```

<!-- stdlib:sig:dict.values end -->

Returns a list containing all values (read-only borrow). The order is not guaranteed to be stable.

```yaoxiang
use std.assert
use std.dict
use std.list

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    vs = dict.values(d)
    assert(list.len(vs) == 1)
}
```

### entries

<!-- stdlib:sig:dict.entries start -->

```yaoxiang
entries: (A: Type, B: Type, C: Type)(dict: &Dict(A, B)) -> Vec(C)
```

<!-- stdlib:sig:dict.entries end -->

Returns a list of key-value pairs, with each item being a `(key, value)` tuple. The order is not
guaranteed to be stable.

```yaoxiang
use std.assert
use std.dict
use std.list

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    es = dict.entries(d)
    assert(list.len(es) == 1)
}
```

### len

<!-- stdlib:sig:dict.len start -->

```yaoxiang
len: (K: Type, V: Type)(dict: &Dict(K, V)) -> Int
```

<!-- stdlib:sig:dict.len end -->

The number of entries. Read-only borrow; `dict` can be reused repeatedly.

Error: Throws `E6007` when the argument is not a dictionary.

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    d = dict.set(dict.new(), "a", 1)
    assert(dict.len(d) == 1)
    assert(dict.len(d) == 1)      // Reusable
}
```

### is_empty

<!-- stdlib:sig:dict.is_empty start -->

```yaoxiang
is_empty: (K: Type, V: Type)(dict: &Dict(K, V)) -> Bool
```

<!-- stdlib:sig:dict.is_empty end -->

Whether the dictionary is empty.

Error: Throws `E6007` when the argument is not a dictionary.

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    assert(dict.is_empty(dict.new()))
    d = dict.set(dict.new(), "a", 1)
    assert(!dict.is_empty(d))
}
```

### merge

<!-- stdlib:sig:dict.merge start -->

```yaoxiang
merge: (A: Type, B: Type)(a: &Dict(A, B), b: &Dict(A, B)) -> Dict(A, B)
```

<!-- stdlib:sig:dict.merge end -->

Merges two dictionaries and returns a new dictionary. Both source dictionaries are read-only
borrows, and neither is modified.

On key conflicts, **the value from `b` overrides the value from `a`**.

Error: Throws `E6007` when either argument is not a dictionary.

```yaoxiang
use std.assert
use std.dict

main: () -> Void = {
    m = dict.merge(dict.set(dict.new(), "x", 10), dict.set(dict.new(), "y", 20))
    assert(dict.get(m, "x") == 10)
    assert(dict.get(m, "y") == 20)
}
```

## Related

- [`std.list`](list) — handles the return values of `keys` / `values` / `entries`
- [Error Code Reference](../error-code/) — `E6008` missing key
