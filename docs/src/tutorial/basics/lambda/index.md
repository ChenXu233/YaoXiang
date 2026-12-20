---
title: 'Lambda 表达式'
description: '匿名函数、块体与闭包'
---

# Lambda 表达式

Lambda 是没有名字的函数值。普通函数相当于给 Lambda 起了一个名字：

```yaoxiang
add = (a, b) => a + b
double = (x) => x * 2
inc = x => x + 1
```

需要多行逻辑时使用块体。块尾表达式给出返回值，`return` 可以提前返回：

```yaoxiang
use std.string

clean: (data: String) -> String = (data) => {
    cleaned = string.trim(data)
    string.lower(cleaned)
}

print(clean("  Hello World  "))    // hello world
```

## 把函数作为参数

Lambda 可以直接作为普通函数的参数：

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

标准库的高阶函数接受函数参数：

```yaoxiang
use std.list

scores = [90, 85, 92, 78]

passed = list.filter(scores, (s) => s >= 85)
boosted = list.map(scores, (s) => s + 5)

print(passed)     // [90, 85, 92]
print(boosted)    // [95, 90, 97, 83]
```

## 类型推断

参数类型可以从上下文推断：

```yaoxiang
apply: (op: (Int) -> Int, value: Int) -> Int = op(value)

result = apply((x) => x + 10, 5)
print(result)    // 15
```

需要固定函数签名时，可以在绑定上写完整类型：

```yaoxiang
add: (a: Int, b: Int) -> Int = (a, b) => a + b
```

## 小结

| 要点       | 写法                           |
| ---------- | ------------------------------ |
| 表达式体   | `(x) => x * 2`                 |
| 块体       | `(x) => { ...; 尾表达式 }`     |
| 单参数简写 | `x => x + 1`                   |
| 高阶函数   | 把 Lambda 作为参数传递         |
| 类型推断   | 从签名或调用上下文推断参数类型 |

继续学习[列表和字典](../data-structures/index.md)。
