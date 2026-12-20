---
title: 'RFC-027：编译期谓词与统一静态验证'
status: '已接受'
author: '晨煦'
created: '2026-06-07'
updated: '2026-12-12'
impl_status: 'in-progress'
impl_percent: 40
issue_number: 90
issue_url: 'https://github.com/ChenXu233/YaoXiang/issues/90'

issue: '#90'
---

# RFC-027：编译期谓词与统一静态验证

> **参考**:
>
> - [RFC-009: 所有权模型](009-ownership-model.md)
> - [RFC-010: 统一类型语法 - name: type = value 模型](010-unified-type-syntax.md)
> - [RFC-011: 泛型系统设计](011-generic-type-system.md)
> - [RFC-024：基于 spawn 块的并发模型](024-concurrency-model.md)
>
> **取代**：[RFC-022: 霍尔逻辑静态验证支持（规约注释与规约类型）](../deprecated/022-hoare-logic-static-verification.md)

## 摘要

本文提出为 YaoXiang 引入**编译期谓词**作为一等公民，将所有编译期静态验证统一为一条**证明管道**。编译期谓词不是外挂的规约注释——它就是函数。一个返回 Type 的函数，可在类型位置使用，编译器在编译期调用它并检查返回值。类型即命题，编译期求值即证明。

**核心论点**：类型检查在编译期唯一的工作就是构造和验证证明项。类型等式、令牌冲突、依赖类型归约、
编译期谓词求值、霍尔逻辑蕴含——全部是编译期证明管道中的不同类型检查，共享同一条管道、同一个证明
内核 `Kernel::check`。证明项与命题都住在同一套**统一项世界**（RFC-039）；命题由**逻辑签名**
`LogicSignature` 赋予意义；证明项以 core proof term 表示，外部 lemma / 公理库以**证书**
`Certificate` 编码；两种形态相对签名而言，只由内核按签名的规则验证。SMT 求解器、tactic、proof
search 都是**不可信的 certificate producer**：它们只负责找
证书，`unsat` 不是 `Proved`。当内核返回 Unproven 时，程序员写一个 YaoXiang 证明函数作为显式证据
——它就是一个证明项，内核以与验证任何函数返回类型完全相同的方式验证它。一切都是 YaoXiang 代码，
一切由证明内核验证。

## 动机

### 为什么废弃 RFC-022？

RFC-022 将规约设计为 `//!` 注释形式：

```yaoxiang
max: (T: Ord) -> ((arr: Array(T, n)) -> T) = {
    //! requires: NonEmpty(n) = n > 0          ← 这是独立于类型的注释
    //! ensures: ExistsMax(result, arr[0..n])   ← 这是独立于类型的注释
}
```

这犯了 Curry-Howard 同构的根本性错误：**将规约和类型分裂为两层**。注释不是类型。注释不参与类型检查。注释是"外部工具"的心智模型。

白皮书说得很清楚：

> "没有 `//!` 注释。没有独立的规约语言。一切都在类型系统内。"

### 当前的问题

- RFC-022 的 `//!` 注释是独立于类型系统的外挂语法
- 规约类型和普通类型是两套体系，造成概念冗余
- Debug Build 验证 / Release Build 忽略的分裂模式破坏了统一性
- SMT 求解器在传统认知中被定位为外部工具或「信任 Z3 的 unsat」——YaoXiang 将其定位为不可信的
  certificate producer：产出候选证书，由证明内核验证
- 类型检查、借用验证、编译期谓词检查、宏展开各自走不同的路径

### 正确的心智模型

类型检查可以抽象为一个函数：

```
Kernel::check(Γ, proof, proposition, signature) → Proved | Disproved(Model) | Unproven
```

所有编译期检查——简单类型匹配、借用冲突检测、编译期谓词验证——都是这个函数的子任务。它们共享同一条证明管道，区别仅在于证明项复杂度和构造策略。

每个义务都携带当前生效的 `LogicSignature`。当内核返回 Unproven 时，程序员补显式证据：
提供一个证明函数（其返回类型等于待证命题）作为证书。内核用同一签名验证它——这和平常的
类型检查是同一个操作。签名可替换：换签名就是换一套推理规则，但内核与三值结果不变（§4.1）。

## 提案

### 1. `{}` 是证明空间：类型即断言，验证即类型检查

YaoXiang 的 `{}`
是编译期证明空间。里面的一切都是断言，证明内核按当前 `LogicSignature`
保证每一项有可验证的证书——要么由 producer 自动找到，要么由程序员补显式证据（§4.3）。

```
Point: Type = { x: Float, y: Float }
#               ^^^^^^^^^^^^^^^^^^^^^  编译器保证 x 是 Float，y 是 Float

List: (T: Type) -> Type = { data: Array(T) }
#                           ^^^^^^^^^^^^^^^  编译器保证 data 是 Array(T)
```

**泛型是编译期谓词的特例。**

```yaoxiang
Positive: (x: Int) -> Type = { x > 0 }
#          ^^^^^^              ^^^^^^
#          参数在签名处          {} 内只有断言
#          编译器在编译期调用时验证 x > 0

List: (T: Type) -> Type = { data: Array(T) }
#      ^^^^^^^^              ^^^^^^^^^^^^^^^
#      参数在签名处           编译器验证 type_of(T) == Type，type_of(data) == Array(T)
```

同一个模式：`name: (params) -> Type = { 断言 }`。编译器不区分"类型断言"和"值断言"——都是证明管道中的求值目标。

**循环不变式不需要单独写。变量上的类型标注就是 Floyd-Hoare 不变式。**

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # 标注引用 i——告诉编译器 s 的类型依赖 i
    mut i: UpTo(arr.len) = 0     # 初始化时 i=0，验证：0 <= 0 <= arr.len → True
    while i < arr.len {
        s += arr[i]  # 此刻不变式暂时不成立：s == sum(arr[0..i+1])
        i += 1       # 回边处恢复：对新的 i，s == sum(arr[0..i]) 重新成立
    }
    return s  # s: SumUpTo(arr, arr.len) = sum(arr[0..arr.len])
}
```

编译器对循环体的每条出口生成一条验证条件——循环头处的不变式与循环条件 ⇒ 执行循环体到该出口后，不变式重新成立。producer
为这条归纳步产出候选证书、`Kernel::check` 验证成立后，所有迭代自动覆盖。不需要 `: decreases`，不需要
`: Invariant`，不需要手写归纳证明——归纳步由这一条验证条件覆盖整次迭代，不分摊到循环体内的单个赋值（§6）。

### 2. 前置/后置条件：参数类型和返回类型上的编译期谓词

放弃 RFC-022 的 `//! requires`/`//! ensures`。编译期谓词作为参数或返回的类型标注。

