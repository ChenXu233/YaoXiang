---
title: 'if'
description: 'Conditional branching and if expressions'
---

# if

`if` selects the block to execute based on a condition:

```yaoxiang
temperature = 32

if temperature > 30 {
    print("天气炎热")
} else {
    print("天气舒适")
}
```

Multiple conditions are evaluated in sequence using `else if`:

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

## if is an expression

The value of `if` comes from the block value of the selected branch. The value types of all branches
must be consistent:

```yaoxiang
x = 42

sign = if x > 0 {
    "正数"
} else if x < 0 {
    "负数"
} else {
    "零"
}

print(sign)    // positive number
```

Single-expression branches can be written on the same line:

```yaoxiang
score = 82
grade = if score >= 60 { "及格" } else { "继续加油" }

print(grade)
```

When only side effects need to be performed and no value is needed, write an `if` statement
directly:

```yaoxiang
age = 25
has_ticket = true

if age >= 18 and has_ticket {
    print("欢迎入场")
}
```

## Compound conditions

Use `and` and `or` to combine conditions, and use the prefix `!` to negate a condition:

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

`!` has higher precedence than `and`, and `and` has higher precedence than `or`; parentheses can
clarify the grouping order.

## Nesting

You can write another `if` inside an `if`:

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

Each `else` pairs with the nearest `if` that has not already been paired.

Next section: [`for` loop](for.md).
