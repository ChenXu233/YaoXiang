# YaoXiang 参考文档

> YaoXiang 目前处于 **实验验证阶段**（当前版本见
> [语言规范概览](language-spec/index.md)），标准库和 API 正在逐步完善。
>
> 标准库的**逐模块权威参考**在 [标准库参考](stdlib/index.md)，本页只做入口索引。

## 参考入口

- [错误码参考](error-code/index.md) - 诊断码总览与分类查询
- [警告码](warning-code/warning-codes.md)
- [包管理](package/index.md) - 清单、锁文件与命令
- [工具命令](check-command.md) / [format](format-command.md) / [test](test-command.md)

## 语言规范

- [语言规范概览](language-spec/index.md)
- [语法规范](language-spec/syntax.md) - 词法结构、语法规则、运算符优先级
- [类型系统](language-spec/type-system.md) - 基本类型、复合类型、泛型、trait
- [模块系统](language-spec/modules.md) - 模块定义、导入导出、作用域
- [并发模型](language-spec/concurrency.md) - 异步编程、并发原语、内存模型
- [FFI](language-spec/ffi.md) - 外部函数接口
- [标准库](language-spec/stdlib.md) - 标准库总览

## 当前状态

| 模块             | 状态      | 描述                      | 参考                               |
| ---------------- | --------- | ------------------------- | ---------------------------------- |
| `std.io`         | ✅ 已实现 | 输入输出                  | [io](stdlib/io.md)                 |
| `std.string`     | ✅ 已实现 | 字符串操作                | [string](stdlib/string.md)         |
| `std.list`       | ✅ 已实现 | 列表操作                  | [list](stdlib/list.md)             |
| `std.dict`       | ✅ 已实现 | 字典操作                  | [dict](stdlib/dict.md)             |
| `std.range`      | ✅ 已实现 | 区间与迭代器（#302）      | [range](stdlib/range.md)           |
| `std.math`       | ✅ 已实现 | 数学函数                  | [math](stdlib/math.md)             |
| `std.net`        | ✅ 已实现 | 网络操作（ureq + rustls） | [net](stdlib/net.md)               |
| `std.concurrent` | ✅ 已实现 | 并发原语                  | [concurrent](stdlib/concurrent.md) |
| `std.os`         | ✅ 已实现 | 操作系统接口              | [os](stdlib/os.md)                 |
| `std.fs`         | ✅ 已实现 | 文件系统                  | [fs](stdlib/fs.md)                 |
| `std.time`       | ✅ 已实现 | 时间与日期                | [time](stdlib/time.md)             |
| `std.convert`    | ✅ 已实现 | 类型转换                  | [convert](stdlib/convert.md)       |
| `std.result`     | ✅ 已实现 | 结果类型                  | [result](stdlib/result.md)         |
| `std.assert`     | ✅ 已实现 | 断言                      | [assert](stdlib/assert.md)         |
| `std.weak`       | ✅ 已实现 | 弱引用                    | [weak](stdlib/weak.md)             |

> `std.net` 早期是「占位实现、不发请求」，现已改为真实实现（#56）。

## 内置类型

### 原始类型

| 类型      | 描述                  | 示例            |
| --------- | --------------------- | --------------- |
| `Never`   | 零构造子（发散）      | —               |
| `Void`    | 空值/无返回值         | `()`            |
| `Bool`    | 布尔值                | `true`, `false` |
| `Int`     | 整数（= `Int64`）     | `42`, `-10`     |
| `Int8`    | 8 位整数              | `1`             |
| `Int16`   | 16 位整数             | `1`             |
| `Int32`   | 32 位整数             | `1`             |
| `Int64`   | 64 位整数             | `1`             |
| `Float`   | 浮点数（= `Float64`） | `3.14`, `-0.5`  |
| `Float32` | 32 位浮点数           | `3.14`          |
| `Float64` | 64 位浮点数           | `3.14`          |
| `Char`    | 字符                  | `'a'`, `'中'`   |
| `String`  | 字符串                | `"hello"`       |
| `Bytes`   | 原始字节              | —               |

> 这就是全部 15 个内置类型名（`()` 是 `Void` 的类型写法）。权威表与拼写规则见
> [语言规范 §2.1](language-spec/type-system.md)：**只有大写这一种拼写**，
> `int` / `i64` / `str` / `bool` 之类不是类型名。
> `DateTime` 不属内置名——`std.time` 的 `now` / `parse_time` 返回的就是
> `Int` 时间戳（裸写 `DateTime` 注解按未知类型报错）。

### 复合类型

| 类型                 | 描述         | 示例           |
| -------------------- | ------------ | -------------- |
| `Tuple(T1, T2, ...)` | 异类元素元组 | `(1, "hello")` |
| `(Args) -> Ret`      | 函数类型     | `(Int) -> Int` |

