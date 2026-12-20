---
title: 'while loop'
description: 'Conditional loops, break, and continue'
---

# while loop

`while` repeatedly executes the loop body while the condition is `true`:

```yaoxiang
mut count = 1

while count <= 5 {
    print(count)
    count = count + 1
}
```

The condition is checked before the start of each iteration. If the initial condition is `false`,
the loop body will not execute even once:

```yaoxiang
mut n = 0

while n > 0 {
    n = n - 1
}
```

Declare variables that need to be modified inside the loop with `mut`.

## break

`break` immediately terminates the current loop:

```yaoxiang
numbers = [3, 7, 2, 9, 5]
mut found = false
mut index = 0

while index < 5 {
    if numbers[index] == 9 {
        found = true
        break
    }
    index = index + 1
}

print(found)    // true
```

## continue

`continue` skips the rest of the current iteration and proceeds to the next condition check:

```yaoxiang
mut n = 0

while n < 5 {
    n = n + 1
    if n == 3 {
        continue
    }
    print(n)    // 1 2 4 5
}
```

When designing the loop body, make sure the variables on which the loop condition depends change on
each iteration; the loop will then terminate naturally:

```yaoxiang
mut x = 1

while x <= 5 {
    print(x)
    x = x + 1
}
```

Next section: [`match` basics](match.md).