**参数侧是函数调用。** 编译期谓词是返回 Type 的函数，参数侧的使用方式就是调用它——和 `factorial(5)`
一样。返回值侧引入了一个新概念：返回值形参。

```yaoxiang
# 前置条件：参数类型中显式调用编译期谓词
Positive: (x: Int) -> Type = { x > 0 }

divide: (a: Int, b: Positive(b)) -> Int = a / b
#                       ^^^^^^^^^^  b 是当前形参名，传给 Positive 做参数
#                       编译器在调用点提取实参值，代入 b，验证 Positive(实参)
#                       例：divide(10, 2) → 验证 Positive(2) = { 2 > 0 } → True
#                       例：divide(10, 0) → 验证 Positive(0) = { 0 > 0 } → False → 编译错误

# 后置条件：返回值形参 + 编译期谓词
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = {
    forall j in 0..arr.len: result >= arr[j]
}

NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
#                                            ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
#                                            result 是返回值形参，值由 return 提供
#                                            编译器在 return 点代入返回值，验证后置条件
    ...
}
```

`return`
处的后置条件需要证据：循环里维护的候选值必须自带不变式标注，编译器才有可用的归纳假设。带不变式的完整循环见 §6
的 `max` 示例。

**关键规则**：

- **参数侧**：`b: Positive(b)` —— `b` 是当前形参名，传给 `Positive` 做参数。函数调用语法，零隐式。
- **返回侧**：`-> (result: IsMax(T, arr, result))` —— `result` 是返回值形参，值由 `return`
  语句提供。`result` 仅存在于类型签名中、仅被谓词引用，不进入函数体作用域、不出现在调用方。
- **返回值形参可选**：无后置条件时不写，签名和普通函数完全一致（`-> Int`）。
- **统一性**：参数和返回值形参是同一个概念——`形参名: 谓词调用(实参)`，区别仅在于值由调用方提供还是由
  `return` 提供。

### 3. 路径条件传播：运行时值的编译期验证

编译期谓词在绑定位置使用时，参数由程序员显式传入。当运行时值进入精化类型参数时，producer
收集路径条件并产出候选证书，由 `Kernel::check` 按当前 `LogicSignature` 验证——无需程序员
隐式传递证明，显式证据是补证据时的一等形态（§4.3）。

#### 3.1 显式函数调用

编译期谓词在绑定位置使用时，参数由程序员显式传入——就是函数调用，零隐式。

`Positive: (x: Int) -> Type = { x > 0 }`
是一个编译期谓词构造器。当它出现在绑定位置（参数声明、变量声明、返回类型）时，程序员显式传入已绑定的变量名：

```yaoxiang
b: Positive(b)
// b 已被声明为当前形参，Positive(b) 是函数调用
// 正格化后：b: { b > 0 }
```

不需要编译器隐式填入参数——`b: Positive(b)` 和 `f(5)` 一样，就是函数调用。`b`
作为参数名被绑定，其类型标注 `Positive(b)` 引用了 `b`
自身——这是依赖类型的标准模式，不是隐式展开规则。

**与 RFC-010 `self` 的统一**：RFC-010 确立 `self` 不是关键字，只是参数名的约定俗成（"写成
`p`、`this`、`x` 效果完全一样"）。`b: Positive(b)`
共享同一个机制——参数名在类型标注中可被引用。`self` 出现在 `self: Point` 的位置，`b` 出现在
`b: Positive(b)`
的位置，两者的类型标注都引用了参数自身。区别仅在于类型标注的复杂度，机制完全一样——名字绑定后，类型可以依赖这个名字。

返回类型同样使用显式函数调用：

```yaoxiang
Sorted: (arr: Array(T)) -> Type = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }

sort: (arr: Array(T)) -> (result: Sorted(result)) = { ... }
//                        ^^^^^^^^^^^^^^^^^^^^^^^
//                        result 是返回值形参，Sorted(result) 是函数调用
//                        编译器在 return 点将返回值代入 result，验证 Sorted(返回值)
```

同样适用于局部变量声明：

```yaoxiang
let x: Positive(x) = 5
// x 绑定为 5，Positive(5) → { 5 > 0 } → True → 通过

// let y: Positive(y) = 0
// y 绑定为 0，Positive(0) → { 0 > 0 } → False → 编译错误
```

#### 3.2 路径条件收集

当运行时值出现在条件分支中时，编译器自动收集路径条件，形成当前作用域的**假设集合**。这些假设作为编译期 Bool 求值的背景知识参与验证。

```yaoxiang
if y > 0 {
    // 编译器在此分支内自动获得假设：{ y > 0 }
    let result = divide(x, y)
    // 验证条件：(y > 0) ⇒ (y > 0)
    // 证明管道判蕴含成立 → Proved
} else {
// 此分支假设：{ !(y > 0) }
// 如果要调用 divide(x, y)，验证条件为 !(y > 0) ⇒ y > 0
    // 证明管道判不蕴含 → Disproved
}
```

这不是编译器写死特殊模式——这是编译期证明管道的自然行为。每次类型检查调用点向管道发送：

```
{背景假设} ⇒ {验证目标}
```

证明管道判断蕴含性。Proved → 通过，Disproved → 编译错误 + 反例，Unproven
→ 编译错误 + 未解命题。背景假设来自当前程序点的路径条件。

#### 3.3 假设栈

编译器在分析控制流时，为每个基本块维护一个假设集合：

- **if-guard**：`if y > 0` → true 分支压入 `y > 0`，false 分支压入 `!(y > 0)`（如果使用了 else）
- **match 模式**：`if let Some(v) = opt` → 分支内压入 `opt == Some(v)`
- **逻辑连接**：`if x > 0 and y < 10` → 分支内压入 `x > 0` 和 `y < 10`
- **函数前置条件**：调用 `divide(a, b)` 时，`b` 必须满足 `Positive`
  的证据要么来自当前假设，要么来自实参自身的精化类型标注（`b` 已被标注为 `Positive` 则其类型携带
  `b > 0`）
- **赋值**：`let z = y` 时，`y` 上已有的精化条件传递到 `z`

所有假设在 elaboration 时物化为 Γ 的 Proof 变量，随入口 Γ 交给
`Kernel::check`；producer 需要 SMT 时，才把同一份 Γ 翻译为 SMT-LIB 背景断言。证书不携带假设。

