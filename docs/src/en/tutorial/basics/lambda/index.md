---
title: 'Lambda Expressions'
description: 'Anonymous functions, block bodies, and closures'
---

# Lambda Expressions

A Lambda is an unnamed function value. A regular function is essentially a Lambda with a name:

```yaoxiang
add = (a, b) => a + b
double = (x) => x * 2
inc = x => x + 1
```

Use a block body when you need multiline logic. The trailing expression in the block provides the
return value, and `return` can return early:

```yaoxiang
use std.string

clean: (data: String) -> String = (data) => {
    cleaned = string.trim(data)
    string.lower(cleaned)
}

print(clean("  Hello World  "))    // hello world
```

## Passing Functions as Arguments

A Lambda can be passed directly as an argument to a regular function:

```yaoxiang
use std.list

double_all: (xs: Vec(Int)) -> Vec(Int) = {
    mut result = []
    for item in xs {
        result = list.push(result, item * 2)
    }
    result
}

print(double_all([1, 2, 3]))    // [2, 4, 6]
```

Higher-order functions in the standard library accept function arguments:

```yaoxiang
use std.list

scores = [90, 85, 92, 78]

passed = list.filter(scores, (s) => s >= 85)
boosted = list.map(scores, (s) => s + 5)

print(passed)     // [90, 85, 92]
print(boosted)    // [95, 90, 97, 83]
```

## Type Inference

Parameter types can be inferred from the context:

```yaoxiang
apply: (op: (Int) -> Int, value: Int) -> Int = op(value)

result = apply((x) => x + 10, 5)
print(result)    // 15
```

When you need to specify an exact function signature, you can write the full type on the binding:

```yaoxiang
add: (a: Int, b: Int) -> Int = (a, b) => a + b
```

## Summary

| Point                      | Syntax                                                   |
| -------------------------- | -------------------------------------------------------- |
| Expression body            | `(x) => x * 2`                                           |
| Block body                 | `(x) => { ...; tail expression }`                        |
| Single-parameter shorthand | `x => x + 1`                                             |
| Higher-order function      | Pass a Lambda as an argument                             |
| Type inference             | Infer parameter types from the signature or call context |

Continue learning about [lists and dictionaries](../data-structures/index.md).
