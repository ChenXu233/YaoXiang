---
title: 'Ownership Model'
description: 'Moving, borrowing, sharing, and explicit copying'
---

# Ownership Model

YaoXiang manages memory through ownership: values are moved by default on assignment and when passed
as arguments, permissions are borrowed when temporary access is needed, and reference counting is
used when a value must be shared. Memory is managed by compile-time rules, so no garbage collector
is required.

## Move

Assignment, argument passing, and returning values transfer ownership by default:

```yaoxiang
Point: Type = { x: Float, y: Float }

p = Point(x=1.0, y=2.0)
p2 = p

print(p2.x)    // 1.0
```

After the assignment, the value of `p` has been transferred to `p2`. Subsequently reading `p`
produces a “use of moved value” error.

## Borrowing (`&T` / `&mut T`)

Read-only access is declared with `&T`, and mutable access with `&mut T`:

```yaoxiang
Point: Type = { x: Float, y: Float }

Point.show: (self: &Point) -> String = {
    f"({self.x}, {self.y})"
}

Point.shift: (self: &mut Point, dx: Float) -> Void = {
    self.x = self.x + dx
}

mut p = Point(x=1.0, y=2.0)
print(p.show())
p.shift(1.0)
print(p.show())
```

`&T` is a copyable, read-only permission token, and multiple read-only borrows can exist at the same
time. `&mut T` is an exclusive, writable permission token. Both are zero-sized compile-time types
that the compiler automatically creates and passes at the call site:

```yaoxiang
use std.list

data = [1, 2, 3, 4, 5]

print(list.len(data))    // 5
print(data)              // data remains usable after the call
```

## Sharing (`ref`)

When the same value must be held in multiple locations at the same time, create a shared reference
with `ref`. Based on the usage context, the compiler selects either a single-threaded reference
count (Rc) or an atomic reference count (Arc):

```yaoxiang
data = [1, 2, 3, 4, 5]
shared = ref data
```

Functions can accept parameters of type `ref`, allowing the same data to be shared across multiple
locations.

## Explicit Copying

When an independent copy is needed, explicitly create a new value. A list can be copied with
`std.list.concat`:

```yaoxiang
use std.list

original = [1, 2, 3]
backup = list.concat(original, [])

print(original)    // [1, 2, 3]
print(backup)      // [1, 2, 3]
```

`backup` is a newly created list. The copying operation is explicitly written in the code, making
its cost easy to see.

## No Lifetime Annotations

Borrowing permissions are managed within ordinary scopes: a token is created for the scope and
ceases to exist when the scope ends. The code requires neither lifetime parameters nor an
implementation of the `Drop` interface to release memory.

## No Garbage Collection

Memory is managed through ownership relationships:

- After a value's ownership is transferred, the old binding can no longer use that value;
- `&T` and `&mut T` tokens expire when the scope ends;
- A value shared through `ref` is released when its reference count reaches zero;
- Values on the stack are released when the scope ends.

## Summary

| Operation        | Syntax                | Description                                    |
| ---------------- | --------------------- | ---------------------------------------------- |
| Move             | `p2 = p`              | Default semantics; ownership moves             |
| Read-only borrow | `self: &Point`        | Copyable, read-only token                      |
| Mutable borrow   | `self: &mut Point`    | Exclusive, writable token                      |
| Sharing          | `shared = ref data`   | Reference counting; shared by multiple parties |
| Copying          | `list.concat(xs, [])` | Explicitly creates an independent value        |

Return to the [tutorial home page](../../index.md), or consult the
[language specification](../../../reference/language-spec/index.md).