#### 3.4 无静态证据则编译错误

如果程序员直接写：

```yaoxiang
divide_user_input: (x: Int, y: Int) -> Int = divide(x, y)
```

当前程序点没有 `y > 0` 的假设，实参 `y` 自身也没有 `Positive` 类型标注。验证条件为：

```
{} ⇒ { y > 0 }
```

管道返回 `Disproved`（不蕴含）→ 编译错误：

> 无法证明参数 `b` 在 `divide` 调用中满足 `Positive`。 `y`
> 来自函数输入，无已证明的界。考虑用 if 分支守卫调用：`if y > 0 { divide(x, y) }`。

YaoXiang 要求运行时值进入精化类型参数时提供静态证据。这是硬安全哲学的核心：凡
`Kernel::check` 在当前签名下验证不出证书的代码，不得通过编译。

**义务生成必须穷尽。**
上例的验证条件来自「实参进入精化形参」这一事实，与调用写在什么语法位置无关：`return divide(x, y)`、`divide(x, y) + 1`、嵌套在条件或另一个调用的实参里的
`divide(x, y)`，生成的是同一条义务。义务的自由变量取运行期值、自由变量多于一个、或者形状超出验证条件生成器的处理范围时，结论是
`Unproven`——编译错误加未解命题（§12.3）。验证条件生成器没有「这条义务先不查」这条出口：处理不了的形状必须报错，不得跳过。

#### 3.5 与统一管道的关系

路径条件传播不是额外的机制。它是编译期证明管道在控制流分析上的直接延伸：

| 阶段         | 职责                                                                                                       |
| ------------ | ---------------------------------------------------------------------------------------------------------- |
| 路径条件收集 | 编译器控制流分析阶段，为每个基本块标注假设集                                                               |
| 验证条件生成 | 遇到需验证的类型约束时，合并路径条件 + 实参类型信息                                                        |
| 证明管道判定 | certificate producer 产出候选 proof/certificate → `Kernel::check(Γ, proof, proposition, signature)` → 三值 |
| 结果         | `Proved` → 通过；`Disproved` → 编译错误 + 反例；`Unproven` → 编译错误 + 未解命题 + 补证据提示              |

没有新部件。没有特殊规则。路径条件就是 `LogicSignature` 的局部假设集
`Γ`，它与类型等式、借用约束共享同一条管道、同一套预算系统。

### 4. 证明内核：`Kernel::check`

所有编译期检查共享同一条管道、同一个**证明内核**。内核的唯一判定入口是：

```text
Kernel::check(
    Γ           : Context,
    proof       : ProofTerm | Certificate,
    proposition : Proposition,
    signature   : LogicSignature,
) -> CheckVerdict<Checked>
```

`check` 是**纯函数**：给定同一 Γ、同一 proof、同一命题、同一签名，它永远返回同一结果；不读
求解器状态、不读时钟、不读文件路径。它只做一件事——按 `signature` 的 `rules` 逐步重放
`proof` 的推导步，检查每一步的规则实例、前提、Γ 成员关系与替换是否合法，并核对最终结论是否
就是 `proposition`。内核不搜索、不猜测、不补全证明；证明缺一步、用错规则、或结论对不上，都
不得出 `Proved`。

- **Γ 是真实类型上下文**：变量绑定 + Proof 类型假设。路径条件由 elaboration 物化为 Γ 的
  Proof 变量；假设只从这里来。
- **proof 有两种形态**：内部证明用 core proof term（011c）；`Certificate` 是外部 lemma /
  公理库的步骤编码。两种形态走同一入口、同一内核，不另造第二检查器。
- **`Certificate` 不携带 `context` 字段**：证书不提供假设；`Assumption` 只引用 Γ 中的变量。
- **签名提供规则与库**：sorts/rules/axioms/libraries/hash 都在 `signature`；`check` 只认签名里
  登记过的规则与公理。

这与 RFC-039 的**统一项世界**是同一幅图：类型位置与值位置共享同一套编译期项；命题
`Proposition`、证明项 `ProofTerm` / `Certificate`、以及签名里的 sorts/rules/axioms 全是这一套
项，不另立第二套证明语言。判等（§12.1）是纯判定，`q=0` 的擦除读数按 011c §5.6 处理
（`n: N` 钉住保留，普通绑定的调用侧证据义务退休），Σ witness（§13）是构造点义务——三者都汇入
同一个 `check`，不各开一条信任通道。

`CheckVerdict<Checked>` 的三值与 §4.1 一致：`Proved(checked)` 携带经内核验证的证明/证书，
`Disproved(model)` 携带经内核确认的反例，`Unproven` 携带未解命题与原因。只有
`Proved(checked)` 能使义务通过；`checked` 是可被编译期缓存与增量复用的那一份证明/证书。

```
编译期义务（命题 + 当前 LogicSignature）
        │
        ├── producer 编排（都不可信，见 §8）
        │   ├── 内核直判规则：结构等价、βδι-归约、令牌活性事实
        │   ├── Γ 等式事实 / q 擦除读数（011c §5.6）
        │   ├── 显式证据：证明函数、axiom library / proof library 条目
        │   └── SMT / tactics / proof search：产出候选 Certificate
        │
        ▼
Kernel::check(Γ, proof, proposition, signature)
        │  按 signature.rules 重放每一步；不用「unsat」顶替检查
        ▼
 ┌──────────────────────────────────────────────┐
 │ Proved(checked)   → 编译通过（证书编译期留存）│
 │ Disproved(model)  → 编译错误 + 反例           │
 │ Unproven          → 未解命题 + 原因 + 补证据  │
 └──────────────────────────────────────────────┘
        │
        ▼
Unproven → 提示补显式证据（证明函数 / 换签名 / 补公理）
        │
        ▼
再次 check ──→ Proved(checked) ──→ 编译通过
```

#### 4.1 `CheckVerdict`：三值代数与逻辑签名

`check` 返回三种结果——这是停机问题的必然结论，也是证明论的自然分划：

```text
CheckVerdict<C> = Proved(checked: C) | Disproved(model: Model) | Unproven(reason, subject)
```

- **`Proved(checked)`** → 停机，proof 已按 `signature` 逐步验证，结论等于
  `proposition`。义务通过；`checked` 是编译期可缓存的那一份 proof/certificate（§13）。
- **`Disproved(model)`** → 停机，存在反例 `model`。编译错误 + 反例 + 源码位置。
- **`Unproven(reason, subject)`**
  → 在当前签名、证据与资源上限内，producer 没交出可验证的 proof/certificate。编译错误 + 未解命题 + 原因 +
  **补证据提示**（§12.3 的诊断形状）。

