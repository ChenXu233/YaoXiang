---
title: 'for 循环'
description: '遍历范围与集合，以及 for mut 的语义'
---

# for 循环

`for` 依次取出序列中的元素，对每个元素执行一次循环体：

```text
for 变量 in 序列 {
    循环体
}
```

## 遍历范围

`a..b` 表示从 `a` 到 `b` 的半开区间，包含 `a`，不包含 `b`：

```yaoxiang
for i in 0..5 {
    print(i)    // 0 1 2 3 4
}
```

范围的端点可以是变量：

```yaoxiang
start = 10
end = 15

for n in start..end {
    print(n)    // 10 11 12 13 14
}
```

带步长的范围写作 `起始..结束..步长`：

```yaoxiang
for i in 0..10..2 {
    print(i)    // 0 2 4 6 8
}
```

## 遍历集合

`for` 可以直接遍历列表等集合：

```yaoxiang
colors = ["红", "橙", "黄", "绿", "蓝"]

for color in colors {
    print("当前颜色: " + color)
}
```

## 循环变量

每次迭代都会绑定一个新的循环变量。循环变量默认只读：

```yaoxiang
for i in 1..4 {
    print(i)
}
```

需要修改循环变量的值时，写成 `for mut`：

```yaoxiang
for mut i in 0..5 {
    i = i * 2
    print(i)    // 0 2 4 6 8
}
```

`for mut` 让当次迭代的绑定可写；下一次迭代仍会绑定新的循环变量。

循环变量遵循与其他绑定相同的作用域规则。外层已有同名变量时，换一个名字：

```yaoxiang
i = 10

for j in 1..5 {
    print(j)
}

print(i)
```

下一节：[`while` 循环](while.md)。
