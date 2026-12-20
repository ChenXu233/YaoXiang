---
title: 'while 循环'
description: '条件循环、break 与 continue'
---

# while 循环

`while` 在条件为 `true` 时反复执行循环体：

```yaoxiang
mut count = 1

while count <= 5 {
    print(count)
    count = count + 1
}
```

条件在每次迭代开始前检查。初始条件为 `false` 时，循环体一次也不会执行：

```yaoxiang
mut n = 0

while n > 0 {
    n = n - 1
}
```

循环中需要修改的变量用 `mut` 声明。

## break

`break` 立即结束当前循环：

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

`continue` 跳过当次迭代的剩余部分，进入下一次条件检查：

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

设计循环体时，让循环条件所依赖的变量在每轮发生变化，循环就会自然结束：

```yaoxiang
mut x = 1

while x <= 5 {
    print(x)
    x = x + 1
}
```

下一节：[`match` 基础](match.md)。
