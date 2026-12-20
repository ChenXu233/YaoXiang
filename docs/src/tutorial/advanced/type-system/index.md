---
title: '类型系统'
description: '定义记录、变体、接口与泛型类型'
---

# 类型系统

YaoXiang 用同一条声明语法定义变量、函数和类型：

```text
name: type = value
```

```yaoxiang
x: Int = 42
add: (a: Int, b: Int) -> Int = a + b
Point: Type = { x: Float, y: Float }
```

## 记录类型

记录用字段名与字段类型组成：

```yaoxiang
Point: Type = { x: Float, y: Float }

p = Point(x=3.0, y=4.0)

print(p.x)    // 3.0
print(p.y)    // 4.0
```

字段可以带默认值，构造时可以省略：

```yaoxiang
User: Type = {
    name: String,
    age: Int = 0,
    active: Bool = true,
}

alice = User(name="Alice", age=25)
bob = User(name="Bob")

print(bob.age)       // 0
print(bob.active)    // true
```

## 方法

用 `Type.method` 定义方法，在第一个参数写 `self`：

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

Point.length: (self: Point) -> Float = {
    d = self.x * self.x + self.y * self.y
    math.sqrt(d)
}

p = Point(x=3.0, y=4.0)
print(p.length())    // 5.0
```

调用点写作 `p.length()`。方法定义和普通函数使用同一套参数与返回类型规则。

## 变体类型

变体类型列出一组构造器。每个变体都可以携带数据：

```yaoxiang
Color: Type = {
    red: () -> Color,
    green: () -> Color,
    blue: () -> Color,
}

Shape: Type = {
    circle: (Float) -> Shape,
    rect: (Float, Float) -> Shape,
}
```

构造值与匹配：

```yaoxiang
Shape: Type = {
    circle: (Float) -> Shape,
    rect: (Float, Float) -> Shape,
}

area: (s: Shape) -> Float = match s {
    circle(r) -> 3.14159 * r * r,
    rect(w, h) -> w * h,
}

s = Shape.circle(2.0)
print(area(s))
```

## 接口

接口是一组函数字段组成的记录类型。类型在定义体中写出接口名即可实现它：

```yaoxiang
Named: Type = {
    get_name: () -> String,
}

User: Type = {
    name: String,
    Named,
}

User.get_name: (self: User) -> String = self.name

u = User(name="Alice")
print(u.get_name())    // Alice
```

## 泛型

泛型类型在名字后声明类型参数：

```yaoxiang
Pair: (T: Type, U: Type) -> Type = {
    first: T,
    second: U,
}

p = Pair(Int, String)(1, "hello")

print(p.first)     // 1
print(p.second)    // hello
```

标准库的 `Option(T)`、`Result(T, E)` 和 `Vec(T)` 都是泛型类型：

```yaoxiang
use std.result

r: Result(Int, String) = Result(Int, String).ok(42)
```

## 小结

| 概念 | 写法                                         | 用途             |
| ---- | -------------------------------------------- | ---------------- |
| 记录 | `Point: Type = { x: Float, y: Float }`       | 组织相关数据     |
| 方法 | `Point.length: (self: Point) -> Float = ...` | 给类型添加行为   |
| 变体 | `Color: Type = { red: () -> Color, ... }`    | 在若干形状中选一 |
| 接口 | `Named: Type = { get_name: () -> String }`   | 约束一组方法     |
| 泛型 | `Pair: (T: Type, U: Type) -> Type = { ... }` | 参数化类型       |

继续学习[所有权](../ownership/index.md)。
