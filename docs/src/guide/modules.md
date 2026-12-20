---
title: '模块系统'
description: 'use 导入、模块定义与目录组织'
---

# 模块系统

一个 `.yx` 文件就是一个模块。`use`
把另一个模块的绑定引入当前作用域。设计裁定见[模块系统规范](../reference/language-spec/modules.md)。

## 60 秒上手

```yaoxiang
use std.io
use std.math.{sqrt}

// 导入整个模块：通过模块名访问
io.println("hello")

// 导入指定条目：直接使用名字
result = sqrt(16.0)
```

## 导入的四种写法

### 1. 导入整个模块

```yaoxiang
use std.io

io.println("用 io. 前缀访问")
io.print("print 和 println 都在 std.io 里")
```

`use std.io` 绑定命名空间 `io`，成员通过 `io.` 前缀访问。

### 2. 只导入指定条目

花括号里列出的名字直接绑定到当前作用域：

```yaoxiang
use std.math.{sqrt, sin, cos}

print(sqrt(16.0))
print(sin(0.0))
```

### 3. 条目别名

重命名写在花括号里面：

```yaoxiang
use std.io.{print as say}

say("用 say 代替 print")
```

### 4. 模块别名

给整个模块起别名，用在模块名之后：

<!-- docs-example: skip -->

```yaoxiang
use helper as h

main = () => {
    h.shout("通过 h 访问 helper")
}
```

标准库模块可以直接使用命名空间导入，或按条目导入需要的函数：

```yaoxiang
use std.math.{sqrt}
use std.string as str
```

## 模块的目录组织

### 目录入口

目录模块的入口文件叫 `mod.yx`：

```text
src/
├── main.yx
├── math/
│   ├── mod.yx       ← 模块 math
│   └── vector.yx    ← 模块 math.vector
└── utils/
    ├── mod.yx       ← 模块 utils
    └── string.yx    ← 模块 utils.string
```

`helper.yx` 和 `helper/mod.yx` 都能承载模块 `helper`。目录模块请使用 `mod.yx` 作为入口。

### 模块示例

<!-- docs-example: skip -->

```yaoxiang
// src/helper/mod.yx
use std.io

shout: (msg: String) -> Void = {
    io.print(msg)
}

label: () -> String = "src/helper/mod.yx"
```

<!-- docs-example: skip -->

```yaoxiang
// src/main.yx
use std.io
use helper

main = () => {
    io.print(helper.label())
    helper.shout("跨模块调用成功")
}
```

## 导出

模块的所有顶层绑定都可以被导入。语言没有 `pub` 之类的可见性修饰符。

```yaoxiang
// src/helper/mod.yx
plain: () -> String = "顶层绑定可被导入"
```

需要只在模块内部使用的名字，把它放在函数或块的作用域里。

## 方法

方法显式定义在类型上，第一个参数是接收者：

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

Point.distance: (self: &Point, other: &Point) -> Float = {
    dx = self.x - other.x
    dy = self.y - other.y
    math.sqrt(dx * dx + dy * dy)
}
```

## 速查

| 写法                        | 效果                          |
| --------------------------- | ----------------------------- |
| `use std.io`                | 命名空间 `io`，用 `io.x` 访问 |
| `use std.math.{sqrt}`       | 直接使用 `sqrt`               |
| `use std.io.{print as say}` | 直接使用 `say`                |
| `use helper as h`           | 命名空间 `h`，用 `h.x` 访问   |

继续阅读[包管理系统](packaging.md)或[模块系统规范](../reference/language-spec/modules.md)。
