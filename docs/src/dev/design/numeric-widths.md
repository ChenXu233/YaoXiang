---
title: '数值宽度与转换设计（B1）'
description: 'B1 宽度格、显式有损转换、T2+ 溢出语义与标准库精化类型的协调设计'
---

# 数值宽度与转换设计（B1）

> 状态：设计草案。本文件是协调稿，不是 RFC 正文；语言可见规则以
> [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)、
> [RFC-011](../../rfc/accepted/011-generic-type-system.md) 的修订为准。
>
> 关联：[验证核心设计纲要](./verification.md) §1.2.1、§3.2、§9.3；
> [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md) §4、§8；
> [RFC-011c](../../rfc/draft/011c-dependently-typed-core.md) §5.8；
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md) 的阶段契约。
>
> 已确认的基线：**B1 宽度格**、**T2+ 运行时 wrap + 证明边界内 NoOverflow**、
> **默认精化类型归标准库**。尚未裁决的项集中在第 16 节。

## 1. 范围与非目标

### 1.1 范围

本设计覆盖数值类型的宽度、转换、运算符、字面量、溢出，以及它们与 IR、运行时、
FFI、证明系统的接口：

- 宽度：`Int8`、`Int16`、`Int32`、`Int64`、`Float32`、`Float64`；
- 别名：`Int` = `Int64`、`Float` = `Float64`；
- 运算符：算术、比较、位运算、移位；
- 位置：字面量、赋值、参数、返回、字段、容器元素、常量折叠、FFI；
- 编译产物：IR、字节码、解释器、AOT/LLVM；
- 验证层：精化谓词、证明义务、SMT/位向量、proof search；
- 标准库：默认精化类型、checked/wrapping 运算、证明库。

### 1.2 非目标

- 无符号整数、`Int128`：当前 SPEC 明确没有这些类型名
  （见 [类型系统参考](../../reference/language-spec/type-system.md)），本设计不新增。
- 十进制/定点/任意精度整数：不在本设计范围；如果证明层需要不回绕的数学整数，
  作为独立类型/库另立设计。
- 单位、量纲、商类型：属 L4 域库，本设计只保留宽度与精度接口。
- 宽度多态（`forall w. Int(w)`）：v1 不支持，见 §6.3。
- 运行期自动溢出 trap：已裁决不采用，见 §8。

## 2. 现状审计

### 2.1 已确认的事实

| 位置           | 当前行为                                                                                               | 证据                                            |
| -------------- | ------------------------------------------------------------------------------------------------------ | ----------------------------------------------- |
| `MonoType`     | `Int(usize)`、`Float(usize)` 承载宽度；`Int`/`Float` 别名落到 64 位                                    | `src/frontend/core/types/mono.rs`               |
| 算术结果       | `Int ⊕ Int` 返回左操作数类型；`Float ⊕ Float` 同样                                                     | `arithmetic_result_ty`                          |
| 混合 Int/Float | 结果恒为 `Float(64)`                                                                                   | `arithmetic_result_ty`                          |
| 判等           | `unify` 要求 `Int(n1)` 与 `Int(n2)` 的 `n1 == n2`                                                      | `TypeConstraintSolver::unify`                   |
| 运算符接口     | 内建标量匹配按变体比较，宽度不敏感                                                                     | `operator_interfaces`                           |
| 字面量         | 整数字面量默认 `Int(64)`；非 64 位字面量在返回/注解/实参位均被拒绝，没有期望类型传播                   | 附录 A.5                                        |
| 赋值           | 整数赋值只接受同宽度；`Int8/16/32/64 → Float32/64` 被接受（隐式 Int→Float）；Float 宽度之间不 widening | 附录 A.4                                        |
| 参数           | 整数宽度不同拒绝；`Int32 → Float64` 接受；`Float32 → Float64` 拒绝                                     | 附录 A.4                                        |
| 字段           | 只接受完全同型；`Int32 → Int64`、`Int32 → Float64` 均拒绝                                              | 附录 A.4                                        |
| 容器构造       | `Vec(T)(a)` 不检查元素类型：String 进 `Vec(Int64)`、Int64 进 `Vec(Int32)` 都通过                       | 附录 A.4                                        |
| 常量溢出/除零  | `x: Int64 = MAX; x + 1` 通过；`1 / 0` 通过；编译期不报                                                 | 附录 A.6                                        |
| `as`           | 解析通过，IR 生成报 E3005 unhandled expression                                                         | 附录 A.6                                        |
| 解释器         | `RuntimeValue::Int(i64)` 统一表示；`int_op` 用 checked 只覆盖 i64 溢出                                 | `src/backends/interpreter/executor/executor.rs` |
| `Cast` 指令    | 按运行期 type_id（Int/Float/Bool/String/Char/Void）转换，不是数值宽度转换                              | `src/backends/interpreter/executor/ops/misc.rs` |
| 精化证明       | 只有 `Refined`/evidence/规格位置进入证明管道；普通 `Int64` 不生成义务                                  | `src/frontend/core/sema/layers/predicate.rs`    |

