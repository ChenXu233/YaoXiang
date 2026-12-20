---
title: 'match 基础'
description: '用模式匹配值的结构，并检查分支覆盖'
---

# match 基础

`match` 依次尝试每个模式，执行第一个匹配成功的分支：

```yaoxiang
number = 2

text = match number {
    0 -> "零",
    1 -> "一",
    2 -> "二",
    _ -> "其他",
}

print(text)    // 二
```

匹配臂写作 `模式 -> 表达式,`。`match` 是表达式，所有分支的结果类型一致。

## 基本模式

### 字面量模式

```yaoxiang
response = 404

message = match response {
    200 -> "OK",
    301 -> "Moved",
    404 -> "Not Found",
    500 -> "Server Error",
    _ -> "Unknown",
}

print(message)    // Not Found
```

### 标识符模式

标识符模式把匹配到的值绑定到变量：

```yaoxiang
use std.result

r: Result(Int, String) = Result(Int, String).ok(42)

description = match r {
    ok(value) -> f"成功，值是 {value}",
    err(error) -> "失败：" + error,
}

print(description)    // 成功，值是 42
```

### 通配符模式

`_` 匹配任意值，放在最后一个分支即可覆盖剩余情况：

```yaoxiang
command = "exit"

action = match command {
    "start" -> "启动服务",
    "stop" -> "停止服务",
    "restart" -> "重启服务",
    _ -> "未知指令：" + command,
}

print(action)    // 未知指令：exit
```

### 枚举变体模式

变体模式按变体名解构载荷：

```yaoxiang
Direction: Type = { north: () -> Direction, south: () -> Direction, east: () -> Direction, west: () -> Direction }

opposite: (d: Direction) -> Direction = match d {
    north() -> Direction.south(),
    east() -> Direction.west(),
    south() -> Direction.north(),
    west() -> Direction.east(),
}

d: Direction = Direction.north()
print(opposite(d))
```

无载荷的变体在模式中写 `name()`。

## 覆盖所有情况

`match` 要求每个可能的值至少命中一个分支。枚举需要列出全部变体，其他类型可以用 `_`
作为最后一个分支：

```yaoxiang
value = true

result = match value {
    true -> "是",
    false -> "否",
}

print(result)
```

遗漏分支时编译器会指出未覆盖的情况：

```text
match value {
    true -> "是",
}
// 错误：模式不完整，缺少 false
```

## 匹配顺序

`match` 从上到下尝试分支。把更具体的模式放在前面，把 `_` 放在最后：

```yaoxiang
score = 85

grade = match score {
    n if n >= 90 -> "A",
    n if n >= 80 -> "B",
    n if n >= 60 -> "C",
    _ -> "D",
}

print(grade)    // B
```

## 多模式组合

用 `|` 在一个分支中写多个模式：

```yaoxiang
day = "sunday"

kind = match day {
    "monday" | "tuesday" | "wednesday" | "thursday" | "friday" -> "工作日",
    "saturday" | "sunday" -> "休息日",
    _ -> "无效",
}

print(kind)    // 休息日
```

更多模式（记录解构、元组、范围、嵌套与守卫）见[模式匹配](../pattern-matching/index.md)。