**公共结果与实现结果**：公共类型为 `CheckVerdict<Checked>`，`Checked` 是内核验证过的 `ProofTerm` 或
`Certificate`；实现侧 `ProofResult = Result<C, ProofFailure>` 是同一结果的载荷适配。`ProofFailure`
统一承载失败侧（Disproved / Unproven 等），诊断层只认一种失败代数。

**Unproven ≠ False。** 内核说「算不出来」不等价于命题为假——它只说明当前 `signature`
下、当前证据集里没有一份能通过检查的证书。这是诚实，不是缺陷。

**逻辑签名 `LogicSignature`** 决定「什么算一步有效推导」。它是一个可替换的数据：

```text
LogicSignature {
    sorts        : Map<SortName, SortDecl>          // 项与命题的类别
    rules        : Map<RuleId, InferenceRule>       // 内核可重放的推导规则
    axioms       : Map<AxiomId, Proposition>        // 本签名接受的公理
    libraries    : [LibraryRef]                     // 全部 axiom/proof 库，见下
    hash         : ContentHash                     // 覆盖 sorts/rules/axioms + libraries 全部条目
}
LibraryRef {
    kind         : LibraryKind                     // Axiom | Proof
    id           : LibraryId                       // 库内条目 id 的命名空间
    manifest     : Manifest                        // 条目 id + 命题/规则形态 + 来源
    hash         : ContentHash                     // 对 manifest 规范字节的内容哈希
}
SortDecl {
    space        : SpaceExpr                       // space 模板，见下
    arity        : [SortName]                      // 该 sort 构造子接受的实参 sort
}
SortSpace = Data | Proof | TypeLevel
SpaceExpr =
    Const(SortSpace)
  | Join(SpaceExpr, SpaceExpr)
  | Param(Index)
```

`sorts` 里每个 `SortDecl` 带一个 `space`
模板，它是**「一个类型族应用是命题、数据还是类型级项」的唯一判据**。`space = Proof`
表示该 sort 的 inhabitant 是证明项（命题 / 精化类型 / proof family 的结果），`Data`
表示 inhabitant 是运行期数据（`Int`、`Array`、`Vec`、普通记录），`TypeLevel`
表示编译期类型级项、运行期擦除。`Pos`（`{ v > 0 }` 一类精化谓词）、`Assert`、`Terminates`，以及返回
`space=Proof` 类型的 `proof/type family`，其 `space=Proof`；`Array: (T: Type, N: Int) -> Type`
这类**数据类型族**的 `space=Data`。记录/Π 的 space 按字段/返回类型 `Join`
计算，类型族应用按模板实例化；`Proof ⊔ TypeLevel = TypeLevel`、`TypeLevel ⊔ TypeLevel = TypeLevel`，`Data`
与任意模板 join 得 `Data`。`space` 由库 manifest
/ 谓词声明登记模板，不由字段名、实参形态或「看起来像谓词」的语法猜；§14.1 的 evidence 分类只读这一个字段。`And(P,Q)`
在 P/Q 为 Proof 时取 Proof，`ExistsI` 与 `Acc` 按 011c §5.7 的单例消去判据处理；`space` 未解出 ⇒
elaboration 报错，内核只接受解析后的三值。

`libraries` 是**列表**：一个签名可同时采用多个 axiom library 与多个 proof library（例：内置
`linarith` 公理库 + 用户 `zfc-core` 公理库 + `std-proofs` 证明库 + 项目私有证明库）。每个库自带
`kind`、`id`、`manifest` 与 `hash`；`axioms` 里的每一条按 `LibraryId` 归属到某个 `kind=Axiom`
的库，证明库条目按 `LibraryId` 归属到 `kind=Proof` 的库。`signature.hash` 覆盖 `sorts/rules/axioms`
**与 `libraries`
的全部条目**（不止一个）；增删任一库、改任一 manifest 的一个字节，都换一个签名，缓存键、证书与增量复用全部按
`hash` 失效。proof term 模式与 `Certificate`
模式共用同一签名哈希域；签名变更同时使两种模式的缓存与证书失效。

- `sorts`、`rules`、`axioms` 是签名本体；`axioms` 里的每一条都必须归属到 `libraries` 中某个
  `kind=Axiom` 库的 `manifest` 登记条目，证书引用任一库登记外的公理 ⇒ `check` 拒绝。
- `libraries` 里每个 `LibraryRef` 各自有 manifest 与内容哈希：manifest 列出条目 id、命题/规则
  形态与来源，`hash` 对 manifest 的规范字节计算；`kind` 区分 axiom library 与 proof library。
  签名 `hash` 覆盖 `sorts/rules/axioms` 与 `libraries` **全部** `LibraryRef`（不是两个）。
- 内置库（`Int` 线性算术、`Array` 长度、`Assert` 桥接等）也是 `libraries` 里的普通 `LibraryRef`，
  只是随编译器分发；它们与用户库、项目库同列，**不在内核里硬编码信任根**。信任来自
  「该签名及其 `libraries` 列表被本次编译采用」这一事实，不来自某个库或求解器的名字。

签名可替换，且替换是数据替换、不是换内核：

| 签名               | sorts / rules 的取值               | 典型用途                      |
| ------------------ | ---------------------------------- | ----------------------------- |
| 经典算术片段       | 线性算术 sorts + 无量词规则        | `x > 0`、`0 <= idx < arr.len` |
| 经典一阶（含排中） | 经典 sequent 规则 + 排中公理       | 经典蕴含、反证                |
| 构造主义           | 构造规则，无排中、无双否消去       | 提取见证、避免非构造证明      |
| ZFC 片段           | 集合论 sorts + 选择/外延等登记公理 | 需要集合论词汇的命题          |

`Proved` 永远是**签名相对**的：同一命题在经典签名下 `Proved`、在构造主义签名下可能 `Unproven`。
证书携带 `signature_hash`，`check` 先验哈希一致再重放；哈希不符直接 `Unproven`，不尝试
「大致兼容」。

**跨签名必须显式。** 设 `A`/`B` 为两个签名、`P` 为 `A` 中的命题、`certA` 为 `A`
下已验证的证书，要把结论用到 `B`，只有三条合法路径，每条都必须留下可检查的痕迹：

1. **翻译项**：给 `translate: A.Proposition → B.Proposition` 及其在 `B` 下经 `check` 验证的证书；
   得到 `Q = translate(P)`，再在 `B` 下证 `Q`。