### 2.2 已复现的泄漏（C-03）

| 场景                                      | 当前行为                         | 期望                                                                |
| ----------------------------------------- | -------------------------------- | ------------------------------------------------------------------- |
| `(a: Int32, b: Int64) -> Int32 = a + b`   | 通过                             | B1 下 `a + b` 是 `Int64`；返回 `Int32` 需显式 narrowing，否则 E1002 |
| `(a: Int32, b: Int64) -> Int64 = a + b`   | 报 E1012 found int32             | B1 下结果应为 `Int64`，通过                                         |
| `(a: Int32) -> Void = { b: Float64 = a }` | 通过                             | 显式转换，否则报错                                                  |
| 合流后的精化义务                          | 静默跳过                         | 证不出必报错（P1-03）                                               |
| `dict.new()` 的未知类型                   | IR 落 `TypeRef("?")`，check 通过 | 验证位置拒绝（P1-04）                                               |
| SMT 裸 `unsat` / Bool 证明函数            | 直接放行                         | 内核证书/证明项，否则 Unproven（P2）                                |

### 2.3 审计范围与待补

已覆盖类型检查面（附录 A）：

- 4 个 Int 宽度 × 4 个 Int 宽度、2 个 Float 宽度 × 2、Int × Float；
- 运算符 `+ - * / %`、比较、位运算、移位（代表宽度对）；
- 字面量、赋值、返回、参数、字段、容器构造、常量溢出/除零、`as`。

待补：

- IR 值类型、解释器运行期值、AOT 宽度；
- 常量折叠的溢出值（是否 wrap、在哪一层）；
- Float32 实际存储/运算精度；
- FFI 边界宽度；
- 每个位置是否进入证明系统、是否生成 `NoOverflow`/`InRange`。

附录 A 的结论是 B1 规则的 before 基线；规则表不以当前行为为依据。

## 3. 类型模型

### 3.1 宽度与别名

- 数值类型是**不同身份的具体类型**：`Int(8)`、`Int(16)`、`Int(32)`、`Int(64)`、
  `Float(32)`、`Float(64)`。
- `Int` 是 `Int64` 的别名，`Float` 是 `Float64` 的别名；别名不产生新类型。
- 没有 `Uint`、没有 `Int128`；需要更宽整数时用库类型或未来设计。
- 数值类型没有名义归属；按名字/宽度区分。

### 3.2 偏序与 join

同族宽度按值域/精度排序：

```text
Int8 < Int16 < Int32 < Int64
Float32 < Float64
```

join 规则：

| 左         | 右         | 结果                  |
| ---------- | ---------- | --------------------- |
| `Int(a)`   | `Int(b)`   | `Int(max(a,b))`       |
| `Float(a)` | `Float(b)` | `Float(max(a,b))`     |
| `Int`      | `Float`    | 无 join；要求显式转换 |

