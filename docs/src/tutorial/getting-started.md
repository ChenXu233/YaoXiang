---
title: '快速入门'
description: '安装 YaoXiang，运行第一个程序，认识核心语法'
---

# 快速入门

## 安装

从 [GitHub Releases](https://github.com/ChenXu233/YaoXiang/releases)
下载对应平台的安装包，或运行安装脚本。完整步骤见[安装指南](../guide/installation.md)。

安装后检查版本：

```sh
yx --version
```

## 第一个程序

创建 hello.yx：

```yaoxiang
use std.io

io.println("Hello, YaoXiang!")
```

运行：

```sh
yx run hello.yx
```

输出：

```text
Hello, YaoXiang!
```

没有 yaoxiang.toml 的单文件按脚本执行，顶层语句依次运行。项目程序以 `main` 为入口：

```yaoxiang
use std.io

main: () -> Void = {
    io.println("Hello, YaoXiang!")
}
```

## 变量

用 `name = value` 声明绑定，需要注明类型时写 `name: Type = value`。绑定默认只读；需要重新赋值时用
`mut` 声明：

```yaoxiang
x = 42
name = "YaoXiang"
ratio: Float = 0.5

mut count = 0
count = count + 1
```

## 函数

函数是一个带类型的绑定。单表达式函数直接给出返回值；块函数以尾表达式作为返回值，`return`
用于提前返回：

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1
    }
    n * factorial(n - 1)
}
```

## 类型

记录、枚举、接口和泛型都使用统一的 `name: Type = ...` 语法：

```yaoxiang
Point: Type = { x: Float, y: Float }

p = Point(x=3.0, y=4.0)
print(p.x)
```

## 控制流

`if`、`match` 和块都是表达式，可以直接产生值：

```yaoxiang
score = 82
grade = if score >= 60 { "及格" } else { "继续加油" }

for i in 0..3 {
    print(i)
}
```

## 列表和字典

```yaoxiang
use std.list

numbers = [1, 2, 3, 4]
print(list.len(numbers))

scores = {"Alice": 90, "Bob": 85}
print(scores["Alice"])
```

## 模式匹配

`match` 按值的形状分支，并检查所有情况是否覆盖：

```yaoxiang
use std.result

r: Result(Int, String) = Result(Int, String).ok(42)

message = match r {
    ok(value) -> f"成功：{value}",
    err(error) -> f"失败：{error}",
}
print(message)
```

## 并发

`spawn` 块中的表达式并行求值，整个块等待所有结果：

```yaoxiang
twice: (x: Int) -> Int = x * 2

result = spawn {
    a = twice(20)
    b = twice(22)
    a + b
}
print(result)    // 84
```

## 模块

用 `use` 导入标准库模块，再通过模块名访问其中的绑定：

```yaoxiang
use std.io
use std.string

io.println(string.upper("yaoxiang"))
```

模块路径、别名和目录约定见[模块系统指南](../guide/modules.md)。

## 下一步

- [变量与声明](basics/variables/index.md)
- [函数](basics/functions/index.md)
- [语言规范](../reference/language-spec/index.md)
- [语法速查](../guide/language-overview.md)
