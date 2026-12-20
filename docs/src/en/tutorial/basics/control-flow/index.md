---
title: 'Control Flow'
description: 'Common rules for conditionals, loops, and pattern matching'
---

# Control Flow

All control flow structures in YaoXiang can act as expressions and produce values:

| Structure               | Purpose                                                                 |
| ----------------------- | ----------------------------------------------------------------------- |
| [`if`](if-elif-else.md) | Select a branch based on a condition                                    |
| [`for`](for.md)         | Iterate over a range or collection                                      |
| [`while`](while.md)     | Repeat while a condition holds, with support for `break` and `continue` |
| [`match`](match.md)     | Branch according to the structure of a value                            |

```yaoxiang
score = 72

status = if score >= 60 { "及格" } else { "继续加油" }
print(status)

for i in 0..3 {
    print(i)
}

mut n = 3
while n > 0 {
    print(n)
    n = n - 1
}
```

All structures share one evaluation rule: the value of a `{}` block comes from its last expression.
If a branch needs to exit the function early, use `return`.