`Int ⊕ Float` 不定义隐式结果。混合算术必须显式转换，避免静默丢精度；这是 B1 与
C 式常规算术转换的分界。

### 3.3 子类型

`T ⊑ U` 只在同族向上 widening 时成立：

- `Int(a) ⊑ Int(b)` 当 `a <= b`；
- `Float(a) ⊑ Float(b)` 当 `a <= b`；
- 跨族不成立；
- narrowing 不成立，必须显式转换。

## 4. 转换

### 4.1 分类

| 类别              | 示例                                 | 隐式 | 语义                            |
| ----------------- | ------------------------------------ | ---- | ------------------------------- |
| lossless widening | `Int32 → Int64`、`Float32 → Float64` | 允许 | 插入 `Widen`                    |
| lossy narrowing   | `Int64 → Int32`、`Float64 → Float32` | 禁止 | `as` 截断/舍入，或 checked      |
| Int → Float       | `Int64 → Float64`                    | 禁止 | 可能丢精度；验证需证明/显式接受 |
| Float → Int       | `Float64 → Int64`                    | 禁止 | 截断/取整规则另定；checked 优先 |

### 4.2 转换矩阵

| 从 → 到     | 普通代码             | 验证代码                       |
| ----------- | -------------------- | ------------------------------ |
| 同族 widen  | 隐式                 | 隐式，生成 `Widen` 项          |
| 同族 narrow | 显式 `as` 或 checked | checked，或证明 `InRange`      |
| Int → Float | 显式 `to_float`/`as` | 证明可精确表示，或显式接受有损 |
| Float → Int | 显式 `as` 或 checked | checked，或证明截断语义        |

### 4.3 narrowing 的两种出口

- `x as Int32`：显式截断/回绕；普通代码可用，验证代码视为低层逃生舱，
  有损转换要单独审计。
- `to_int32_checked(x)`：返回 `Option(Int32)` 或 `Result`；调用方必须处理
  `None`；验证代码优先用这个。
- `InRange`/`FitsInt32` 精化：证明值在目标宽度范围内，允许隐式/受检转换。

现状：`as` 解析通过，但 IR 生成报 E3005 `unhandled expression`（附录 A.6）；
B1 实现时必须先把数值 cast 落成 IR 节点，否则 `as` 只是语法占位。

## 5. 字面量与常量求值

- 有期望数值类型：字面量取期望类型，做范围检查；超范围报 E4011。
- 无期望类型：整数默认 `Int64`，浮点默认 `Float64`。
- `Int32` 期望下的 `1` 是 `Int32`，不是先 `Int64` 再 narrowing。
- 浮点字面量在 `Float32` 期望下检查是否可精确表示；不可精确表示时，普通代码
  允许舍入，验证代码要求显式接受。
- 常量折叠按目标宽度求值；溢出在编译期报 E4011，不推迟到运行期。

## 6. 运算符与推断

### 6.1 结果类型

| 运算符                 | 规则                                                     |
| ---------------------- | -------------------------------------------------------- |
| 算术 `+ - * / %`       | 同族 join；两操作数 widen 到结果；结果类型不再取左操作数 |
| 比较 `== != < <= > >=` | 同族 join；结果 `Bool`                                   |
| 位运算 `&\|\^`         | 只允许 Int；结果 join                                    |
| 移位 `<< >>`           | 左操作数决定结果宽度；右操作数用 Int；移位量越界单独定义 |

整数除法截断：`/` 向零截断；`%`
是取模，结果符号跟随除数（RFC-011b）。除零常量报错，运行期报 E6001。浮点除法按 IEEE 语义。验证层按各自语义显式改写
`/` 与 `%`（§12）。

### 6.2 运算符派发

v1 采用**唯一一张内置 join 表**：