2. **桥接公理**：在 `B.libraries` 的某个 `kind=Axiom` 库里登记一条显式桥接公理（如「`A` 的该规则在
   `B` 的该 sort 上有对应解释」），证书引用 `(LibraryId, AxiomId)`；`B.hash` 随该登记变化。
3. **重新证明**：在 `B` 下对 `P` 直接构造新证书。

绝不允许「`A` 下 `Proved` ⇒ `B` 下 `Proved`」的隐式搬运，也不允许把 `certA`
换个签名哈希就复用。Σ 的跨模块导出（§13）与 `q` 擦除读数的跨模块形态同样走这三条路径。

预算硬限制是停机问题的工程解（数值见 §8.4）。不给 knob——给了就是在问用户「你觉得你的程序
会不会停机」，用户不知道，编译器也不知道。预算耗尽归入 `Unproven(reason=BudgetExceeded)`，
不是 `Disproved`。

#### 4.2 `ProofTerm` / `Certificate`：签名相对的证明项

**证书**是外部 lemma / 公理库的证明步骤编码，相对某个 `LogicSignature` 才有意义。内部证明直接用 core
proof term（011c）；两种形态进同一内核：

```text
Certificate {
    signature_hash : ContentHash            // 必须等于 signature.hash
    proposition    : Proposition           // 结论，统一项世界里的项
    steps          : [ProofStep]           // 按 signature.rules 的推导序列
    evidence_refs  : [EvidenceRef]         // 显式证据的引用
}
ProofStep {
    rule       : RuleId                   // 必须命中 signature.rules
    premises   : [StepId | AxiomId | GammaVar | EvidenceId]
    conclusion : Proposition
    subst      : Substitution            // 项替换，统一项世界的项
}
EvidenceRef = ExplicitProof(ProofTerm)     // 证明函数 / 用户写的显式证据；AstNodeId 只用于诊断
            | LibraryAxiom(LibraryId, AxiomId)
            | LibraryProof(LibraryId, ProofId)
            | ProducerHint(bytes)          // SMT/tactics/proof search 的提示，不直接信任
```

`check` 对每个 `ProofStep` 做四件机械的事：① `rule` 在 `signature.rules` 中存在；
② `premises` 指向早先步骤、登记公理、Γ 变量或显式证据，且各自可解析；`GammaVar`
必须命中入口 Γ，证书不提供假设；
③把 `subst` 应用到规则模式后与 `conclusion` 同一（判等按 §12.1 的纯判定）；
④最后一步的 `conclusion` 与 `proof` 的结论同一。任何一件不成立 ⇒ `Unproven`，
并指出是哪一步；producer 的 `unsat` 不跳过这四件。

`ProducerHint` 只是提示：producer 可以把它附在候选证书里（例如 SMT-LIB 脚本、模型、tactic
轨迹），内核既不执行它，也不把它当规则；提示只服务于「如何把候选补全成可检查的 `steps`」。
补全失败就还是 `Unproven`。

#### 4.3 Unproven 之后：补显式证据（证明函数是第一类）

当内核返回 `Unproven`
时，诊断必须提示**补证据**，并把「算不出」与「不成立」分开（诊断形状见 §12.3）。补证据的合法形态按「第一类」对待——它们就是统一项世界里的证明项：

- **证明函数**：一个 YaoXiang 函数，其返回类型等于待证命题。elaboration 把它转成 core proof
  term；`EvidenceRef::ExplicitProof(ProofTerm)` 携带该 term，`AstNodeId`
  只用于诊断。内核验证它与验证 `add(a, b): Int`
  是同一个机制。迁移期允许 Bool 执行形态，需在签名登记信任假设与迁移清单；新代码要求返回命题的 proof
  term。
- **axiom library 条目**：在签名登记的公理，`EvidenceRef::LibraryAxiom`。
- **proof library 条目**：命名证明（可复用、可单测、带 manifest
  hash），`EvidenceRef::LibraryProof`。
- **已有内核证书**：同一 `signature_hash` 下已 `Proved(checked)` 的证书，直接复用或作为前提。
- **换签名 / 加公理 / 写翻译项**：按 §4.1 的跨签名三路径，显式登记后重新 `check`。

```text
命题    = 类型（统一项世界里的 Proposition）
证明    = 程序（该类型的一个值，即 core proof term / Certificate 的 steps）
验证    = Kernel::check(Γ, proof, proposition, signature)
信任    = 该签名被本次编译采用 + 证明逐步可重放；不来自求解器
```

SMT/tactics/proof search 产出的候选证书若补全不出 `steps`，回退到
`Unproven`——程序员补显式证据，或让 producer 换一条搜索路径。不需要 AI，不需要导出到 Coq，不需要新概念。

```yaoxiang
# 命题：编译器无法自动证明的精化属性
FirstIsMin: (T: Ord, arr: Sorted(T)) -> Type = {
    forall i in 0..arr.len: arr[0] <= arr[i]
}

# 显式证据：程序员写一个函数，返回类型就是上面的命题
# 内核验证它——和验证 add(a,b): Int 完全一致
first_is_min: (T: Ord, arr: Sorted(T)) -> FirstIsMin(T, arr) = {
    ...
}
```

**编译期无法自动证明的属性 → 程序员补显式证据（一类证明项）→ 内核按签名验证。**
整个过程是平滑的梯度——producer 替你找简单的证书，把脑子留给难的。

#### 4.4 管道内的分层依赖

以上 producer 共享同一个 `Kernel::check` 接口，但存在编排顺序。类型等式是所有后续分析的先决条件；
所有权/令牌检查依赖类型信息；精化谓词验证依赖前两层的结果。编译器按层编排，底层失败的表达式
不进入上层——避免在类型错误的程序上浪费搜索预算；**每一层的结论仍必须由 `check` 验证，层序只
决定先向 producer 要哪份候选证书**。

```
编排顺序（同一内核，分层调度）
├── 第 0 层：类型等式（T1 == T2）
│   └── 内核直判规则（defeq）→ 产出候选证书 → check
├── 第 1 层：所有权/令牌冲突
│   └── 流敏感活性事实 → 产出候选证书 → check
└── 第 2 层：精化谓词/霍尔蕴含
    └── producer（Γ 证据 / proof library / SMT 搜索）→ 候选证书 → check
```

每一层仍返回 `Proved/Disproved/Unproven`，共享同一接口、同一 `signature` 与同一预算系统。

### 5. 三层函数统一

