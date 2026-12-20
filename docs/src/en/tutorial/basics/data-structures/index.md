---
title: 'Lists and Dictionaries'
description: 'Create lists and dictionaries; use indexing, updates, length, and comprehensions'
---

# Lists and Dictionaries

## Lists

Lists are created with `[]`, their elements have the same type, and indexing starts at 0:

```yaoxiang
numbers = [1, 2, 3, 4, 5]
names = ["Alice", "Bob", "Charlie"]

print(numbers[0])    // 1
print(names[2])      // Charlie
```

A function's list parameter type is written as `Vec(T)`:

```yaoxiang
first: (xs: Vec(Int)) -> Int = xs[0]

print(first([10, 20, 30]))    // 10
```

### Common Operations

`std.list` provides list operations. `push` returns a new list with the element added:

```yaoxiang
use std.list

mut items = [1, 2, 3]
items = list.push(items, 4)

print(items)               // [1, 2, 3, 4]
print(list.len(items))     // 4
print(list.slice(items, 0, 2))    // [1, 2]
print(list.contains(items, 2))    // true
```

Other common functions:

```yaoxiang
use std.list

numbers = [1, 2, 3, 4, 5]

print(list.first(numbers))    // 1
print(list.last(numbers))     // 5
print(list.reverse(numbers))  // [5, 4, 3, 2, 1]
print(list.concat(numbers, [6, 7]))    // [1, 2, 3, 4, 5, 6, 7]
```

For the complete list of functions, see [std.list](../../../reference/stdlib/list.md).

### List Comprehensions

Generate a new list from an existing list:

```yaoxiang
squares = [x * x for x in [1, 2, 3, 4, 5]]
evens = [x for x in [1, 2, 3, 4, 5, 6] if x % 2 == 0]

print(squares)    // [1, 4, 9, 16, 25]
print(evens)      // [2, 4, 6]
```

The syntax is `[expression for variable in list if condition]`, where `if condition` may be omitted.

## Dictionaries

Dictionaries are created with `{key: value}` and values are read by key:

```yaoxiang
scores = {"Alice": 90, "Bob": 85, "Charlie": 92}

print(scores["Alice"])    // 90
print(scores["Bob"])      // 85
```

`std.dict` provides dictionary operations:

```yaoxiang
use std.dict

scores = {"Alice": 90, "Bob": 85}

scores = dict.set(scores, "Charlie", 92)
print(scores["Charlie"])    // 92
print(dict.len(scores))     // 3
print(dict.has(scores, "Bob"))    // true
```

To check whether a key exists:

```yaoxiang
config = {"host": "localhost", "port": "8080"}

print("host" in config)    // true
print("user" in config)    // false
```

For the complete list of functions, see [std.dict](../../../reference/stdlib/dict.md).

## Summary

| Type       | Literal     | Description                                                                 |
| ---------- | ----------- | --------------------------------------------------------------------------- |
| List       | `[1, 2, 3]` | An ordered sequence of elements of the same type, accessed by integer index |
| Dictionary | `{"a": 1}`  | A mapping from keys to values, accessed by key                              |

Continue learning about [pattern matching](../pattern-matching/index.md).