- 按操作数宽度/族查表，得到结果类型和插入的 widen；
- 不按操作数位置定型；
- 不在多个模块各写一份宽度映射；
- 未来 GAT/类型族成熟后，可把表迁到类型级 `Widen` 函数，但语义不变。

### 6.3 泛型数值

v1 只支持具体宽度 + 默认化：

- 泛型函数里的数值字面量默认 `Int64`/`Float64`；
- 需要其它宽度时显式标注；「由调用点传播」的机制未定——立即默认 `Int64` 会让单态化为 `Int32`
  的调用点在返回位与赋值位触发 narrowing，见 Q10；
- 宽度多态 `forall w. Int(w)` 与 width 约束求解留到后续设计；当前不引入
  width 变量，避免推断范围失控。

## 7. 赋值、参数、返回、字段

- 目标类型 `U`，源类型 `T`：要求 `T ⊑ U`，或显式转换。
- 否则报 E1002，文案说明“从 Int64 到 Int32 需要显式 `as` 或 checked 转换”。
- 容器元素、数组长度、FFI 参数/返回走同一规则。
- 现状 `Vec(T)(...)` 不检查元素类型（附录 A.4）；B1 必须在容器构造入口补元素类型检查，
  不能依赖构造器放行。
- 函数返回位与参数位不做隐式 narrowing；向上的 widening 允许。

## 8. 溢出：T2+

### 8.1 证明边界

证明系统只在以下位置进入：

- `Refined` 类型的约束；
- evidence 字段/构造点义务；
- 证明函数的参数、返回、函数体；
- 规格/类型族体、合约、循环不变式、终止测度。

普通 `Int64` 没有精化词，不进入证明系统。

### 8.2 边界外

- `Int(w)` 是机器整数；`+ - *` 按 2^w 回绕；
- 不自动插运行时 trap；
- 不生成 `NoOverflow` VC；
- 常量折叠能在编译期判定的溢出报 E4011；
- `checked_*` 返回 `Option`，`wrapping_*` 显式声明回绕。

### 8.3 边界内

- 精化/规格里的算术按数学整数解释；
- 当算术进入证明目标时，按需生成 `NoOverflow` 侧条件；
- narrowing 生成 `InRange`；
- 证不出是编译错误（E4023/E2031 一类），不是运行时错误；
- 显式 `Wrapping`/位向量模式不生成 `NoOverflow`，按 `bvadd`/`bvmul` 解释。

“按需”指证明目标/符号执行真正用到该算术时才生成，不是函数体里每个 `+` 都生成。

### 8.4 运行时表示

v1 建议采用**规范 i64 + 宽度语义**（见 Q6）：

- 解释器的 `RuntimeValue::Int(i64)` 保留，但每个 `Int(w)` 值在类型边界上必须
  在 `w` 范围内；
- 运算/赋值/cast 按宽度回绕：截断到 `w`
  位后有符号类型做符号扩展（只做 mask 会把负数变成巨大的正数）；
- 调试断言与测试钉住“每个 `Int(w)` 值在范围内”；
- AOT/LLVM 的整数宽度必须与类型层一致，或显式证明等价；
- 若后续需要值级宽度表示，另立设计，不在本设计里混用两套表示。

## 9. 编译器与标准库边界

### 9.1 核心/编译器

只保留机制：

- 数值类型与宽度、join、cast、wrap 运行时语义；
- 字面量范围检查、常量折叠；
- 精化类型检查、VC 生成、内核；
- 注册式验证前导的查表机制。

编译器不知道 `Positive`、`Money`、`NoOverflow` 的业务含义。

### 9.2 标准库

默认精化类型、checked/wrapping 运算、证明引理都在 `std.int`：

```yaoxiang
Positive: (x: Int64) -> Type = { x > 0 }
NonNegative: (x: Int64) -> Type = { x >= 0 }
NonZero: (x: Int64) -> Type = { x != 0 }

FitsInt32: (x: Int64) -> Type = {
    x >= -2147483648 and x <= 2147483647
}
```

