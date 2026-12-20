---
title: '列表和字典'
description: '创建列表与字典，使用索引、更新、长度和推导式'
---

# 列表和字典

## 列表

列表用 `[]` 创建，元素类型相同，索引从 0 开始：

```yaoxiang
numbers = [1, 2, 3, 4, 5]
names = ["Alice", "Bob", "Charlie"]

print(numbers[0])    // 1
print(names[2])      // Charlie
```

函数的列表参数类型写作 `Vec(T)`：

```yaoxiang
first: (xs: Vec(Int)) -> Int = xs[0]

print(first([10, 20, 30]))    // 10
```

### 常用操作

`std.list` 提供列表操作。`push` 返回加入元素后的新列表：

```yaoxiang
use std.list

mut items = [1, 2, 3]
items = list.push(items, 4)

print(items)               // [1, 2, 3, 4]
print(list.len(items))     // 4
print(list.slice(items, 0, 2))    // [1, 2]
print(list.contains(items, 2))    // true
```

其他常用函数：

```yaoxiang
use std.list

numbers = [1, 2, 3, 4, 5]

print(list.first(numbers))    // 1
print(list.last(numbers))     // 5
print(list.reverse(numbers))  // [5, 4, 3, 2, 1]
print(list.concat(numbers, [6, 7]))    // [1, 2, 3, 4, 5, 6, 7]
```

完整函数列表见 [std.list](../../../reference/stdlib/list.md)。

### 列表推导式

从已有列表生成新列表：

```yaoxiang
squares = [x * x for x in [1, 2, 3, 4, 5]]
evens = [x for x in [1, 2, 3, 4, 5, 6] if x % 2 == 0]

print(squares)    // [1, 4, 9, 16, 25]
print(evens)      // [2, 4, 6]
```

语法是 `[表达式 for 变量 in 列表 if 条件]`，其中 `if 条件` 可以省略。

## 字典

字典用 `{键: 值}` 创建，通过键读取值：

```yaoxiang
scores = {"Alice": 90, "Bob": 85, "Charlie": 92}

print(scores["Alice"])    // 90
print(scores["Bob"])      // 85
```

`std.dict` 提供字典操作：

```yaoxiang
use std.dict

scores = {"Alice": 90, "Bob": 85}

scores = dict.set(scores, "Charlie", 92)
print(scores["Charlie"])    // 92
print(dict.len(scores))     // 3
print(dict.has(scores, "Bob"))    // true
```

判断键是否存在：

```yaoxiang
config = {"host": "localhost", "port": "8080"}

print("host" in config)    // true
print("user" in config)    // false
```

完整函数列表见 [std.dict](../../../reference/stdlib/dict.md)。

## 小结

| 类型 | 字面量      | 说明                             |
| ---- | ----------- | -------------------------------- |
| 列表 | `[1, 2, 3]` | 同类型元素的有序序列，用整数索引 |
| 字典 | `{"a": 1}`  | 键到值的映射，用键访问           |

继续学习[模式匹配](../pattern-matching/index.md)。
