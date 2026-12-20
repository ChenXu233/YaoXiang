---
title: '控制流'
description: '条件、循环与模式匹配的共同规则'
---

# 控制流

YaoXiang 的控制流结构都可以作为表达式产生值：

| 结构                    | 用途                                       |
| ----------------------- | ------------------------------------------ |
| [`if`](if-elif-else.md) | 按条件选择分支                             |
| [`for`](for.md)         | 遍历范围或集合                             |
| [`while`](while.md)     | 按条件重复执行，支持 `break` 与 `continue` |
| [`match`](match.md)     | 按值的结构分支                             |

```yaoxiang
score = 72

status = if score >= 60 { "及格" } else { "继续加油" }
print(status)

for i in 0..3 {
    print(i)
}

mut n = 3
while n > 0 {
    print(n)
    n = n - 1
}
```

各结构共享一条求值规则：`{}` 块的值来自最后一个表达式。若分支需要提前退出函数，用 `return`。