`NoOverflow` 也放标准库。它的定义需要“不回绕”的算术基础；v1 采用位向量公式：
有符号加法溢出可用补码判断，`result = a + b` 是 wrap 后的结果：

```text
overflow(a, b) = ((a ^ result) & (b ^ result)) < 0
NoOverflowAdd(a, b) = !overflow(a, b)
```

Int8/16/32 可以先 widen 到 Int64 再做范围判断；Int64 用位向量公式。乘法溢出公式
更复杂，`NoOverflowMul64` 可先登记为库引理/后续设计，不在 v1 假装覆盖。

### 9.3 注册式验证前导

std 导出固定名字/签名的谓词表：

- `NoOverflowAdd8/16/32/64`、`NoOverflowSub8/16/32/64`、`NoOverflowMul8/16/32/64`；
- `FitsInt8/16/32`（源类型 `Int64`）；
- `FitsFloat32`（源类型 `Float64`）。

编译器在证明上下文里遇到算术时，按“结果宽度 + 运算符”查表，生成对应谓词的应用。
名字和签名是稳定契约（全限定名，别名不改变身份）；std 负责定义和引理；验证模式
没有加载前导时直接报错，不静默跳过。

### 9.4 证明库

`@std/int` 提供引理：

```text
no_overflow_add32_of_le: ...
fits_int32_of_bounds: ...
add_comm: ...
```

引理由内核检查；编译器不硬编码证明。

## 10. IR、字节码、解释器、AOT

- IR 值类型保留 `Int(w)`/`Float(w)`；
- 插入显式 `Widen`/`Narrow`/`IntToFloat`/`FloatToInt` 节点；
- 现有 `Cast` 指令只做运行期 type_id 转换，不是数值宽度转换；需要新的数值 cast
  语义或新指令；
- 解释器统一 i64 表示时，每个类型边界按宽度回绕并做符号扩展（§8.4）；
- AOT/LLVM 逐点核实整数宽度：i8/i16/i32/i64 与类型层一致，或显式证明等价；
- FFI 按 C ABI 精确映射，边界显式转换。

## 11. FFI 与 std

- C `int` → `Int32`、`long` → `Int64`、`float` → `Float32`、`double` → `Float64`；
- FFI 参数/返回不做隐式 narrowing/widening；边界用显式转换；
- `std.int` 提供 `checked_*`、`wrapping_*`、转换函数与精化类型；
- 标准库自身的规格与引理走验证层，不靠编译器特判。

## 12. 验证层交互

- 证明边界内，算术按数学整数解释；`NoOverflow` 作为侧条件；
- 证明边界外，机器整数 wrap，无 VC；
- 位向量模式用于显式 `Wrapping` 或需要模运算的规格；
- SMT/搜索：区间分析先 discharge 简单情况；复杂情况走线性算术/位向量；
- 证不出是 `Unproven`，诊断带命题、原因、位置；
- `Proved` 的唯一出口是内核；producer 只交候选。

- SMT 编码逐运算符与语言求值语义保真：同一批取值分别经编译期求值与 SMT 求值，结果必须相同；语义不一致的运算符不翻译，含它的义务返回
  `Unproven`（RFC-027 §8.3）。`/` 与 `%` 对负操作数与 SMT-LIB 的 `div`、`mod`
  都不同，属于必须显式改写的运算符。

## 13. 诊断

| 场景                                     | 码位                              |
| ---------------------------------------- | --------------------------------- |
| 宽度不匹配/隐式 narrowing                | E1002                             |
| 字面量/常量溢出                          | E4011                             |
| 证明边界内 `NoOverflow`/`InRange` 证不出 | E4023（一般）或 E2031（精化通道） |
| 除零（常量）                             | E4010                             |
| 除零（运行期）                           | E6001                             |

不新增码位；如果实现发现需要专用码，按 RFC-013 登记后另立条目。

## 14. 迁移与基线

