---
title: '变量与声明'
description: '绑定、可变性、类型注解与作用域'
---

# 变量与声明

变量通过赋值声明。需要类型注解时，把类型写在名字后面：

```text
name: type = value
```

```yaoxiang
x = 42
name: String = "YaoXiang"
ratio: Float = 0.5
```

变量、函数和类型都沿用这个 `name: type = value` 形式：

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

Point: Type = { x: Float, y: Float }
```

## 只读与可变

绑定默认只读：

<!-- docs-example: skip -->

```yaoxiang
x = 10
x = 20    // 报错：x 是只读绑定
```

需要重新赋值时，用 `mut` 声明一个可变绑定：

```yaoxiang
mut counter = 0
counter = counter + 1
counter = 100
```

赋值语句 `x = value` 会先沿作用域查找已有的
`x`：找到时给该绑定赋值，否则在当前作用域新建绑定。`mut x = value` 始终是新的可变声明。

## 类型注解

编译器可以根据初始值推断类型；写上类型注解可以明确约束：

```yaoxiang
x = 42                 // Int
name = "YaoXiang"      // String
pi = 3.14159           // Float
is_valid = true        // Bool

count: Int = 100
greeting: String = "Hello"
```

## 基本类型

```yaoxiang
// 整数：十进制、前缀进制与下划线分隔
a = 42
b = 0o52
c = 0x2A
d = 0b101010
e = 1_000_000

// 浮点数
pi = 3.14159
speed = 2.998e8

// 字符串
text = "Hello\nWorld"
unicode = "\u{4F60}\u{597D}"

// 布尔值
is_ready = true
is_done = false
```

## 作用域

每个 `{}` 块创建一个作用域。内层可以访问外层的绑定，外层看不到内层的绑定：

```yaoxiang
outer = "外层"
{
    inner = "内层"
    print(outer)
    print(inner)
}

print(outer)
```

同一作用域中的名字只声明一次。需要一个新的可变绑定时，取一个与作用域内其他绑定不同的名字。

```yaoxiang
x = 10
mut y = 20
y = y + x
```

函数参数位于函数体自己的作用域内：

```yaoxiang
greet: (name: String) -> Void = {
    print("你好, " + name)
}
```

## 块表达式

`{}` 块的值由最后一个表达式给出：

```yaoxiang
result = {
    x = 10
    y = 20
    x + y
}
print(result)    // 30
```

## 小结

| 概念     | 写法                |
| -------- | ------------------- |
| 声明绑定 | `x = 10`            |
| 类型注解 | `count: Int = 100`  |
| 可变绑定 | `mut counter = 0`   |
| 作用域   | `{}` 块创建新作用域 |
| 块的值   | 最后一个表达式      |

继续学习[字符串与 f-string](../string/index.md)，或回看[快速入门](../../getting-started.md)。
