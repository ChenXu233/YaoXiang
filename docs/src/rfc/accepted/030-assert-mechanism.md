---
title: 'RFC-030: assert 断言机制'
status: '已接受'
author: '晨煦'
created: '2026-06-15'
updated: '2026-07-14'
decision:
  'assert 与 Assert 一体两面，dispatch 自动分派。6 Phase 全部实现（#157-#162 已关闭）。std.assert
  模块统一注册（#169 已关闭），assert native 函数 + Assert/IsTrue 类型族同路径。'
issue: '#97'
issues_impl:
  - '#155'
  - '#157'
  - '#158'
  - '#159'
  - '#160'
  - '#161'
  - '#162'
  - '#169'
---

# RFC-030: assert 断言机制

## 摘要

为 YaoXiang 引入 `assert` 断言机制，用于测试、前置条件检查和运行时 panic。`assert` 和编译期精化类型
`Assert(C)`（见 RFC-011
§4.3）是**同一个精化原语的两面**——由 dispatch 按"谓词自由变量编译期是否可及"自动分派为编译期证明或运行时检查。`assert(false, "msg")`
等同于 `raise`，不需要单独的 `throw`/`raise` 关键字。

## 动机

### 为什么需要这个特性？

当前 YaoXiang 的 E2E 测试只能通过 `if` + `io.println` + `return` 模拟断言：

```yaoxiang
val = some_func()
if val != 42 {
    io.println("FAIL: expected 42")
    return
}
```

这种写法存在三个问题：

1. **样板代码多**：每个断言需要 4 行，测试文件膨胀
2. **错误信息弱**：手动拼接字符串，缺少源码位置
3. **不可组合**：无法批量注册断言、无法作为参数传递给测试框架

### 设计原则

`assert` 是 YaoXiang 唯一的用户态 panic 机制。`assert(false, "msg")` 等同于 `raise`，不需要单独的
`throw`/`raise` 关键字。`assert` 函数本身就是 `if raise` 的最佳封装。

**不引入新关键字，不引入新语法。一切皆函数调用。**

## 设计：native 函数

以 native 函数实现 `assert`，不引入新关键字。

```yaoxiang
use std.assert.assert

main: () -> Void = {
    assert(1 + 1 == 2, "math is broken")
    assert(get_name() == "YaoXiang", "name mismatch")
}
```

### 重载签名

`assert` 有两个重载：

```
// 核心签名：assert 是 Assert 的值宇宙引入子
assert: (cond: Bool, ?msg: String | Error) -> Assert(IsTrue(cond))
//                                       ^^^^^^^^^^^^^^^^^^^^^^^^
//                                       返回精化类型，不是 ()
//
// IsTrue: Bool -> Type 是真值到类型的桥：
//   IsTrue(true)  = Void   (⊤，程序继续)
//   IsTrue(false) = Never  (⊥，发散/编译错误)
```

`assert` 的实际行为由 dispatch 分派决定：

- 所有自由变量编译期已知 → **CompileTime**：编译器求值 cond，true → 擦除为 Void，false
  → 编译错误（Never 不可居留）
- 存在运行时自由变量 → **Runtime**：插入 check，向流敏感假设集 Γ 注入精化事实

可选消息 `?msg` 和 Result 重载（见下方）作为运行时 raise 载荷保留。

#### 重载 1：条件断言 `(Bool, ?String | Error)`

`Bool` + 可选消息。消息可以是 `String` 或 `Error` 值：

```yaoxiang
assert(1 + 1 == 2)                    // 无消息，默认 panic 信息
assert(1 + 1 == 2, "math is broken")   // 字符串消息
assert(x > 0, my_error)                // 直接抛 Error 值
```

`assert(false, "msg")` 是 YaoXiang 的 `raise`/`throw` 等价体——不需要单独关键字。

#### 重载 2：Result 断言 `(Result)`

单个 `Result` 参数，自动检查是否 `Err`：

### 运行时行为

1. 评估第一个参数 `condition: Bool`
2. 若为 `true`，返回 `Unit`
3. 若为 `false`，触发运行时 panic：
   - 输出 `message` 内容（如果有）
   - 输出调用栈（debug 模式下）
   - 终止当前执行

#### 各重载的失败行为

| 签名                       | 失败时行为             |
| -------------------------- | ---------------------- |
| `assert(false)`            | 默认 panic 信息        |
| `assert(false, "msg")`     | 输出字符串消息后 panic |
| `assert(false, error_val)` | 抛 Error 值            |
| `assert(Err(x))`           | 提取 Err 内容并 panic  |

### 与编译期 Assert 的关系

`assert` 和 `Assert`
是**同一个精化原语的两面**——由 dispatch 分派管道按"谓词自由变量编译期是否可及"自动选择：

| 条件                   | 分派                   | 行为                                                    |
| ---------------------- | ---------------------- | ------------------------------------------------------- |
| 所有自由变量编译期已知 | CompileTime → 证明管道 | Proved → 擦除，Disproved → 编译错误，Unknown → 要求证明 |
| 存在运行时自由变量     | Runtime → 插入 check   | Bool 检查 + 向流敏感假设集 Γ 注入精化事实               |

```yaoxiang
use std.assert

# 编译期已知（泛型参数）—— 走 CompileTime，零运行时开销
Array: (T: Type, N: Int) -> Type = {
    data: Array(T, N),
    length: assert.Assert(N > 0),   # N 是泛型参数，编译期求值
}

# 运行时值 —— 走 Runtime，插入 Bool 检查
x = read_int()
assert.assert(x > 0, "expected positive")  # 运行时 check
```

### 实现

`assert` 作为 `std.assert` 的 native 函数注册；`Assert` / `IsTrue` 作为同一模块的类型族提供。
运行时失败使用 `E6005`，诊断包含源码位置和调用栈。

## 附录 B：设计决策记录

| 决策                              | 决定                                                                      | 日期       | 记录人 |
| --------------------------------- | ------------------------------------------------------------------------- | ---------- | ------ |
| assert 的形态                     | `assert` 函数与 `Assert` 精化类型是同一原语的两面，由 dispatch 自动分派   | 2026-07-12 | 晨煦   |
| message 是否可选                  | **是**：`assert(cond, ?msg)`，String 或 Error                             | 2026-07-11 | 晨煦   |
| 是否需要 assert_eq 等变体         | **不需要**。YAGNI，等测试框架再说                                         | 2026-07-11 | 晨煦   |
| 是否需要单独的 raise/throw 关键字 | **不需要**。`assert(false, msg)` 等价于 raise                             | 2026-07-11 | 晨煦   |
| assert 和 Assert 的关系           | **一体两面**。`assert: (Bool) -> Assert(IsTrue(cond))`，dispatch 自动分派 | 2026-07-12 | 晨煦   |

## 参考文献

- [RFC-007: 函数定义语法统一方案](007-function-syntax-unification.md) — `name: type = value` 模型
- [RFC-010: 统一类型语法](010-unified-type-syntax.md) — 类型系统基础
- [RFC-011: 泛型系统设计 §4.3](011-generic-type-system.md) — 编译期验证与 `Assert(C)`
  条件类型
- [RFC-026: FFI 核心机制](026-ffi-core-mechanism.md) — native 函数注册机制
- [RFC-027: 编译期谓词与统一静态验证](027-compile-time-evaluation-types.md) — 编译期求值系统
