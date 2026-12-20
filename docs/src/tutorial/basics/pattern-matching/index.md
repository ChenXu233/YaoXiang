---
title: '模式匹配'
description: '解构枚举、记录与元组，使用范围、守卫和嵌套模式'
---

# 模式匹配

[`match` 基础](../control-flow/match.md)介绍了字面量、变量捕获与通配符。本章介绍如何按值的结构解构数据。

## 枚举模式

变体模式写出变体名，并用括号中的模式接收载荷：

```yaoxiang
use std.result

handle: (r: Result(Int, String)) -> String = match r {
    ok(value) -> f"成功：{value}",
    err(message) -> f"出错：{message}",
}

main: () -> Void = {
    a = Result(Int, String).ok(42)
    b = Result(Int, String).err("连接超时")

    print(handle(a))
    print(handle(b))
}
```

无载荷的变体在模式中写 `name()`，构造时写 `Type.name()`。

标准库的 `Option(T)` 同样用变体模式处理：

```yaoxiang
use std.option

describe: (opt: Option(Int)) -> String = match opt {
    some(n) -> f"有值：{n}",
    none() -> "没有值",
}

main: () -> Void = {
    print(describe(Option(Int).some(100)))
    print(describe(Option(Int).none()))
}
```

自定义的变体类型：

```yaoxiang
Color: Type = { red: () -> Color, green: () -> Color, blue: () -> Color }

to_hex: (c: Color) -> String = match c {
    red() -> "#FF0000",
    green() -> "#00FF00",
    blue() -> "#0000FF",
}

c: Color = Color.red()
print(to_hex(c))
```

## 记录模式

记录模式按字段名解构记录，模式头写类型名：

```yaoxiang
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

area: (shape: Rect) -> Float = match shape {
    Rect { x: _, y: _, width: w, height: h } -> w * h,
}

r = Rect(x=0.0, y=0.0, width=10.0, height=20.0)
print(area(r))    // 200.0
```

字段名与变量名相同时可以写成 `Rect { x, y }` 的简写形式。`x: _` 表示只检查字段存在，不绑定它的值。

在字段表末尾写 `..`，可以只读取写出的字段：

```yaoxiang
Rect: Type = { x: Float, y: Float, width: Float, height: Float }

area: (shape: Rect) -> Float = match shape {
    Rect { width: w, height: h, .. } -> w * h,
}

r = Rect(x=0.0, y=0.0, width=10.0, height=20.0)
print(area(r))    // 200.0
```

不带 `..` 时，模式需要覆盖记录的全部字段。

泛型记录也可以解构：

```yaoxiang
Box: (T: Type) -> Type = { v: T }

unbox: (b: Box(Int)) -> Int = match b {
    Box { v } -> v,
}

b: Box(Int) = Box(42)
print(unbox(b))    // 42
```

嵌套模式按字段类型继续解构：

```yaoxiang
Box: (T: Type) -> Type = { v: T }

unbox: (b: Box(Box(Int))) -> Int = match b {
    Box { v: Box { v } } -> v,
}

inner: Box(Int) = Box(7)
b: Box(Box(Int)) = Box(inner)
print(unbox(b))    // 7
```

## 元组模式

元组模式按位置解构：

```yaoxiang
first: (p: (Int, String)) -> Int = match p {
    (n, _) -> n,
}

second: (p: (Int, String)) -> String = match p {
    (_, s) -> s,
}

p = (42, "hello")
print(first(p))     // 42
print(second(p))    // hello
```

## 范围模式

范围模式 `lo..hi` 匹配闭区间内的整数：

```yaoxiang
temp = 37

state = match temp {
    35..36 -> "偏低",
    36..38 -> "正常",
    _ -> "异常",
}

print(state)    // 正常
```

范围模式覆盖区间内的整数，整数类型仍需要 `_` 处理剩余值。

## 或模式

用 `|` 在一个分支中组合多个模式：

```yaoxiang
Token: Type = {
    number: (Int) -> Token,
    plus: () -> Token,
    minus: () -> Token,
    times: () -> Token,
    divide: () -> Token,
    eof: () -> Token,
}

is_operator: (t: Token) -> Bool = match t {
    plus() | minus() | times() | divide() -> true,
    _ -> false,
}

t: Token = Token.plus()
print(is_operator(t))    // true
```

`|` 两侧必须绑定同一组变量名。例如 `circle(r) | square(r)` 合法，两侧都用 `r`。

## 守卫

在模式后写 `if 条件`，可以给分支增加条件：

```yaoxiang
use std.result

can_drive: (a: Result(Int, String)) -> Bool = match a {
    ok(n) if n >= 18 -> true,
    _ -> false,
}

print(can_drive(Result(Int, String).ok(20)))    // true
print(can_drive(Result(Int, String).ok(16)))    // false
```

守卫在模式捕获之后求值，条件中可以使用模式绑定的变量。

## 穷尽性

编译器检查 `match` 是否覆盖了所有可能的值。枚举要列全所有变体，整数、字符串等开放类型需要一个 `_`
分支：

```yaoxiang
Direction: Type = {
    north: () -> Direction,
    south: () -> Direction,
    east: () -> Direction,
    west: () -> Direction,
}

turn: (d: Direction) -> Direction = match d {
    north() -> Direction.east(),
    east() -> Direction.south(),
    south() -> Direction.west(),
    west() -> Direction.north(),
}
```

带守卫的分支不会单独证明某个值已被覆盖，所以仍要保留 `_` 分支。

## 嵌套模式

模式可以任意嵌套。下面的函数检查表达式中的 `0 + x` 与 `1 * x` 形状：

```yaoxiang
Expr: Type = {
    literal: (Int) -> Expr,
    add: (Expr, Expr) -> Expr,
    mul: (Expr, Expr) -> Expr,
}

simplify: (e: Expr) -> Int = match e {
    add(literal(0), right) -> 1,
    mul(literal(1), right) -> 2,
    add(_, _) -> 3,
    mul(_, _) -> 4,
    literal(n) -> n,
}

five: Expr = Expr.literal(5)
zero: Expr = Expr.literal(0)
one: Expr = Expr.literal(1)

print(simplify(Expr.add(zero, five)))     // 1
print(simplify(Expr.mul(one, five)))      // 2
print(simplify(Expr.add(five, five)))     // 3
print(simplify(five))                     // 5
```

分支按书写顺序尝试。`0 + 0` 会先命中
`add(literal(0), right)`；把更具体的模式放在前面，把通用模式放在后面。

## 小结

| 模式     | 示例             | 用途                 |
| -------- | ---------------- | -------------------- |
| 字面量   | `42`, `"hi"`     | 精确匹配值           |
| 变量     | `x`              | 捕获并绑定值         |
| 通配符   | `_`              | 匹配任意值           |
| 枚举变体 | `ok(value)`      | 解构变体载荷         |
| 记录     | `Point { x, y }` | 按字段解构           |
| 元组     | `(a, b)`         | 按位置解构           |
| 范围     | `80..89`         | 匹配整数区间         |
| 或模式   | `a() \| b()`     | 多个模式共用一个分支 |
| 守卫     | `n if n > 0`     | 附加条件             |

继续学习[控制流](../control-flow/index.md)或[类型系统](../../advanced/type-system/index.md)。