| 层级       | 运行时机 | 输入    | 输出 | 示例                                           |
| ---------- | -------- | ------- | ---- | ---------------------------------------------- |
| 值级函数   | 运行时   | 值      | 值   | `add: (a: Int, b: Int) -> Int = a + b`         |
| 类型构造器 | 编译期   | 类型/值 | Type | `List: (T: Type) -> Type = { data: Array(T) }` |
| 编译期谓词 | 编译期   | 值      | Type | `Positive: (x: Int) -> Type = { x > 0 }`       |

全部使用相同的 `name: type = value` 语法。编译期谓词和类型构造器走同一条编译期证明管道——`{}`
是证明空间。

### 6. 循环：Floyd-Hoare 验证条件生成

循环不需要单独的 `: Invariant(...)` 或 `: decreases(...)`
标注。变量上的编译期谓词类型标注定义了 Floyd-Hoare 风格的断言——编译器从类型标注生成验证条件，由证明管道判定。

核心机制：循环不变式 `Inv` 是循环头处**受循环体影响**的精化约束的合取。设循环体赋值的变量集合为
`W`：`Inv` 收录循环头处仍在作用域、且自身属于 `W` 或类型约束的自由变量与 `W`
相交的每个变量的精化约束；其余变量的约束不受循环影响，照常可用。编译器对循环体的每条出口生成一条验证条件：

| 出口                                | 验证条件                                  | 含义                             |
| ----------------------------------- | ----------------------------------------- | -------------------------------- |
| 回边（循环体正常结束、`continue`）  | `Inv ∧ cond ⇒ wp(到达回边的路径, Inv)`    | 归纳步：一次迭代后不变式重新成立 |
| `break`（循环之后仍可观察精化变量） | `Inv ∧ cond ⇒ wp(到达 break 的路径, Inv)` | 提前退出时不变式成立             |

`wp(s, Q)` 是语句 `s` 的最弱前置条件。循环正常结束后的假设集是 `Inv ∧ ¬cond`；`return`
退出函数，返回位义务按 `return` 所在程序点的局部假设集判定。

**循环体内 `Inv` 不是假设。**
两条赋值之间不变式可以暂时不成立——这是多变量不变式能被验证的前提：`s += arr[i]`
之后、`i += 1` 之前，`s == sum(arr[0..i])` 对旧的 `i`
并不成立。循环体内各程序点的假设集只含本迭代内已建立的路径条件、赋值事实，以及不受循环影响的约束；循环体内的调用实参、返回值等义务按这个局部假设集判定。

```yaoxiang
SumUpTo: (arr: Array(Int), i: Int) -> Type = { s: Int; s == sum(arr[0..i]) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

sum: (arr: Array(Int)) -> Int = {
    mut s: SumUpTo(arr, i) = 0   # 标注引用 i；初始化时 i=0，验证：0 == sum(arr[0..0]) → True
    mut i: UpTo(arr.len) = 0     # 验证：0 <= 0 <= arr.len → True
    while i < arr.len {
        # 循环体赋值 s 与 i，Inv = { s == sum(arr[0..i]), 0 <= i <= arr.len }。
        # 回边验证条件（整条，一条）：
        #   Inv ∧ i < arr.len ⇒ s + arr[i] == sum(arr[0..i+1]) ∧ 0 <= i + 1 <= arr.len
        #   s + arr[i] == sum(arr[0..i]) + arr[i] == sum(arr[0..i+1])   由 Inv 得
        #   0 <= i + 1 <= arr.len                                        由 Inv 与 i < arr.len 得
        # 编译器 + SMT：线性算术，毫秒级 → Proved
        s += arr[i]
        i += 1
    }
    return s  # 此时 s: SumUpTo(arr, arr.len)，即 s == sum(arr[0..arr.len])
}
```

循环不变式就是变量上的类型标注——程序员写类型，编译器检查归纳步。编译器不需要"发现"不变式，也不需要"自动做归纳"——它为每条出口生成一条验证条件，交给证明管道。

**不变式必须对整个循环体验证。**
逐条赋值验证对多变量不变式不适用：它把上面这种正确的多变量更新判为违反——`s += arr[i]`
之后，`s == sum(arr[0..i])` 对旧的 `i`
本来就不该成立。要接受正确的多变量更新，循环体内就不能逐条重验证；而不逐条重验证时，不变式是否真的保持必须另有判据，否则下面这种破坏不变式的循环体同样通过：

```yaoxiang
Inv: (i: Int, s: Int) -> Type = { s == i }

f: (n: Int) -> Int = {
    mut i: Int = 0
    mut s: Inv(i, s) = 0
    while i < n {
        s = s + 5   # 此刻 s ≠ i
        i = i + 1   # 回边处 s = i + 5 ≠ i
    }
    return s       # 类型声称 s == i，实际 s == 5 * n
}
```

回边验证条件 `Inv ∧ i < n ⇒ s + 5 == i + 1` 在 `s == i`
下不成立，编译错误并给出反例。整体验证也不等于「循环体里怎么写都行」：把上例 `sum`
的循环体改成先推进 `i`、再把 `arr[i]` 加进 `s`，回边验证条件变成
`s + arr[i+1] == sum(arr[0..i+2])`，同样由 `Inv` 推不出。

**综合示例：`max`。** §2 的后置条件在 `return` 处需要证据，证据来自循环变量自带的不变式标注：

```yaoxiang
NonEmpty: (arr: Array(T)) -> Type = { arr.len > 0 }
IsMaxUpTo: (T: Ord, arr: Array(T), n: Int, result: T) -> Type = {
    forall j in 0..n: result >= arr[j]
}
IsMax: (T: Ord, arr: Array(T), result: T) -> Type = { IsMaxUpTo(T, arr, arr.len, result) }
UpTo: (n: Int) -> Type = { i: Int; 0 <= i <= n }

max: (T: Ord) -> ((arr: NonEmpty(arr))) -> (result: IsMax(T, arr, result)) = {
    mut i: UpTo(arr.len) = 1
    mut candidate: IsMaxUpTo(T, arr, i, candidate) = arr[0]   # 初始 i = 1：candidate >= arr[0] → True
    while i < arr.len {
        if arr[i] > candidate { candidate = arr[i] }
        i += 1
    }
    return candidate   # Inv ∧ i >= arr.len ⇒ IsMax(T, arr, candidate)
}
```

回边验证条件按两条路径各算一次。执行了 `candidate = arr[i]` 的路径上，新 `candidate`
大于旧值，不小于 `arr[0..i]` 的全部元素，也不小于 `arr[i]`；没有执行的路径上，分支条件给出
`arr[i] <= candidate`。两条路径上
`0 <= i + 1 <= arr.len` 都由 `Inv` 与 `i < arr.len` 得到。