> #299：容器类型（`List(T)` / `Vec(T)` / `Array(T, N)` / `Dict(K, V)`）
> 不是内置原语——它们是泛型类型构造器，与用户自定义泛型同一待遇，
> 经由统一的泛型实例化路径处理。字面量语法（`[...]` / `{...}`）保留在核心，
> 落点由上下文注解决定。Set 已除名（#300），详见 [语言规范](language-spec/syntax.md)。
>
> 三个容器概念按长度信息归属区分：`Array(T, N)` 长度在类型中（定长）、
> `Vec(T)` 长度是运行时值（原始缓冲原语）、`List(T)` 是标准库类型
> （`{ data: Vec(T), length: Int }`，策略全在库）。

### 用户定义类型

```yaoxiang
// 记录类型（结构体）
Point: Type = { x: Float, y: Float }

// 枚举类型
Result: (T: Type, E: Type) -> Type = { ok: (T) -> Result(T, E), err: (E) -> Result(T, E) }

// 接口类型（所有字段为函数）
Callable: Type = { call: (String) -> Void }
```

## 内置函数

### 输出

```yaoxiang
print(value)           // 打印，无换行
println(value)         // 打印，有换行
```

### 转换

```yaoxiang
to_string(value)       // 转换为字符串
to_int(value)          // 转换为整数
to_float(value)        // 转换为浮点数
```

### 类型检查

```yaoxiang
typeof(value)         // 返回类型名称
is_type(value, type)  // 检查类型
```

## 关键字

| 关键字                    | 描述         |
| ------------------------- | ------------ |
| `Type`                    | 元类型       |
| `spawn`                   | 标记并作函数 |
| `spawn for`               | 并行循环     |
| `spawn {}`                | 并作块       |
| `if` / `else if` / `else` | 条件分支     |
| `match`                   | 模式匹配     |
| `while` / `for`           | 循环         |
| `return`                  | 返回值       |
| `ref`                     | 创建引用     |
| `mut`                     | 可变标记     |

## 语法速查

### 变量声明

```yaoxiang
// 不可变变量（默认）
x: Int = 42
y = 42                 // 类型推断

// 可变变量
mut count: Int = 0
count = count + 1
```

### 函数定义

```yaoxiang
// 普通函数
add: (a: Int, b: Int) -> Int = a + b

// 并作函数（自动并发）
fetch: (url: String) -> JSON spawn = HTTP.get(url).json()

// 泛型函数
identity: [T](x: T) -> T = x
```

### 控制流

```yaoxiang
// 条件
if x > 0 {
    print("positive")
} else if x < 0 {
    print("negative")
} else {
    print("zero")
}

// 模式匹配
match result {
    ok(value) -> print("success: " + value),
    err(error) -> print("error: " + error),
}

// 循环
for i in 0..10 {
    print(i)
}
```

### 错误处理

```yaoxiang
// ? 运算符传播错误
data = fetch_file(path)?
```

## 运算符优先级

| 优先级 | 运算符                                                                                                        |
| ------ | ------------------------------------------------------------------------------------------------------------- |
| 最高   | `( )` 函数调用                                                                                                |
|        | `.` 字段访问                                                                                                  |
|        | `[ ]` 索引                                                                                                    |
|        | `unary -` 一元负号                                                                                            |
|        | `* / %` 乘除取模                                                                                              |
|        | （运算符的优先级与结合性是语言固定的；`+ - * / %` `== !=` `[]` 的语义可由实现对应接口（RFC-011b）的类型重载） |
|        | `+ -` 加减                                                                                                    |
|        | `== != < > <= >=` 比较                                                                                        |
|        | `and or` 逻辑运算                                                                                             |
| 最低   | `=` 赋值                                                                                                      |

## 标准库使用示例

```yaoxiang
// 导入标准库
use std.io.{print, println}

// 列表操作
use std.list.{list_push, list_pop, list_len}

// 数学函数
use std.math.{sqrt, sin, cos, PI}

// 使用
println("Hello, YaoXiang!")
result = sqrt(16.0)  // 4.0
```

## 命令行工具

```bash
# 运行脚本
yx run hello.yx

# 构建字节码
yx build hello.yx --emit bytecode -o hello.42

# 宿主原生可执行文件（Linux x86-64 / macOS arm64 / Windows x86-64；默认 O0，引擎需启用 llvm feature）
yx build hello.yx --emit exe -o hello

# 同一原生路径以 LLVM O2 优化
yx build hello.yx --emit exe --opt-level O2 -o hello-o2

# 解释执行
yx eval 'println("Hello")'

# 查看帮助
yaoxiang --help
```

## 完整示例

```yaoxiang
use std.convert
use std.io

// 计算斐波那契数列
fib: (n: Int) -> Int = if n <= 1 {
    n
} else {
    fib(n - 1) + fib(n - 2)
}

// 主函数
main: () -> Void = {
    io.println("Fibonacci(10) = " + convert.to_string(fib(10)))
}
```

## 相关资源

- [教程](../tutorial/) - 学习 YaoXiang
- [设计文档](../explanation/) - 语言设计决策
- [GitHub](https://github.com/ChenXu233/YaoXiang)

## 贡献指南

标准库正在建设中，欢迎贡献！

1. 选择一个模块（如 `std.io`, `std.net`）
2. 在 `src/std/` 中实现函数
3. 添加文档注释
4. 提交 PR