- 同宽度代码行为不变；
- 混合宽度代码按 B1 可能变失败或结果类型改变；逐条分类为“修 bug”或“预期破坏”；
- 语料差分与 IR 快照同提交再生，人工 review diff；
- `Int`/`Float` 别名保持 64 位，不改变现有默认；
- 普通代码不生成 `NoOverflow` VC；验证代码新增义务，需在迁移表登记。

## 15. 覆盖矩阵与验收

覆盖矩阵的行/列：

- 行：`Int8/16/32/64`、`Float32/64`、Int×Float；
- 列：字面量、`+ - * / %`、比较、位运算、移位、赋值、参数、返回、字段、常量折叠、
  IR、解释器、AOT、FFI、精化谓词、`NoOverflow`、`InRange`、checked/wrapping。

每个格子必须写“规则 + 测试 + 门禁”；没有规则/测试的格子显式登记“不支持”。
B1 的验收不是“加法能过”，而是矩阵闭合。

## 16. 开放问题与待裁决

| #   | 问题                         | 选项                                                                                       | 建议                                   |
| --- | ---------------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------- |
| Q1  | Int↔Float 是否显式           | 显式 / 隐式转 Float64                                                                      | 显式                                   |
| Q2  | narrowing 出口               | 仅 `as` / 仅 checked / 两者                                                                | 两者                                   |
| Q3  | 泛型数值                     | 具体宽度 v1 / 宽度多态                                                                     | 具体宽度 v1                            |
| Q4  | `NoOverflowMul64`            | 位向量公式 / 库引理 / MathInt                                                              | 库引理起步，后续补                     |
| Q5  | 普通代码溢出                 | 无 VC / 可选 lint / 默认 error                                                             | 无 VC + 可选 lint                      |
| Q6  | 运行时表示                   | 规范 i64 + mask / 值级宽度                                                                 | 规范 i64 + mask（v1）                  |
| Q7  | 移位越界                     | 截断 / 报错 / checked                                                                      | 待定                                   |
| Q8  | `as` 浮点→整数               | 截断 / 舍入 / checked                                                                      | checked 优先，`as` 截断                |
| Q9  | 整数 `/`、`%` 的负操作数语义 | 都向零截断 / 都向下取整 / 维持现状（`/` 向零截断、`%` 结果符号跟随除数，整除恒等式不成立） | 已裁决：维持现状并写入语言参考（§6.1） |
| Q10 | 泛型上下文的数值字面量       | 立即默认 `Int64` / 单态化后按期望类型定型                                                  | 待裁决（§6.3）                         |

## 附录 A：现状探测表

### A.1 方法

- 探测日期 2026-12-11；代码基线 `935df4612`；命令
  `target/debug/yaoxiang-rs.exe check --json --no-progress <file>`。
- 每个探测是一个最小 `.yx` 文件；探针文件只落本机临时目录，不入库；下表是结果本身。
- 共 626 条：555 条主矩阵（宽度对 × 运算符 / 位置 / 字面量）+
  71 条补充（赋值、注解、实参、容器、常量）。
- 结果类型的读法：把期望类型写成无关类型（如 `Bool`），从 E1012 的
  `found '<type>'` 读实际类型；`OK` 表示探测按该期望类型通过。
- 这是“当前行为”的审计，不是规范；规范以本文第 3–8 节为准。

### A.2 `+` 的结果类型

| 左 \ 右 | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| ------- | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8    | int8    | int8    | int8    | int8    | float64 | float64 |
| Int16   | int16   | int16   | int16   | int16   | float64 | float64 |
| Int32   | int32   | int32   | int32   | int32   | float64 | float64 |
| Int64   | int64   | int64   | int64   | int64   | float64 | float64 |
| Float32 | float64 | float64 | float64 | float64 | float32 | float32 |
| Float64 | float64 | float64 | float64 | float64 | float64 | float64 |

同族算术取左操作数；Int×Float 恒为 `Float64`；`Float32` 在右操作数时也退回左操作数。