#### 6.1 依赖追踪：可变变量上的依赖类型

上述机制的前提是：编译器知道 `s` 的类型标注 `SumUpTo(arr, i)` 引用了 `i`——当 `i` 变更时，`s`
的类型约束也随之变化。这需要编译器维护**变量间的类型依赖图**。

**数据结构**：

```
TypeDepGraph: Map<VarName, Set<VarName>>
# 键是被依赖的变量，值是类型标注中引用了该变量的变量集合
# 例：{ i: {s}, j: {s, t}, ... }
```

**构建**：类型检查器在处理 `mut v: Pred(... x ...) = init` 时，解析 `Pred(...)`
参数中的自由变量引用。如果参数中引用了当前作用域内的可变变量 `x`，则在依赖图中记录 `x → v`。**`v`
自身也算**：约束的自由变量包含 `v`（如 `b: Positive(b)`）时记录自环
`v → v`。精化类型的变量被赋值，赋进去的新值必须重新满足它自己的类型约束——`mut b: Positive(b) = 1`
之后写 `b = v`（`v` 是函数参数），验证条件是 `Positive(v)`，当前程序点没有证据，按 §3.4 编译错误。

**触发**：当被依赖的变量 `x` 被赋值时，编译器：

1. 查找依赖图中所有依赖 `x` 的变量（有自环时含 `x` 自身）
2. 循环体外：对每个 `v` 立即生成验证条件「`v` 的当前值满足更新后的类型
   `Pred(... x_new ...)`」，送入证明管道；`Proved`
   之外的结果都是编译错误（§3.4）
3. 循环体内：不逐条重验证，由本节开头的出口验证条件统一覆盖。依赖图在这里只回答「这个循环要不要生成不变式验证条件」——循环体赋值的变量出现在某条精化约束的自由变量里（含约束所属变量自身），就要生成

**组合依赖**：一个变量可以依赖多个变量。类型标注 `{ v: Int; v == x + y }` 同时依赖 `x` 和
`y`——任一变更都触发重验证。

**与证明管道的关系**：依赖追踪是 VC 生成的触发器，不是独立的验证机制。它回答"什么时候需要生成 VC"——证明管道回答"VC 是否成立"。循环体内的赋值顺序由出口验证条件裁决（见本节开头的两个反例），不靠逐条重验证。

### 7. 终止检查与静态验证分层

**分层按需开启（`--verify=l0|l1|l2`）**：

| 档位         | 名称                | 覆盖范围                                                                                                                                                                           | Z3 开销 |
| ------------ | ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- |
| `L0`         | 快速检查            | 普通类型与所有权结构检查；跳过精化谓词证明、终止证明与所有权回边 SMT 切断                                                                                                          | 零 Z3   |
| `L1`（默认） | 惰性精化 + 显式测度 | 仅当模块含精化约束、显式 `Terminates(m)` 或需精确判定的跨循环借用守卫（`smt_cut`）时按需调用 Z3；普通顺序代码与常规循环零 Z3 获取；带精化变量的未标注 `while` 循环不隐式报 `E4021` | 按需    |
| `L2`         | 严格验证模式        | 在 `L1` 基础上对度量变量带精化标注的 `while` 循环启用全自动终止证明（策略 1–4；支持循环不变的纯只读长度调用如 `list.len(nums)` / `nums.len()`），无法证明报 `E4021`                | 按需    |

由此得到两条推论：

- **循环**：裸 `while` 不进终止检查；默认 `L1` 档仅检查显式 `Terminates(m)` 循环；`L2`
  档下度量变量带精化标注（如 `i: UpTo(n)`）的 `while` 循环进自动终止证明。
- **递归**：带显式 `Terminates(m)` 标注的函数在 `L1`/`L2`
  均检查每个递归调用点的测度严格递减与良基性（违反报 `E4022`）。

`L2` 档的自动终止证明先自动探索测度，能证的通过；探索不出且未显式给出测度则编译错误。自动探索只在
`L2` 运行：`L1` 只验证显式 `Terminates(m)`，`L0`
跳过终止证明。无**标注语法**口子——测度与终止命题都写在类型位，不引入
`decreases` 类新语法。测度与显式兜底的形态见 §6.9。

#### 6.1 设计原则

编译器从两处自动提取终止证明所需的信息：

1. **变量类型标注**：精化类型中的边界约束（如 `UpTo(n)` 给出上界 `n` 和下界 `0`）
2. **循环体操作**：每次迭代对变量施加的操作

编译器按优先级尝试四种度量合成策略，找到一个即停止。四策略是**测度探索的受限模板序列**，输入是精化约束（策略 1–4 均以「有界类型的变量」为起点），不是「编译期求值的代码」；它们与 §6.9 的显式测度是同一件事的自动与人工两面。

**四策略只负责提出候选测度，验收义务只有一组。**
无论候选来自哪个策略，要证的都是同一件事：循环条件成立时测度非负，且循环体的**每条到达回边的路径**上测度严格递减（路径按体内分支枚举，守卫取该路径上的分支条件）。赋值写在条件分支里时，只有经过该分支的路径从这次赋值得到递减；不经过它的路径必须由同一个测度的其它依据满足，没有任何路径可以被略过。因此策略
3、4 里的「每次递减」指每条路径上都递减，不是「循环体里出现过这次赋值」：

```yaoxiang
while i > 0 {
    if c { i = i - 1 }   # c 为假的路径上 i 不变：任何只看 i 的测度都不递减
}
```

上例没有可证的测度（`c` 恒假时循环不终止），自动探索与显式测度都只能以「终止无法证明」收场。

> **测度探索是探索，不是推断。**
> 探索只枚举模板（线性秩、违反计数、有界模式、乘法缩放），不保证存在解——通用测度推断一般不可判定（归约到停机问题）。因此模板外的情形必须能由程序员显式给出测度（§6.9），否则编译错误。

#### 6.2 策略 1：线性秩函数自动合成

当变量有线性界标注时，producer 枚举候选线性度量并产出递减义务的候选证书，由 `Kernel::check` 验证。

