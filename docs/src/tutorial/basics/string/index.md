---
title: '字符串与 f-string'
description: '用 f-string 插值表达式，并控制数值与字符串的显示格式'
---

# 字符串与 f-string

字符串字面量用双引号表示。加上 `f` 前缀后，花括号中的表达式会在构造字符串时求值：

```yaoxiang
name = "Alice"
age = 25

greeting = f"Hello {name}, you are {age} years old"
print(greeting)
```

`{}` 中可以写任意表达式：

```yaoxiang
x = 10
y = 20

print(f"Sum: {x + y}")
print(f"Product: {x * y}")
print(f"Is positive? {x > 0}")
```

## 格式说明符

在表达式后写 `:` 和格式说明符，可以控制输出格式：

```yaoxiang
pi = 3.14159265
name = "hello"

print(f"Pi: {pi:.2f}")    // 3.14
print(f"{255:x}")         // ff
print(f"{1000:e}")        // 1.000000e+03
print(f"{name:s}")        // hello
```

常用格式说明符：

| 说明符 | 含义                  | 示例               | 输出           |
| ------ | --------------------- | ------------------ | -------------- |
| `:.2f` | 浮点数，保留 2 位小数 | `f"{3.14159:.2f}"` | `3.14`         |
| `:d`   | 十进制整数            | `f"{42:d}"`        | `42`           |
| `:x`   | 十六进制整数          | `f"{255:x}"`       | `ff`           |
| `:e`   | 科学计数法            | `f"{1000:e}"`      | `1.000000e+03` |
| `:s`   | 字符串                | `f"{name:s}"`      | `hello`        |

## 转义花括号

输出字面的 `{` 或 `}` 时，把对应的花括号写两遍：

```yaoxiang
print(f"{{literal braces}}")     // {literal braces}
print(f"Set: {{1, 2, 3}}")       // Set: {1, 2, 3}

name = "YaoXiang"
print(f"{{name}} is {name}")     // {name} is YaoXiang
```

## 多行 f-string

三引号 `f"""..."""` 支持跨行文本，换行会保留在字符串中：

```yaoxiang
name = "Alice"
age = 25

info = f"""Name: {name}
Age: {age}"""

print(info)
```

## 调用方法与标准库函数

插值表达式里可以调用方法。例如 `name.len()` 返回字符串长度，`std.string` 也提供一组字符串函数：

```yaoxiang
use std.string

name = "alice"

print(f"Upper: {string.upper(name)}")
print(f"Length: {name.len()}")
```

更完整的字符串函数见 [std.string](../../../reference/stdlib/string.md)。

## 小结

| 要点       | 语法                       |
| ---------- | -------------------------- |
| 基本插值   | `f"text {var}"`            |
| 表达式     | `f"result: {x + y}"`       |
| 格式化     | `f"value: {pi:.2f}"`       |
| 字面花括号 | `f"{{not interpolation}}"` |
| 多行       | `f"""..."""`               |

接下来学习[函数](../functions/index.md)。