### A.3 运算符结果（代表宽度对）

| 宽度对           | `+ - * / %` | `& \| ^` | `<< >>` | `< ==` |
| ---------------- | ----------- | -------- | ------- | ------ |
| Int32, Int32     | int32       | int32    | int32   | bool   |
| Int32, Int64     | int32       | int32    | int32   | E1002  |
| Int64, Int32     | int64       | int64    | int64   | E1002  |
| Int64, Int64     | int64       | int64    | int64   | bool   |
| Float32, Float32 | float32     | 未测     | 未测    | bool   |
| Float32, Float64 | float32     | 未测     | 未测    | E1002  |
| Float64, Float32 | float64     | 未测     | 未测    | E1002  |
| Int32, Float64   | float64     | 未测     | 未测    | E1002  |
| Float64, Int32   | float64     | 未测     | 未测    | E1002  |

比较在同族同宽度下为 `Bool`；混合 Int 宽度或 Int/Float 比较均 E1002。

### A.4 位置

**返回位**（6×6；非对角线给出 E1012 的 `found`，即没有隐式转换）：

| 源 \ 目标 | Int8    | Int16   | Int32   | Int64   | Float32 | Float64 |
| --------- | ------- | ------- | ------- | ------- | ------- | ------- |
| Int8      | OK      | int8    | int8    | int8    | int8    | int8    |
| Int16     | int16   | OK      | int16   | int16   | int16   | int16   |
| Int32     | int32   | int32   | OK      | int32   | int32   | int32   |
| Int64     | int64   | int64   | int64   | OK      | int64   | int64   |
| Float32   | float32 | float32 | float32 | float32 | OK      | float32 |
| Float64   | float64 | float64 | float64 | float64 | float64 | OK      |

**赋值位**（`x: 目标 = 源值`）：

| 源 \ 目标 | Int8  | Int16 | Int32 | Int64 | Float32 | Float64 |
| --------- | ----- | ----- | ----- | ----- | ------- | ------- |
| Int8      | OK    | E1002 | E1002 | E1002 | OK      | OK      |
| Int16     | E1002 | OK    | E1002 | E1002 | OK      | OK      |
| Int32     | E1002 | E1002 | OK    | E1002 | OK      | OK      |
| Int64     | E1002 | E1002 | E1002 | OK    | OK      | OK      |
| Float32   | E1002 | E1002 | E1002 | E1002 | OK      | E1002   |
| Float64   | E1002 | E1002 | E1002 | E1002 | E1002   | OK      |

整数宽度之间没有隐式 widening；Int→Float 的赋值反而被接受；Float 宽度之间不 widening。

**参数 / 字段 / 容器**（代表转换）：

| 转换              | 返回    | 赋值  | 参数  | 字段  | `Vec(T)(v)` |
| ----------------- | ------- | ----- | ----- | ----- | ----------- |
| Int32 → Int64     | int32   | E1002 | E1002 | E1002 | OK          |
| Int64 → Int32     | int64   | E1002 | E1002 | E1002 | OK          |
| Int32 → Float64   | int32   | OK    | OK    | E1002 | OK          |
| Float32 → Float64 | float32 | E1002 | E1002 | E1002 | OK          |
| Float64 → Float32 | float64 | E1002 | E1002 | E1002 | OK          |

容器构造没有元素类型检查：`String` 进 `Vec(Int64)`、`Int64` 进 `Vec(Int32)`
都通过；`[1, 2]` 在 `Vec(Int32)` 期望下被推断为 `Vec(Int64)`。

### A.5 字面量

