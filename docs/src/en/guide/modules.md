---
title: 'Module System'
description: 'use imports, module definitions, and directory organization'
---

# Module System

A `.yx` file is a module. `use` brings bindings from another module into the current scope. See the
[Module System Specification](../reference/language-spec/modules.md) for design decisions.

## Getting Started in 60 Seconds

```yaoxiang
use std.io
use std.math.{sqrt}

// Import the entire module: access it through the module name
io.println("hello")

// Import specific items: use their names directly
result = sqrt(16.0)
```

## Four Ways to Import

### 1. Importing an Entire Module

```yaoxiang
use std.io

io.println("用 io. 前缀访问")
io.print("print 和 println 都在 std.io 里")
```

`use std.io` binds the namespace `io`; members are accessed through the `io.` prefix.

### 2. Importing Only Specific Items

Names listed in braces are bound directly to the current scope:

```yaoxiang
use std.math.{sqrt, sin, cos}

print(sqrt(16.0))
print(sin(0.0))
```

### 3. Item Aliases

To rename an item, place the alias inside braces:

```yaoxiang
use std.io.{print as say}

say("用 say 代替 print")
```

### 4. Module Aliases

To give an entire module an alias, place it after the module name:

<!-- docs-example: skip -->

```yaoxiang
use helper as h

main = () => {
    h.shout("通过 h 访问 helper")
}
```

Standard library modules can be imported directly as namespaces, or you can import the functions you
need as individual items:

```yaoxiang
use std.math.{sqrt}
use std.string as str
```

## Organizing Modules in Directories

### Directory Entry Point

The entry file for a directory module is called `mod.yx`:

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

Both `helper.yx` and `helper/mod.yx` can serve as the `helper` module. Use `mod.yx` as the entry
point for directory modules.

### Module Example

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

## Exports

All top-level bindings in a module can be imported. The language has no visibility modifiers such as
`pub`.

```yaoxiang
// src/helper/mod.yx
plain: () -> String = "顶层绑定可被导入"
```

Names needed only within a module should be placed in the scope of a function or block.

## Methods

Methods are explicitly defined on a type, with the receiver as the first parameter:

```yaoxiang
use std.math

Point: Type = { x: Float, y: Float }

Point.distance: (self: &Point, other: &Point) -> Float = {
    dx = self.x - other.x
    dy = self.y - other.y
    math.sqrt(dx * dx + dy * dy)
}
```

## Quick Reference

| Syntax                      | Effect                               |
| --------------------------- | ------------------------------------ |
| `use std.io`                | Namespace `io`, accessed with `io.x` |
| `use std.math.{sqrt}`       | Use `sqrt` directly                  |
| `use std.io.{print as say}` | Use `say` directly                   |
| `use helper as h`           | Namespace `h`, accessed with `h.x`   |

Continue reading about [Package Management](packaging.md) or the
[Module System Specification](../reference/language-spec/modules.md).
