---
title: 'for Loop'
description: 'Iterating over ranges and collections, and the semantics of for mut'
---

# for Loop

`for` takes elements from a sequence in order and executes the loop body once for each element:

```text
for 变量 in 序列 {
    循环体
}
```

## Iterating Over Ranges

`a..b` represents a half-open range from `a` to `b`, including `a` but excluding `b`:

```yaoxiang
for i in 0..5 {
    print(i)    // 0 1 2 3 4
}
```

The endpoints of a range can be variables:

```yaoxiang
start = 10
end = 15

for n in start..end {
    print(n)    // 10 11 12 13 14
}
```

A range with a step is written as `start..end..step`:

```yaoxiang
for i in 0..10..2 {
    print(i)    // 0 2 4 6 8
}
```

## Iterating Over Collections

`for` can iterate directly over collections such as lists:

```yaoxiang
colors = ["红", "橙", "黄", "绿", "蓝"]

for color in colors {
    print("当前颜色: " + color)
}
```

## Loop Variable

Each iteration binds a new loop variable. Loop variables are read-only by default:

```yaoxiang
for i in 1..4 {
    print(i)
}
```

To modify the value of a loop variable, use `for mut`:

```yaoxiang
for mut i in 0..5 {
    i = i * 2
    print(i)    // 0 2 4 6 8
}
```

`for mut` makes the binding writable for the current iteration; the next iteration still binds a new
loop variable.

Loop variables follow the same scoping rules as other bindings. If a variable with the same name
already exists in an outer scope, use a different name:

```yaoxiang
i = 10

for j in 1..5 {
    print(j)
}

print(i)
```

Next: [`while` loop](while.md).