| 期望类型                      | 返回位              | 注解位              | 实参位              |
| ----------------------------- | ------------------- | ------------------- | ------------------- |
| `Int8 = 127`                  | E1002 found int64   | E1002 found int64   | E1002 found int64   |
| `Int16 = 32767`               | E1002 found int64   | E1002 found int64   | E1002 found int64   |
| `Int32 = 2147483647`          | E1002 found int64   | E1002 found int64   | E1002 found int64   |
| `Int64 = 9223372036854775807` | OK                  | OK                  | OK                  |
| `Float32 = 1.5`               | E1002 found float64 | E1002 found float64 | E1002 found float64 |
| `Float64 = 1.5`               | OK                  | OK                  | OK                  |
| `Int = 1`                     | OK                  | —                   | —                   |
| `Float = 1.5`                 | OK                  | —                   | —                   |

字面量只认 `Int64`/`Float64`；没有期望类型传播，也没有按宽度做范围检查。

### A.6 特殊探测

| 探测                                     | 当前结果                                         |
| ---------------------------------------- | ------------------------------------------------ |
| `x: Int64 = MAX; x + 1`                  | 通过；编译期不报溢出                             |
| `1 / 0`（`Int64`）                       | 通过；编译期不报除零                             |
| `2147483647 + 1`（无注解）               | 推断 `Int64`，不是 `Int32` 溢出探测              |
| `a: Int32 << b: Int64`                   | 结果 `Int32`                                     |
| `a: Int64 << b: Int32`                   | 结果 `Int64`                                     |
| `a as Int32` / `as Int64` / `as Float64` | 解析通过，IR 生成报 E3005 `unhandled expression` |
| `Float32 + Float64`                      | 结果 `Float32`（左操作数）                       |
| `Int32 < Int64`                          | E1002                                            |

### A.7 结论

当前实现不是 B1，也不是统一的“左操作数”规则：

1. 同族算术取左操作数；Int×Float 恒为 `Float64`；
2. 返回/字段只接受完全同型；赋值/参数接受 Int→Float，但不接受整数 widening；
3. Float 宽度之间不 widening（`Float32 → Float64` 也拒绝）；
4. 字面量只认 64 位，没有期望类型传播；
5. `Vec(T)(...)` 不检查元素类型，是一个独立的类型漏洞；
6. Int64 常量溢出/除零编译期不报；
7. `as` 语法存在但 IR 未实现。

这些是 B1 规则的 before 基线；规则表不能以当前行为为依据。

### A.8 待补

- IR 值类型、解释器运行期值、AOT 宽度；
- 常量折叠的溢出值（是否 wrap、在哪一层）；
- Float32 实际存储/运算精度；
- FFI 边界宽度；
- 容器构造函数的类型检查缺口。

## 附录 B：宽度/join 矩阵

| 左 \ 右 | Int8  | Int16 | Int32 | Int64 | Float32 | Float64 |
| ------- | ----- | ----- | ----- | ----- | ------- | ------- |
| Int8    | Int8  | Int16 | Int32 | Int64 | 报错    | 报错    |
| Int16   | Int16 | Int16 | Int32 | Int64 | 报错    | 报错    |
| Int32   | Int32 | Int32 | Int32 | Int64 | 报错    | 报错    |
| Int64   | Int64 | Int64 | Int64 | Int64 | 报错    | 报错    |
| Float32 | 报错  | 报错  | 报错  | 报错  | Float32 | Float64 |
| Float64 | 报错  | 报错  | 报错  | 报错  | Float64 | Float64 |

## 附录 C：std.int 谓词签名（草案）

```text
Positive: (x: Int64) -> Type
NonNegative: (x: Int64) -> Type
NonZero: (x: Int64) -> Type
FitsInt8: (x: Int64) -> Type
FitsInt16: (x: Int64) -> Type
FitsInt32: (x: Int64) -> Type
FitsFloat32: (x: Float64) -> Type
NoOverflowAdd8/16/32/64: (a: Intw, b: Intw) -> Type
NoOverflowSub8/16/32/64: (a: Intw, b: Intw) -> Type
NoOverflowMul8/16/32/64: (a: Intw, b: Intw) -> Type
```

签名在实现轮按实际类型参数/宽度参数调整；名字与全限定身份保持稳定。
