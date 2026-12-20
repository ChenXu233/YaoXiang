---
title: 'if'
description: '条件分支与 if 表达式'
---

# if

`if` 按条件选择要执行的块：

```yaoxiang
temperature = 32

if temperature > 30 {
    print("天气炎热")
} else {
    print("天气舒适")
}
```

多个条件用 `else if` 依次判断：

```yaoxiang
score = 85

if score >= 90 {
    print("优秀")
} else if score >= 80 {
    print("良好")
} else if score >= 60 {
    print("及格")
} else {
    print("继续加油")
}
```

## if 是表达式

`if` 的值来自被选中分支的块值。各分支的值类型需要一致：

```yaoxiang
x = 42

sign = if x > 0 {
    "正数"
} else if x < 0 {
    "负数"
} else {
    "零"
}

print(sign)    // 正数
```

单表达式分支可以写在同一行：

```yaoxiang
score = 82
grade = if score >= 60 { "及格" } else { "继续加油" }

print(grade)
```

只执行副作用、不取值时，直接写 `if` 语句即可：

```yaoxiang
age = 25
has_ticket = true

if age >= 18 and has_ticket {
    print("欢迎入场")
}
```

## 组合条件

用 `and`、`or` 组合条件，用前缀 `!` 取反：

```yaoxiang
username = "admin"
password = "123456"
is_banned = false
is_vip = true
age = 25

if username == "admin" and password == "123456" {
    print("登录成功")
}

if !is_banned {
    print("允许发言")
}

if (age >= 18 and age <= 60) or is_vip {
    print("可以参加活动")
}
```

`!` 的优先级高于 `and`，`and` 高于 `or`；括号可以明确组合顺序。

## 嵌套

`if` 内可以再写 `if`：

```yaoxiang
age = 25
has_ticket = true

if age >= 18 {
    if has_ticket {
        print("欢迎入场")
    } else {
        print("请先购票")
    }
} else {
    print("未成年人需家长陪同")
}
```

每个 `else` 与最近的尚未配对的 `if` 配对。

下一节：[`for` 循环](for.md)。
