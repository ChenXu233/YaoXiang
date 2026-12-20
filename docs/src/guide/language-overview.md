---
title: '语法速查'
description: '一页掌握 YaoXiang 的常用语法'
---

# 语法速查

本页汇总常用写法。完整语义见[语言规范](../reference/language-spec/index.md)，循序渐进的学习见[教程](../tutorial/index.md)。

## 变量

```yaoxiang
x = 42                    // 只读绑定
mut y = 0                 // 可变绑定
y = y + 1

name: String = "hello"    // 类型注解
```

## 函数

```yaoxiang
// 表达式体
add: (a: Int, b: Int) -> Int = a + b

// 块体：尾表达式是返回值，return 用于提前返回
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1
    }
    n * factorial(n - 1)
}

// Lambda
double = (x) => x * 2
inc = x => x + 1

// 命名参数
result = add(a = 1, b = 2)
```

## 类型

```yaoxiang
// 记录类型与默认值
Point: Type = { x: Float, y: Float }
User: Type = { name: String, age: Int = 0 }

p = Point(x=1.0, y=2.0)
u = User(name="Alice")

// 变体类型
Color: Type = {
    red: () -> Color,
    green: () -> Color,
    blue: () -> Color,
}

c: Color = Color.red()

// 接口
Named: Type = { get_name: () -> String }
Person: Type = { name: String, Named }
Person.get_name: (self: Person) -> String = self.name

// 泛型类型
Pair: (T: Type, U: Type) -> Type = { first: T, second: U }
pair = Pair(Int, String)(1, "hello")
```

## 方法

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

Point.length: (self: &Point) -> Float = {
    d = self.x * self.x + self.y * self.y
    math.sqrt(d)
}

Point.shift: (self: &mut Point, dx: Float) -> Void = {
    self.x = self.x + dx
}

mut p = Point(x=3.0, y=4.0)
print(p.length())
p.shift(1.0)
print(p.x)
```

## 控制流

```yaoxiang
score = 82
grade = if score >= 90 { "A" } else if score >= 60 { "B" } else { "C" }

for i in 0..5 {
    print(i)
}

mut n = 0
while n < 3 {
    print(n)
    n = n + 1
}

use std.result
r: Result(Int, String) = Result(Int, String).ok(1)

text = match r {
    ok(value) -> f"成功：{value}",
    err(error) -> f"失败：{error}",
}
```

## 数据结构

```yaoxiang
use std.list

nums = [1, 2, 3, 4, 5]
first = nums[0]

evens = [x for x in nums if x % 2 == 0]
doubled = [x * 2 for x in nums]

scores = {"Alice": 90, "Bob": 85}
alice = scores["Alice"]

mut updated = list.push(nums, 6)
```

## 模式匹配

```yaoxiang
Direction: Type = {
    north: () -> Direction,
    south: () -> Direction,
    east: () -> Direction,
    west: () -> Direction,
}

opposite: (d: Direction) -> Direction = match d {
    north() -> Direction.south(),
    south() -> Direction.north(),
    east() -> Direction.west(),
    west() -> Direction.east(),
}

// 记录、元组、守卫
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

area: (r: Rect) -> Float = match r {
    Rect { width, height, .. } -> width * height,
}

classify: (p: (Int, String)) -> String = match p {
    (0, _) -> "零",
    (n, label) if n > 0 -> label,
    _ -> "其他",
}
```

## 模块

```yaoxiang
// 导入整个模块，通过模块名访问
use std.io

// 导入指定条目
use std.math.{sqrt, sin, cos}

// 条目别名
use std.io.{print as say}

// 模块别名
use std.string as str

io.println("hello")
say("aliased")
```

所有顶层绑定默认对导入方可见。

## 所有权

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

// Move：赋值转移所有权
p1 = Point(x=1.0, y=2.0)
p2 = p1

// 借用：函数签名声明 &T 或 &mut T
distance: (a: &Point, b: &Point) -> Float = {
    math.sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y))
}

// 共享：引用计数
data = [1, 2, 3]
shared = ref data
```

调用函数时，编译器会按参数类型自动创建借用令牌。

## 并发

```yaoxiang
twice: (x: Int) -> Int = x * 2

result = spawn {
    a = twice(20)
    b = twice(22)
    a + b
}

print(result)    // 84
```

`spawn` 块中的直接子语句并行执行，块尾表达式给出结果，整个块等待所有任务结束。

## F-string

```yaoxiang
name = "YaoXiang"
pi = 3.14159

print(f"Hello {name}")
print(f"Sum: {10 + 20}")
print(f"Pi: {pi:.2f}")
```

## 下一步

- [安装与使用](../guide/installation.md)
- [模块系统](modules.md)
- [包管理](packaging.md)
- [语言规范](../reference/language-spec/index.md)