```
输入：
  变量 v₁: UpTo(u₁), v₂: UpTo(u₂), ...（有上下界的变量）
  循环条件 cond
  循环体中的赋值集合

算法：
  1. 从类型标注提取每个变量的界：[low_i, high_i]
  2. 枚举候选度量：v_i, u_i - v_i, v_i - v_j, 等线性组合
  3. 对每个候选度量 m：
     - 产出 m ≥ 0 的候选证书（从类型界推导）→ check
     - 对循环体的每条执行路径，产出 m' < m 的候选证书 → check
  4. 找到符合条件的线性组合 → 终止得证
```

覆盖范围：任意变量被赋值为线性表达式（`v = a·v + b`）且有界类型标注的循环。包括
`i += const`、`i -= const`、以及二分查找式的区间收缩：

```yaoxiang
# 二分查找：low = mid + 1 或 high = mid
# 度量 high - low 在两条路径上都严格递减
binary_search: (arr: Sorted(Int, arr), key: Int) -> Option(Int) = {
    mut low: UpTo(arr.len) = 0
    mut high: UpTo(arr.len) = arr.len
    while low < high {
        let mid = (low + high) / 2
        if arr.data[mid] < key { low = mid + 1 }
        else if arr.data[mid] > key { high = mid }
        else { return Some(mid) }
    }
    return None
}
```

#### 6.3 策略 2：谓词违反计数——从目标类型自动提取度量 <span style="color:orange">【实验性策略】</span>

> ⚠️ **当前状态：实验性策略，阶段 3 实现时根据实际可行性决定是否包含。**
> 此策略对相邻交换操作（冒泡排序、插入排序）有效，对非相邻操作（快速排序 partition、堆排序 sift-down）无法自动证明。覆盖边界见下表。如阶段 3 验证不可行，此策略将被移除或降级为未来工作。

核心洞察：**用户写的规约是编译器推理的素材。** 编译器不需要内置"什么是排序"——它读 `Sorted`
的定义，从定义中自动提取度量。

```
输入：
  目标类型：Sorted(arr) = { forall i in 0..arr.len-1: arr[i] <= arr[i+1] }
  循环体操作：相邻元素交换

算法：
  1. 解析谓词定义：forall i in range: cond(i, arr)
  2. 自动生成度量：violation_count = |{ i | ¬cond(i, arr) }|
  3. 分析操作对度量的影响：
     - 相邻交换 arr[j], arr[j+1] = arr[j+1], arr[j]
     - 只影响索引 j-1, j, j+1 三对
     - 如果 arr[j] > arr[j+1]（违反谓词），交换后这对满足谓词
     - violation_count 至少减 1
  4. 上界：n·(n-1)/2（最大相邻逆序数），下界：0
  → 终止得证
```

**当前覆盖范围**：

| 算法     | 操作模式       | 策略 2 可证明？ | 原因                             |
| -------- | -------------- | :-------------: | -------------------------------- |
| 冒泡排序 | 相邻交换       |       ✅        | violation_count 每次交换严格递减 |
| 插入排序 | 相邻移动       |       ✅        | 每次移位消除一个违反对           |
| 选择排序 | 非相邻交换     |       ❌        | 单次交换可能增加 violation_count |
| 快速排序 | partition 分区 |       ❌        | 非相邻交换，不保证单调递减       |
| 堆排序   | sift-down      |       ❌        | 树形操作，violation_count 非单调 |

**互补策略**：对于快速排序，`low < high`
区间收缩可由策略 1（线性秩函数）覆盖——外层的 partition 递归，每次区间减半。策略 1 和策略 2 互补覆盖，多数实际算法的终止性可由两者之一证明。但策略 2 的通用化（非相邻操作、树形操作）仍是开放问题。

```yaoxiang
sort: (arr: Array(Int)) -> (result: Sorted(result)) = {
    mut i: UpTo(arr.len) = 0
    while i < arr.len - 1 {
        mut j: UpTo(arr.len - i - 1) = 0
        while j < arr.len - i - 1 {
            if arr.data[j] > arr.data[j+1] {
                arr.data[j], arr.data[j+1] = arr.data[j+1], arr.data[j]
            }
            j += 1
        }
        i += 1
    }
    return arr
}
```

#### 6.4 策略 3：有界递增/递减模式

`v += const`（正常数），变量有上界类型标注 → 度量 `upper_bound - v` 每次递减
`const`，下界 0。这是策略 1 的退化情况，编译器在最前面快速处理。

适用前提：该赋值在循环体的每条到达回边的路径上执行（见「6.1 设计原则」的验收义务）。写在条件分支里的
`v += const`
不属于本策略。

#### 6.5 策略 4：乘法缩放度量模板

`v *= const`（const > 1），变量有上下界类型标注。编译器内置对数度量模板
`ceil(log_const(upper/v))`，每次乘 const 度量减 1。

同样要求这次乘法在循环体的每条到达回边的路径上执行。

```yaoxiang
mut i: Positive(i) = 1
while i < n {
    # 编译器自动推导：度量 ceil(log₂(n/i))，每次乘 2 度量减 1
    i *= 2
}
```

#### 6.6 终止性与正确性分离

终止性证明和正确性证明是独立的：

- **终止性**：以上四种策略自动证明循环在有限步内退出；探索不出时由程序员在类型位给出测度（§6.9）
- **正确性**：循环体是否朝目标类型推进，由编译期证明管道通过验证条件检查

两者都通过 → 编译通过。终止性得证但正确性失败 → 编译错误 + 反例。正确性得证但终止性无法证明 → 编译错误并指出无法分析的变量或操作。两者都失败 → 编译错误分别报告两项失败原因。

#### 6.7 递归函数的终止检查

对带精化签名的递归函数，编译器检查每个递归调用点的形参递减：

```yaoxiang
gcd: (a: NonNegative(a), b: NonNegative(b)) -> Int = {
    if b == 0 { return a }
    return gcd(b, a % b)  // 编译器探索：(b, a % b) 的适定序测度递减 → 终止
}
```

形参递减是最强的自动路径（结构递归）。探索不出时，程序员在类型位显式给出测度（§6.9）。

#### 6.8 硬边界

`i = f(i)` 且 `f` 不可逆、不封闭、不保持任何单调性——数学上不可能自动证终止。编译错误：

> 此循环无法自动证明终止。循环变量依赖于不可分析的函数
> `f`。请使用可被编译器分析的迭代模式，或为该循环绑定一个名字并在类型位提供测度（§6.9）。

静态证明失败属预期的能力边界。凡无法静态证明安全的代码，不得通过编译。即使给出显式测度，也必须为递减与良基性各交出一份经
`Kernel::check` 验证的证书——测度写得不对会被反例打回，人只能证不出来，不能证错。

#### 6.9 显式测度：`Terminates`
