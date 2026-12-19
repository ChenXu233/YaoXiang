---
title: '验证核心设计纲要：Π/Σ、路径敏感 Hoare、证书内核与程序等价'
description: '可验收编译器：Π/Σ 核心、状态模型、证书内核、程序等价规格与实施路线'
---

# 验证核心设计纲要

> 本文是设计纲要，不是 RFC 正文，也不是任务台账。语义决策以 RFC 修订为准；任务契约以 issue /
> AgentTeams 为准。
>
> 权威链：RFC（设定依据）→ SPEC
> / 设计文档。本文提出对 RFC-027、RFC-011、RFC-010、RFC-039 的修订，并以子 RFC-027c/011c 承载新表面；给出实施路线。修订清单见第 9 节，实施路线见第 10 节。

## 0. 摘要

本设计把编译器的核心职责从“生成代码”改为“验收代码”：程序由人、工具或优化器写出；编译器把程序翻译成路径敏感的状态迁移，自动生成证明义务，把义务交给 TCB 外的 producer（符号执行、SMT、证明搜索）寻找证书，由小内核
`Kernel::check`
逐步重放。规格是状态之间的关系：`pre/post`、`impl ≡ ref`、`invariant`。所有权、IO、单位、群作用都是同一套状态谓词上的域库，不是新的核心演算。

本设计以**完整 Π/Σ**为语言基础：依赖函数、依赖对、归纳族、证明项、宇宙、definitional
equality、elaboration、终止/擦除。验证层（路径敏感 Hoare、证书内核、程序等价）建在这个核心之上。它不是 Lean 克隆：差异化在程序逻辑与验收工程，不在核心演算，但核心演算是必要前提。它解决五个具体问题：

0. 现有类型系统不是完整 Π/Σ，承载不了依赖规格/证明项；
1. 证明的信任根是 SMT 的 `unsat`，不是证书；
2. 类型在数值宽度、隐式转换、路径合流、未知类型四处丢失信息；义务在六种形状下被静默跳过，SMT 翻译与语言求值不一致（§1.2.6、§1.2.7）；
3. 只有单程序精化，没有程序间等价；
4. 没有结构化的验收诊断与修复闭环。

成功判据：一条 `impl ≡ ref`
的业务定理，在给定规格与公理下，由内核检查的证书证明；SMT/证明搜索的结论不构成
`Proved`；类型漏洞有红态用例与分类；诊断能指导外部修复。

## 1. 问题

### 1.1 自动生成代码的验收缺口

代码生成的成本在下降，验收的成本在上升。测试是概率性的：它只能说明“这一组输入没有触发错误”，不能说明“所有输入都满足规格”。类型是粗粒度的：它排除了一部分程序，但排不掉业务语义、单位、数值边界、路径合流后的信息丢失。

自动生成代码的典型缺陷不在“语法/方法名”，而在六类信息丢失点：

- 数值宽度/隐式转换：`Int32` 与 `Int64` 被当成同一种，运算符结果类型按操作数位置变化；
- 路径不敏感：分支内的精化在合流后丢失，`if` 之后只剩声明类型；
- 未知/动态：IR 的结果类型落 `TypeRef("?")`，FFI 返回不透明句柄；
- 证明信任：SMT 的 `unsat` 直接当 `Proved`，没有证书，没有内核。
- 义务静默跳过：验证条件只在部分语法位置生成，值未知时整条义务被跳过，程序无诊断通过；
- 翻译不保真：SMT 编码与语言求值语义不一致的运算符被按“相近算子”翻译，判出的“成立”在语言语义下是错的。

这些不是“类型不够强”的抽象抱怨，而是仓库里可指出的具体判据不一致。

### 1.2 现有管道的信息丢失点

#### 1.2.1 数值宽度与隐式 widening

- `arithmetic_result_ty` 对 `Int(_) + Int(_)` 直接返回**左操作数**的类型；对 `Float(_) + Float(_)`
  同样返回左操作数。
- 运算符接口的内建标量匹配按“变体”比较，宽度不敏感；`Int(32)` 与 `Int(64)` 在派发面被视为同一种。
- `TypeConstraintSolver` 的 `unify` 又要求 `Int(n1)` 与 `Int(n2)` 的 `n1 == n2`。
- 三处判据不一致的后果：`Int32 + Int64` 被接受，结果类型可能是 `Int32`；`Int64 + Int32` 可能是
  `Int64`；`a + b` 与 `b + a` 可能不同型。混合 `Int + Float` 恒返回 `Float(64)`，`Float32`
  丢失。赋值位还允许 `Int → Float` 的隐式 widening。

这是“两种 int 不是一种”和“+- 变了”的直接证据。它不是风格问题，是类型域比业务域宽。

#### 1.2.2 路径合流丢精化

`FlowSensitiveGamma` 有 `enter_scope`/`exit_scope`/`kill`，但没有 `join`/`merge`。分支内的假设在
`exit_scope` 时按深度移除；合流后的状态没有“析取”表示。于是：

```
if x > 0 { y = x } else { y = -x }
// 合流后不知道 y >= 0；精化在这条路径上丢失
```

路径敏感只存在于单个分支内部，不跨越合流。这是自动生成代码中“看起来对、边界错”的常见来源。

#### 1.2.3 未知类型兜底

`TypeCheckResult` 的 `expr_result_types` 在无法确定调用结果类型时，IR 侧会落显式未知
`TypeRef("?")`。这不是源语言的
`Any`，但它是编译器内部的“any 洞”：IR/后端拿到未知类型后，只能按保守或动态方式处理。

FFI 的 `ExternRef`/`LibraryRef`
是不透明句柄，当前没有契约/所有权/生命周期证明。反射（RFC-033 草案）如果落地，会再开一个动态面。

#### 1.2.4 证明信任

- 失败代数只有 `ProofResult = Result<(), ProofFailure>`；没有
  `LogicSignature`、`Certificate`、`Kernel::check`。
- `layers/predicate.rs` 的 `try_implication` 把 `SMTResult::Unsat` 直接映射为
  `Some(Ok(()))`；`try_smt_solve` 把 `Unsat` 直接映射为 `Ok(())`；`Sat { model }` 直接构造
  `Disproved`。
- 证明函数是编译期执行成 `Bool`（`proof_execution.rs`），不是内核重放的证明项。
- RFC-027 的契约是“producer 交 proof/certificate → 内核重放 → 判定结果”。

#### 1.2.5 规格-实现倒挂

规范已经写入 GAT（§6.2）、条件类型（§8.1）、类型族（§8.2）、依赖记录 Σ（§8.3）；但基础可用性没有对齐：

- 记录模式在 `src/` 中搜不到生产实现（`Pattern::Record`/record
  pattern 零命中）；规范/示例里的记录解构不能作为可用特性承诺。
- 泛型约束（`T: Add`）有语料/测试，但覆盖不完整（跨模块/记录字段/嵌套约束等；#511/#519 的历史说明边界）。
- 结果：规范承诺的类型特性多于用户实际能用的特性；这是可信度问题，不是“文档超前”这么轻。

Π/Σ 核心要收编 GAT/条件类型/类型族/Σ，但必须自下而上：先让泛型约束/记录模式可用，再上 GAT/条件/类型族/完全 Π/Σ。011c 不得再写入“spec-only”特性；每个特性必须有实现/验收计划（见 §10.2c 的对照矩阵）。

#### 1.2.6 义务被静默跳过

RFC-027
§3.4 与 §12.2 要求证不出即编译错误。现行管道在六种形状下把义务整条跳过，程序无诊断通过。下表是 2026-12-12 在 revision
`60166139e` 上用 `yaoxiang-rs check` 与 `run` 实测的结果；红态判据与最小源码在
`tests/integration/type_leak_audit.rs`：

| 形状       | 最小程序                                                                                                                                                                                      | 实测                                               |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| 值未知     | `f: (y: Int) -> Int = { z: NonNeg(y) = y; return z }`（`NonNeg` 即 `{ n >= 0 }`）；对照：`y` 是常量 `0 - 5` 时报 E2030                                                                        | 通过；运行返回 `-5`                                |
| 语法位置   | 函数体写成 `{ return divide(x, y) }`、`v: Int = divide(x, y) + 1`，其中 `divide: (a: Int, b: IsPositive(b)) -> Int`；对照：函数体直接是 `divide(x, y)` 时报 E4018                             | 通过；后者运行除零 E6001                           |
| 多自由变量 | `h(p, p + 1)`，`h: (x: Int, y: SumUpTo(x, y)) -> Int`，`SumUpTo` 即 `{ s == n * 2 }`，`p` 是函数参数；对照：实参为常量 `h(3, 4)` 时报 E4018                                                   | 通过；运行返回 `4`，而类型声称 `y == 2 * x`        |
| 自环       | `mut z: NonNeg(z) = 3` 之后 `z = 0 - 5`；对照：给依赖变量赋值（`s: Inv(i, s)` 之后 `i = 7`）报 E4018                                                                                          | 通过；运行返回 `-5`                                |
| 循环不变式 | `mut s: Inv(i, s) = 0`，循环体 `s = s + 5; i = i + 1`（`Inv` 即 `{ s == i }`）；对照：同样两条赋值写在循环外报 E4018                                                                          | 通过；`n = 3` 时运行返回 `15`，而类型声称 `s == i` |
| 终止       | `while true { i = i + 1; i }` 绑定 `Terminates(0 - i)` 或 `Terminates(i)`；`while i > 0 { if c { i = i - 1 } }` 且 `i: AtMost(10, i)`。对照：有界循环上测度不递减报 E4022，无条件递增报 E4021 | 通过；运行都不终止                                 |

成因各不相同：

- **值未知与多自由变量**：义务的自由变量在当前程序点没有已知值、或调用实参折不成常量时，`checker/refinement.rs`
  直接跳过这条义务，与 §1.2.2 同根；
- **语法位置**：实参义务只在三种语句位置生成（带类型标注的绑定、赋值右侧直接是调用、表达式语句直接是调用），`return`
  之后或嵌在另一个表达式里的调用不在其中；
- **自环**：`proof/dep_graph.rs` 登记依赖时排除了变量自身，赋值给精化变量本身不触发重验证；
- **循环不变式**：循环体内的赋值不重验证。逐条赋值重验证本来也不适用于多变量不变式，正确的判据是 RFC-027
  §6
  的出口验证条件；
- **终止**：循环条件是 `true`
  时显式测度不判定；测度策略 3、4 把条件分支里的递减赋值当作每次迭代都执行。良基性证不出仍通过，是
  RFC-027a 原先允许的（只给方向、不拒绝），与 RFC-027
  §6.8、§12.2 矛盾；两份 RFC 的条款已统一为硬义务。

归类：前五行与终止的路径义务违反已写条款，属 A 类，先红后绿顺修；终止的良基性硬义务是用户可见的行为变更，属 D/F 类，落地前经用户裁决。

#### 1.2.7 SMT 翻译与语言求值不一致

`proof/smt/translate.rs` 把整数 `/` 翻成 SMT-LIB 的 `div`、`%` 翻成
`mod`。SMT-LIB 的整数除法是欧几里得除法；语言里 `/`
向零截断、`%` 取非负余数（2026-12-12 在 revision `60166139e`
上实测：`-1 / 2 = 0`、`-7 / 2 = -3`、`-7 % 2 = 1`）。两者对负被除数不一致，经
§1.2.4 的裸信通道就成了假接受：

| 最小程序                                                                                                                   | 实测                                                     |
| -------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| 谓词 `{ a >= a / 2 }`，路径条件 `-1 <= x <= 0` 内调用 `take: (a: HalfGe(a)) -> Int`；对照：常量实参 `take(0 - 1)` 报 E4018 | 通过；运行返回 `-1`——语言里 `-1 / 2 = 0`，`-1 >= 0` 为假 |

`/` 与 `%`
对负操作数的语义 SPEC 没有规定，二者的整除恒等式也不成立（`(0 - 7) / 2 * 2 + (0 - 7) % 2 = -5`）。语义由 SPEC
裁决（[B1 设计稿](./numeric-widths.md) 的 Q9）；裁决之前，验证层不翻译这两个运算符，含它们的义务返回
`Unproven`（RFC-027 §8.3）。归类：B
类（静默错配）。

### 1.3 现有 RFC 的覆盖与缺口

| RFC                                                                                                             | 已覆盖                                            | 本设计需要的缺口                                                                                            |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | 三值判定、证书/内核设计、SMT 默认 TCB 外、Σ、终止 | 内核未接生产（原型在 `src/middle/verification/`）；义务生成不穷尽（§1.2.6）；无程序间等价；证明函数信任未定 |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | 量词读数 `q ∈ {0,1,ω}`、编译期值参数、单值钉住、Σ | 无完整 Π/Σ/归纳族/证明项；无数值/路径/未知精度政策                                                          |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | 统一类型语法、宇宙层级                            | 数值名义/单位/商类型的表达面                                                                                |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | 四层模型、阶段契约、义务账本                      | 验证阶段/证书义务/L2 规格 elaboration 的位置                                                                |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | Move/Dup/借用令牌、所有权证明管道                 | 资源逻辑/IO 协议/环境公理                                                                                   |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | 测试分层与门禁                                    | 证书/内核的对抗性测试形态                                                                                   |

结论：现有 RFC 足以承载“证明管道”的骨架，但不足以承载“路径敏感 Hoare + 程序等价 + 类型精度”的完整设计。需要**修改为主、新增为辅**：内核/Γ/SMT 降级/证明函数信任改写 RFC-027；数值/路径/未知精度改写 RFC-011/010/SPEC；阶段/义务改写 RFC-039；L2 关系规范以子 RFC-027c 承载；完整 Π/Σ 核心以子 RFC-011c 承载（见 §9.9）。

### 1.4 设计目标与非目标

**目标**

0. 完整 Π/Σ 核心：依赖函数/依赖对/归纳族/证明项/宇宙/defeq/elaboration/终止/擦除；它是验证层的语言基础。
1. 内核是 `Proved` 的唯一出口；SMT/证明搜索只产出候选证书或提示。
2. 每个程序点的类型是路径敏感的状态谓词；分支合流保留析取信息。
3. 规格能表达 `pre/post`、`impl ≡ ref`、`invariant`；业务等价可写、可查。
4. 类型精度足以支撑上述规格：数值、名义、路径、未知四面不漏；义务不因语法位置或值未知而被跳过（§1.2.6）；验证层编码与语言语义一致（§1.2.7）。
5. 验收诊断：结构化诊断 → 修复 → 再验收；度量可观测。
6. 规格-实现一致：类型系统的每个 spec 特性有实现/验收计划；没有 spec-only 特性。

**非目标（本阶段）**

- 完整 IO/并发/所有权的 Hoare 逻辑（先纯函数、顺序、单资源）；
- 原生后端/翻译验证（系统级另行设计）；
- 群/商类型/单位/物理/仿真域库（L4 域库，等核心跑通）；
- Lean 的数学库/战术生态/全量 mathlib；不做通用定理证明器；
- 非程序验证所需的数学形式化。
- 不引入 LLM/外部生成器框架；LLM/工具生成的代码/规格/证明只是外部输入。

Π/Σ 核心是必要投入，不以“更强”为目标；目标是程序验收。

## 2. 核心模型

### 2.0 依赖类型核心（Π/Σ）：语言基础

验证层不是空中楼阁：它需要一个能表达“值依赖的命题/证明”的语言核心。本设计采用完整 Π/Σ，而不是当前受限子集。

| 组件        | 内容                                                  | 与现有代码的关系                                 |
| ----------- | ----------------------------------------------------- | ------------------------------------------------ |
| Π 类型      | `(x: A) -> B(x)`；依赖函数；应用；βη                  | `DepFn` 是休眠种子；`Fn` 不支持返回类型依赖      |
| Σ 类型      | `(x: A, B(x))`；依赖对；投影；Σ 记录                  | `record_model`/Σ 记录复用；`Struct` 扩展         |
| 归纳族      | `Vec(n)`、`Eq`、`Fin`、`List`；构造子/递归子/模式匹配 | `Enum`/`Struct` 是 ADT 子集；需归纳族/递归子     |
| 宇宙        | `Type_n`（内部层）；累积性；proof irrelevance         | `UniverseLevel` 是种子；需完整检查               |
| 定义相等    | βδι、η、递归子计算；归一化/可转换性                   | `defeq`/`normalize` 是种子；需类型级完整         |
| 证明项      | 命题=类型；证明=居民；擦除                            | RFC-027 的 `Certificate` 是过渡；目标=proof term |
| Elaboration | 双向检查、元变量、隐式参数、统一、错误信息            | 现有 HM 推断需迁移/共存                          |
| 终止/正性   | 结构递归/良基；归纳族正性；宇宙检查                   | 终止层已有；需内核化                             |
| 擦除        | 证明/编译期项不进入运行期布局                         | Σ witness 擦除已有；需全核                       |

**为什么必须完整**：

- L2 规格要写值依赖量词（`forall n: Nat, Vec(n) -> ...`），受限子集表达不了；
- 命题=类型、证明=项，才能让内核检查证明项，而不是只信步骤/求解器；
- 资源/协议/单位/群作用需要依赖类型承载（如文件句柄状态、货币单位、向量长度）；这些是 Π/Σ 核心要能表达的，具体域库规则在 L4，核心不实现域理论。
- 统一项世界（RFC-027 §4）要求类型/命题/证明/程序/资源共用一套项。

**代价**：

- 替换/扩展 HM 推断、单态化、`MonoType` 表示；`DepFn` 激活、Σ 记录复用；
- elaboration/defeq/终止/宇宙/归纳族是研究级工程；性能与错误信息是长期工作；
- 现有语料/测试需要迁移分类；不是“加一个特性”，是换核心。

**与验证层的关系**：

- Π/Σ 核心提供**语言/证明项**；验证层提供**程序逻辑**（State/Hoare/规格/证书）；
- 内核 = dependent type checker；`LogicSignature` = 公理/库接口；SMT/证明搜索产 proof term/lemma；
- 路径敏感 Hoare 可以作为依赖类型里的一个逻辑（命题=类型），或作为独立 judgment + 证明项；两种都要求内核检查。

### 2.1 四个概念

| 概念        | 语义                                          | 载体                                           |
| ----------- | --------------------------------------------- | ---------------------------------------------- |
| State       | 一个程序点的路径条件 + 精化 + 资源断言        | `Γ`、`Ω`、`Ρ`                                  |
| Transition  | `{P} stmt {Q}`；顺序/分支/循环/调用/IO 的组合 | Hoare 规则                                     |
| Spec        | 初始/最终状态的关系，或两个程序的关系         | `pre/post`、两端等式、不变量（Type 家族/精化） |
| Certificate | 证明项/推导序列（Π/Σ 下为 proof term）        | `Kernel::check` 类型检查                       |

两个引擎：**Producer**（符号执行/SMT/proof search，TCB 外）与
**Kernel**（唯一信任）。一个循环：**诊断 → 修复 → 再验收**。

```
程序 ──elaborate──▶ 义务 + 候选证书
                        │
              producer（TCB 外）
                        │
                        ▼
              Kernel::check(signature, proof_term, proposition, Γ)
                        │
          ┌─────────────┼─────────────┐
          ▼             ▼             ▼
       Proved(checked) Disproved(model) Unproven(reason)
          │             │             │
       编译通过       编译错误       补证据/修复
```

### 2.2 State：路径条件 + 精化 + 资源断言

State 的语义定义：

```
State = (Γ, Ω, Ρ)
Γ : 路径条件（布尔命题的合取）
Ω : 精化映射（变量/字段/项 → 约束）
Ρ : 资源断言（所有权/句柄/协议状态）
```

- `Γ` 是当前控制流路径上已成立的事实；来源是分支守卫、`assert`、`match` 模式、证据边界内的注入。
- `Ω` 把类型级精化与值级事实对齐；`Refined { base, constraint }` 是它的当前形态。
- `Ρ` 是资源/IO 层的扩展；阶段 6 前可以为空。
- State 是语义对象；实现上不必为每行物化一个对象。符号执行器维护 `(Γ, 符号状态)`，State 是读法。

**合流（join）**：分支 `if c { S1 } else { S2 }` 的出口状态是 `join(S1, S2)`：

```
Γ_out = (c ∧ Γ1) ∨ (¬c ∧ Γ2)
Ω_out = 按变量合并：保留两分支共同约束；不同约束以析取保存
Ρ_out = 资源断言必须两边一致；不一致即报错（资源不能“有时有、有时无”）
```

**路径分裂（path
split）**：当析取表达力不足（例如需要精确的整数区间）时，按分支/守卫分裂状态，分别证明同一目标。路径分裂是精确性兜底，不是默认；默认用析取合流控制状态规模。

**证据边界（barrier）**：函数体、闭包体和 `spawn`
体是证据边界。捕获环境显式携带所有权、来源、访问路径与跨任务能力；守卫证据只有在签名声明并核对后才进入任务。当前
`FlowSensitiveGamma` 已有 barrier 概念，本设计把它提升为 State 的显式规则。

**kill set**：对 `mut`
变量赋值时，kill 所有引用该变量的 Γ 事实；这是保守但 sound 的做法。路径敏感不等于“记住所有旧值”。

### 2.3 Transition：Hoare 三元组与组合

每个语句的语义是一个状态迁移：

| 语句                       | 规则（概要）                                                                                                   |
| -------------------------- | -------------------------------------------------------------------------------------------------------------- |
| 赋值 `x = e`               | `{P} x = e {∃v. x = v ∧ P[x:=v] ∧ v = e}`；kill 依赖 `x` 的事实                                                |
| 顺序 `s1; s2`              | `{P} s1 {Q}` + `{Q} s2 {R}` ⇒ `{P} s1;s2 {R}`                                                                  |
| 分支 `if c {s1} else {s2}` | 两支分别证明；出口用 §2.2 的 join                                                                              |
| 循环 `while c {s}`         | 需要不变式 `I`：回边与 `break` 出口各一条 `I ∧ c ⇒ wp(到该出口的路径, I)`，`I ∧ ¬c ⇒ Q`；终止另证（变体/测度） |
| 调用 `f(a)`                | 用 `f` 的 `pre/post` 合约；实参满足 `pre`，返回值满足 `post`                                                   |
| IO `read(f)`               | 资源协议：`{File(f, Open)} read {File(f, Open) * result ∈ domain}`（阶段 6）                                   |
| `unsafe`/FFI               | 边界合约 + 运行时校验；验证代码里不得静默穿过（阶段 6）                                                        |

**前向 vs 后向**：默认用**最强后置条件（SP）**做路径敏感推断，因为它直接产出 State；当目标规格是后置条件时，用**最弱前置条件（WP）**生成义务。两者等价，选择取决于哪边更容易自动化；不新造第二套语义。

**义务生成**：每个迁移点产生验证条件（VC）；VC 是命题，交给 producer 寻找证书；producer 交不出就
`Unproven`，不得静默放行。循环不变式/调用合约/资源协议是 VC 的输入；缺失时由人/工具补，不由编译器猜。

### 2.4 Spec：pre/post、impl ≡ ref、invariant

规格的最小面（现行 RFC-027 语法：命题是类型，证明是函数；前置/后置用精化类型）：

```
# 命题/证明（RFC-027 §4.3）
CheckoutOptEquiv: (cart: Cart) -> Type = {
    checkout_opt(cart) == checkout_ref(cart)
}
checkout_opt_equiv: (cart: Cart) -> CheckoutOptEquiv(cart) = { ... }

# 前置条件：参数精化（RFC-027 §10）
Positive: (x: Int) -> Type = { x > 0 }
g: (x: Positive(x)) -> Int = { ... }

# 后置条件：返回值依赖精化（RFC-027 §10）
NonNegative: (x: Int) -> Type = { x >= 0 }
f: (x: Int) -> (r: NonNegative(r)) = { ... }
```

`CheckoutOptEquiv` 的命题体含业务函数调用，属于 027c 关系命题；现行 RFC-027 只覆盖
`Positive`/`Sorted` 这类数据精化。已裁决**不新增关键字**：规格用 `Type` 家族/精化/证明函数；
在 Π/Σ 下命题=类型、证明=项。

**作用域**：

| 形态        | 含义                                        | 自动化                          |
| ----------- | ------------------------------------------- | ------------------------------- |
| 全称        | 对所有输入证明 `impl ≡ ref`                 | 需要归纳/不变式；最难           |
| 有界/业务域 | 在域内（如购物车 ≤ N 项）验证，附覆盖率证书 | 可用符号执行/枚举；业务上常够用 |
| 性质        | 只证不变量（库存不为负、总额=明细和）       | 最便宜；L1 可做                 |

**等价种类**：

- **观察等价**：相同输入产生相同输出（纯函数）；
- **迹等价**：相同外部交互序列（IO/协议）；
- **细化**：实现允许的行为集合 ⊆ 规格允许的行为集合；
- **翻译验证**：源 ≡ IR ≡ 机器码（系统级/后端）。

**关键边界**：编译器只能验收“相对于规格”的正确性，不能验收“规格是否符合意图”。规格由人确认；外部可以起草，但不能替代确认。这是不可消除的一步。

### 2.5 Certificate：证明项/推导、Γ

证书是“证明项”在编译期的表示：一组按签名规则排列的推导步骤，相对 `LogicSignature`
才有意义。结构与内核的检查规则见
§4.2、§4.3，这里只定一条边界。

**Γ 入参是硬要求**：`Kernel::check` 的输入是 `(Γ, proof, proposition, signature)`，`Assumption`
步必须命中入口 Γ，证书不携带假设（RFC-027
§4；修订清单 R-01、R-02）。producer 在 TCB 外时，证书若能自带假设，就可以自带
`[P]` 然后 `Assumption` 一步证出 `P`。

在 Π/Σ 下，以上步骤结构由 proof term 取代；步骤形式保留给外部 lemma/公理库（§4.9）。

**证书的生命周期**：阶段 1 由内核检查后丢弃（检查本身是目的）；阶段 4 再做跨模块缓存/增量复用（按
`signature_hash` 失效）。不在阶段 1 造“证书存储”死字段。

### 2.6 Producer / Kernel / 验收-修复闭环

- **Producer**：符号执行、SMT、proof
  search；产出候选证书/提示/反例；**TCB 外（默认）**：结论需证书/模型核验，不是指实现质量差。
- **Kernel**：确定性重放；不搜索、不猜测、不补证书；唯一的 `Proved` 出口。
- **验收-修复闭环**：外部生成代码/规格/证明 → 验收 → 结构化诊断 → 修复 → 再验收；生成的证明同样要被内核拒绝/接受；诊断必须能指导修复。

### 2.7 一个贯穿示例

业务函数：购物车总价（含折扣）。类型/函数按 RFC-011、RFC-010、RFC-027 的现行语法写：

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }   # 参考实现：逐项求和 - 折扣
total_opt: (cart: Cart) -> Money = { ... }   # 优化实现：公式/缓存

# RFC-027 §4.3：命题是类型，证明是函数
TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

> 注：`TotalOptEquiv` 的命题体含业务函数调用，属于 027c 的关系命题；现行 RFC-027 的谓词管道只覆盖
> `Positive`/`Sorted`
> 这类数据精化，不覆盖任意函数调用。已裁决**不新增关键字**：需要具名规格时用 `Type`
> 家族 + 证明函数，
> 不引入 `theorem`/`≡`。

验收路径：

1. `total_ref`/`total_opt` 的类型/单位检查：`Money` 同币种；`+` 不混宽；
2. 路径敏感义务：`cart` 非空/折扣范围/金额非负；
3. 等价证明：对 `Cart` 的结构归纳（或业务域有界验证）；每个分支的 State 由 join 合并；
4. proof term/证书由内核检查；SMT 只给 hint；
5. 修复：如果某分支总额不等，诊断给出反例/义务，外部改代码或规格。

这个例子同时覆盖类型精度、路径敏感、等价、验收闭环四个面；它是阶段 4 的垂直切片候选。

### 2.8 领域示例：模拟、物理、高精度与控制

以下示例只用 RFC-011/010/027 的现行语法（记录、类型族、精化、证明函数）。涉及业务函数调用/跨函数关系的命题属于 027c；单位/量纲属于 P7 域库；示例用注释标出，不把未落地语法写成现行语法。这些示例是验收切片，不定义核心；数值/单位/物理库在 P7，核心只提供依赖类型与证明项。

#### 2.8.1 数值模拟：阻尼谐振子

```
Vec2: Type = { x: Float, y: Float }
Oscillator: Type = { pos: Vec2, vel: Vec2, omega: Float, gamma: Float }

Energy: (s: Oscillator) -> Float = {
    kinetic = 0.5 * (s.vel.x * s.vel.x + s.vel.y * s.vel.y)
    potential = 0.5 * s.omega * s.omega * (s.pos.x * s.pos.x + s.pos.y * s.pos.y)
    return kinetic + potential
}

# 参考：解析/小步长；数值：半隐式 Euler（这里只展示接口）
step_ref: (s: Oscillator, dt: Float) -> Oscillator = { ... }
step_num: (s: Oscillator, dt: Float) -> Oscillator = { ... }

# 单步能量误差界（027c 关系命题）
StepEnergyError: (s: Oscillator, dt: Float) -> Type = {
    fabs(Energy(step_num(s, dt)) - Energy(step_ref(s, dt))) <= 0.000000001
}
step_energy_error: (s: Oscillator, dt: Float) -> StepEnergyError(s, dt) = { ... }
```

验收点：单步误差界；N 步用归纳/不变式扩展到漂移界；SMT/区间算术只给 hint，证书由内核检查。

#### 2.8.2 物理：抛体运动与水平动量守恒

```
Vec2: Type = { x: Float, y: Float }
Projectile: Type = { pos: Vec2, vel: Vec2, g: Float }
PositiveFloat: (x: Float) -> Type = { x > 0.0 }

# 单位：pos: m；vel: m/s；g: m/s^2（P7 单位域库；这里用 Float + 注释）
step: (p: Projectile, dt: PositiveFloat(dt)) -> Projectile = {
    return Projectile(
        pos = Vec2(x = p.pos.x + p.vel.x * dt, y = p.pos.y + p.vel.y * dt),
        vel = Vec2(x = p.vel.x, y = p.vel.y - p.g * dt),
        g = p.g
    )
}

HorizontalMomentum: (p: Projectile) -> Float = p.vel.x
MomentumConserved: (p: Projectile, dt: PositiveFloat(dt)) -> Type = {
    HorizontalMomentum(step(p, dt)) == HorizontalMomentum(p)
}
momentum_conserved: (p: Projectile, dt: PositiveFloat(dt)) -> MomentumConserved(p, dt) = { ... }
```

验收点：无水平外力时 `vel.x` 精确不变；竖直方向的 `g` 只影响
`vel.y`；单位换算由 P7 域库承担；跨函数等式属 027c。

#### 2.8.3 高精度数值：Kahan 求和与误差界

```
KahanState: Type = { total: Float, c: Float }

kahan_add: (s: KahanState, x: Float) -> KahanState = { ... }
sum_naive: (N: Int, xs: Array(Float, N)) -> Float = { ... }
sum_kahan: (N: Int, xs: Array(Float, N)) -> Float = { ... }

# 参考/高精度 oracle；不是运行期实现
sum_ref: (N: Int, xs: Array(Float, N)) -> Float = { ... }

KahanError: (N: Int, xs: Array(Float, N)) -> Type = {
    fabs(sum_kahan(N, xs) - sum_ref(N, xs)) <= 0.000000000001 * fabs(sum_ref(N, xs))
}
kahan_error: (N: Int, xs: Array(Float, N)) -> KahanError(N, xs) = { ... }
```

验收点：误差界是相对界；空数组/零和要单独处理；`sum_ref`
是参考实现/高精度 oracle，不能当成运行期实现；Kahan 的界依赖输入条件（示例只展示形态）。

#### 2.8.4 高精度控制：PID 抗积分饱和

```
PositiveFloat: (x: Float) -> Type = { x > 0.0 }

Pid: Type = {
    kp: Float,
    ki: Float,
    kd: Float,
    integral: Float,
    prev_error: Float,
    limit: Float
}

clamp: (x: Float, lo: Float, hi: Float) -> Float = {
    if x < lo { return lo }
    if x > hi { return hi }
    return x
}

step: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> Pid = {
    integral = clamp(c.integral + c.ki * error * dt, -c.limit, c.limit)
    derivative = (error - c.prev_error) / dt
    return Pid(
        kp = c.kp, ki = c.ki, kd = c.kd,
        integral = integral, prev_error = error,
        limit = c.limit
    )
}

next_integral: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> Float = {
    s = step(c, error, dt)
    return s.integral
}

IntegralBounded: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> Type = {
    fabs(next_integral(c, error, dt)) <= c.limit
}
integral_bounded: (c: Pid, error: Float, dt: PositiveFloat(dt)) -> IntegralBounded(c, error, dt) = { ... }
```

验收点：`limit > 0` 是前置条件；积分被 clamp 到 `[-limit, limit]`；`dt > 0`
由精化保证；比例/微分项不改变积分界；时间抖动/溢出另立资源/数值契约。

| 领域       | 类型/函数 | 命题           | 自动化                  |
| ---------- | --------- | -------------- | ----------------------- |
| 数值模拟   | 谐振子    | 单步能量误差界 | 区间/误差分析；归纳扩展 |
| 物理       | 抛体      | 水平动量守恒   | 符号化简；精确等式      |
| 高精度数值 | Kahan     | 相对误差界     | 误差分析；参考实现      |
| 高精度控制 | PID       | 积分界         | 区间/线性算术           |

## 3. 类型系统改动

### 3.1 路径敏感状态的接入

现有基础：

- `MonoType::Refined { base, constraint }` 表达精化；
- `FlowSensitiveGamma` 表达路径条件；
- `record_model` / Σ 表达记录字段依赖；
- `layers/ownership` 表达 Move/Dup/借用。

要做的接入：

1. **State 的统一读法**：`check_predicate` 的四级（direct eval / Γ / SMT
   / 证明函数）提升为“在 State 上判定命题”；`Γ`、`Ω`、`Ρ` 是同一 State 的三个投影。
2. **合流**：`FlowSensitiveGamma` 增加 `join`；分支出口保留析取；`Ω`
   合并时保留共同约束，不同约束存析取。
3. **循环不变式**：循环的 `I` 由人/工具给出（少量，不是每行），或由模板推断；缺失即 `Unproven`。
4. **调用合约**：`pre/post` 进入 State 的迁移；调用点不重复内联被调方体。
5. **Σ/资源**：记录字段/资源断言进入 `Ω`/`Ρ`；构造点/协议步产生义务。

### 3.2 数值与名义精度

**政策选择（待裁决）**：

| 方案               | 规则                                                             | 优点                                | 代价                            |
| ------------------ | ---------------------------------------------------------------- | ----------------------------------- | ------------------------------- |
| A 严格名义         | `Int32` 与 `Int64` 不可混；必须显式 `widen`/`narrow`             | 与“两种 int 不是一种”一致；证明简单 | 现有混宽代码变错误（D 类）      |
| B 显式 widening 格 | 定义 `Int8 <: Int16 <: Int32 <: Int64`；`+` 返回宽者并带溢出契约 | 少破坏；仍可证明                    | 需要格/公理；结果类型规则要固定 |
| C 维持现状         | 左操作数定型 + 宽度不敏感                                        | 零改动                              | 就是 §1.2.1 的 bug              |

**推荐**：验证代码用 A；B 作为显式 `widen` 的库。理由不是“改动面”，而是正确性：`a + b`
的类型不能依赖操作数顺序；宽度丢失会产生静默错型。

**运算符类型**：每个运算符的 domain/codomain/溢出/失败行为写进公理，而不是 hardcode 一张 widening 表。例如：

```
(+): (a: Int(w), b: Int(w)) -> { r: Int(w) | r = a + b ∧ in_range(w, r) }
checked_add: (Int(w), Int(w)) -> Option(Int(w))
```

**单位/量纲**：作为 L4 域库，不进内核；类型层提供标签/维度参数，公理层提供群/幺半群律。两种货币/两种单位不是一种。

### 3.3 unknown / any 隔离

- 源语言没有 `Any`；但 IR 的 `TypeRef("?")` 是内部 any 洞。验证代码里遇到未知类型，应报
  `Unproven`/错误，不得静默继续。
- FFI 的 `ExternRef`/`LibraryRef` 必须有契约：签名、所有权、生命周期、错误模式；边界处做运行时校验。
- 反射（RFC-033 草案）如果落地，单独定义动态边界；验证代码默认禁用。
- 原则：**unknown 只能出现在边界，不能穿过验证代码**。

### 3.4 资源/IO 类型（阶段 6）

- 资源类型：`File[Open]`、`Socket[Connected]`、`Tx[Active]`；类型携带状态/协议/足迹。
- 使用与资源：绑定量词描述使用与擦除；共享资源的 Dup/Drop 由库类型公开契约表达；`q=0` 是编译期擦除。
- 协议：`read: (File[Open]) -> (String, File[Open])`；`close` 消费句柄；`use-after-close`
  是类型错误。
- Hoare 扩展：资源断言的帧规则；组合时不相交资源可并行。
- 环境公理：文件系统/网络/DB 的语义是显式公理库；证明相对于公理；运行时监控兜底。

### 3.5 L2 关系规范（阶段 4）

- 新语义面：两端关系/证明义务；表面用现有 `Type` 家族/精化/证明函数，不新增关键字。
- 参考实现：`ref` 是可执行函数；定理断言 `impl ≡ ref`。
- 作用域：全称/有界/性质；有界验证附覆盖率证书。
- 语义：基于 State 的关系 Hoare/迹等价；纯函数用观察等价，IO 用迹等价。
- 在 Π/Σ 核心下，命题=类型、证明=项；两端等式可作身份类型/归纳族；证明函数的返回类型就是命题。
- 这是新语言表面，已裁决以子 RFC-027c 承载（见 §9.7）。

### 3.6 类型系统与证明系统的边界

- `defeq`/`normalize` 是**可信的直判规则**（受信任的归一化器），不是 producer；
- SMT 是**TCB 外 producer**（默认不采信；验证后可提升）；`unsat` 只作提示；
- `Bool` 证明函数只作迁移期兼容（解释器执行是已知信任假设）；Π/Σ 下应写返回命题的 proof
  term，由内核检查；
- 公理库是**信任面**：登记、哈希、可审计；公理越多，内核越要保持小；
- 不把环境公理藏进编译器；不把“编译器觉得对”写进规则。

## 4. 证明内核

### 4.1 LogicSignature

签名决定“什么算一步有效推导”。字段按“有消费者才实现”裁剪，不造空壳。

| 字段      | 作用                              | 阶段 1                                    | 后续                 |
| --------- | --------------------------------- | ----------------------------------------- | -------------------- |
| sorts     | 项/命题的类别；Proof/Data 空间    | 内置 Bool/Int/Type                        | 资源/单位/商类型扩展 |
| rules     | 内核可重放的规则                  | Eval/Assumption/ModelCheck/DefEq/AndIntro | 算术/协议/资源规则   |
| axioms    | 本签名接受的公理                  | 空                                        | 公理库/环境契约      |
| libraries | axiom/proof 库 manifest + hash    | 空                                        | 用户/项目库          |
| hash      | 覆盖 sorts/rules/axioms/libraries | 必填                                      | 跨模块/缓存键        |

**sorts 的边界**：`Bool`/`Int` 只提供项/命题的类别；算术理论、宽化规则在
`libraries`/`axioms`，不在核心。

**不做**：阶段 1 不实现 `LibraryRef` 的完整 manifest、不实现 `sorts` 的 `space`
分类消费。没有消费者的字段不实现，登记到后续阶段；这比造一个空壳再忘掉更诚实。

**签名可替换**：同一内核在算术签名/资源签名/构造主义签名下重放；证书携带 `signature_hash`，`check`
先验哈希。跨签名必须显式（翻译项/桥接公理/重新证明），不做隐式搬运。

### 4.2 Certificate 与 ProofStep

最小证书：

```
Certificate {
  signature_hash: ContentHash,
  proposition: Proposition,
  steps: [ProofStep],
  evidence_refs: [EvidenceRef],   // 阶段 1 为空
}

ProofStep {
  rule: RuleId,
  premises: [StepId | AxiomId | GammaId | EvidenceId],
  conclusion: Proposition,
  subst: Substitution,
}
```

阶段 1 的规则：

| Rule       | 语义                     | 内核检查                                  |
| ---------- | ------------------------ | ----------------------------------------- |
| Eval       | 命题在 Γ 下归一化为 true | 重跑归一化；不得用 producer 的布尔值      |
| Assumption | 命题是入口 Γ 的成员      | 逐条与入口 Γ 对账；证书不携带假设（R-02） |
| ModelCheck | 反例模型使命题为假       | 代入模型求值；求值为 false 才算 Disproved |
| DefEq      | 类型等式 A ≡ B           | 调用可信归一化器；失败即 Unproven         |
| AndIntro   | 由 P、Q 得 P ∧ Q         | 前提与结论结构校验                        |

`EvidenceRef`
阶段 1 不实现（证据=证明函数/公理库/库证明）。证明函数在阶段 1 走独立路径（§4.6），不伪装成内核证据。

### 4.3 Kernel::check

输入：

```
check(Γ, proof, proposition, signature) -> CheckVerdict<CheckedCertificate>
```

在 Π/Σ 内核下，`proof` 是 proof term；`ProofStep`
形式的证书保留给外部 lemma/公理库（§4.9）。原型（`src/middle/verification/kernel.rs`）的入口是
`check(&Obligation, &Certificate)`：Γ 随 `Obligation` 传入，证书不携带 Γ。

检查顺序（每一步失败都返回 `Unproven`，不 panic、不 ICE）：

1. 证书的 `signature_hash == signature.hash`；不符直接拒绝。
2. 证书的结论 `== proposition`；不符拒绝。
3. `steps.len()` 不超过重放步数硬上限；超限 `Unproven{BudgetExceeded}`。
4. 逐步重放：
   - `rule` 在 `signature.rules` 中；
   - `premises` 指向更早步骤/公理/真实 Γ/证据；
   - `subst` 应用后与 `conclusion` 同一；
   - `Assumption` 步的命题必须在真实 Γ 中；
   - `Eval`/`DefEq` 由内核重跑归一化，不读 producer 的结论；
   - `ModelCheck` 由内核代入求值，不读 producer 的 “sat”；
5. 末步 `conclusion == proposition`。
6. 返回 `Proved(checked)`；`checked` 在阶段 1 可丢弃，阶段 4 缓存。

`check`
是纯函数：同一签名、证书、命题、Γ 返回同一结果；不读时钟、不读文件、不调用求解器。预算只约束 producer 的搜索；内核重放有独立的步数上限。

### 4.4 反例核验

`SMTResult::Sat { model }` 不是 `Disproved` 的充分条件。流程：

1. producer 给 `sat + model`；
2. 内核把 model 赋值代入命题；
3. 归一化求值：
   - `false` ⇒ 生成 `Disproved(model)`（可附反例）；
   - `true`/求值失败/含未绑定符号 ⇒ `Unproven`（不得伪造反例）。

这消除“翻译失真导致假拒绝合法程序”的类别（历史 issue
561 的教训）。反例核验是内核直判规则，不依赖 producer 的模型说明。

### 4.5 SMT 降级

- `unsat` 只作为 `ProducerHint`（例如 SMT-LIB 脚本、unsat core），不作为 `Proved`。
- 在 proof-producing 适配器落地前，算术片段走内核直判规则（结构等价、常量折叠、βδι 归约）与已登记的证明库条目；SMT 的
  `unsat` 不得单独触发 `Proved`。
- `sat` 经 §4.4 核验；核验不过即 `Unproven`。
- `unknown`/超时/预算耗尽 ⇒ `Unproven`，诊断带命题/原因；不得降级为内部错误。

**行为变更**：现在靠裸 `unsat` 通过的程序，会变成
`Unproven`（E4023）。这是 D 类行为变更，需用户裁决、基线同提交再生、语料逐条分类。这是“可信”的代价，不是缺陷。

### 4.6 证明函数

现状：证明函数被编译成字节码/解释执行，返回 `Bool`；不是内核重放的证明项。

在完整 Π/Σ 下，目标形态是：证明函数返回类型是命题，函数体被 elaboration 成 proof
term，内核做类型检查。`Bool` 执行只作为**迁移期兼容**：

- 旧代码/迁移期：`Bool`
  证明函数登记为已知信任假设（解释器/IR/代码生成在信任面），在 RFC/文档中显式写出；
- 新代码：证明函数返回命题（而非 `Bool`），由内核检查 proof term；解释器不在信任基里；
- 迁移接口：`Bool` 函数可在边界用 `decide`/反射桥接成 proof term，但桥接本身也要审计；
- 不做“内核没证但函数返回 true”的静默通道。

### 4.7 公理库

- 公理必须登记在 `libraries` 的 manifest 中，带内容哈希；证书引用 `(LibraryId, AxiomId)`；
- 内置库（Int 线性算术、单位、协议）也是普通 `LibraryRef`，不硬编码信任根；
- 环境公理（文件系统/网络/DB）是显式的“与世界契约”；证明相对于契约；运行时监控/契约测试兜底；
- 公理越多，信任面越大；内核保持小，公理库按域拆分、可审计、可替换。

### 4.8 信任基清单

阶段 1 的信任基：

| 项                            | 信任地位           | 说明                                            |
| ----------------------------- | ------------------ | ----------------------------------------------- |
| 内核 `check`                  | 可信               | 必须小、纯、可审计                              |
| 归一化器/求值器（defeq/eval） | 可信               | 内核直判规则的一部分                            |
| Γ/State 的构造                | 可信               | 来自类型检查；边界注入需审计                    |
| 证明函数解释器                | **已知信任假设**   | 阶段 2 移出                                     |
| SMT 求解器                    | **TCB 外（默认）** | 只产 hint/候选；实现+翻译+假设验证/审计后可提升 |
| 后端/运行时                   | 不在证明范围       | 系统级需翻译验证（另一设计）                    |

审计要求：每个 `Proved` 路径必须能追到 `check`；grep 到任何 `SMTResult::Unsat => Ok(())`
式的旁路即失败；证明函数的信任假设在文档/代码注释中显式登记。

**信任是相对的**：`TCB 外`
不等于“不可靠”。Producer 可以被提升为可信，条件是它的实现、从程序义务到其逻辑的翻译、以及它依赖的假设都被验证/审计并纳入 TCB。默认不提升，是因为验证 Z3 + 翻译 + 量化/浮点/数组/非线性假设的代价，远大于检查证书；这是 TCB 大小的取舍，不是对 SMT 强度的否定。代码作者/生成器、规格作者、producer 是三类不同的 claim：代码 vs 规格、规格 vs 意图、producer
vs 证书；kernel 只负责最后一类。代码作者/生成器是主要 bug 源，规格作者是意图偏差源，producer 是自动化错误源；三者分别由验证、人确认、内核证书挡住。说 producer
`TCB 外`，不是说符号演算本身不可信——如果它的实现、翻译、假设都被验证，它可以进入 TCB；默认不进入是成本取舍。

### 4.9 Π/Σ 下的内核形态

完整 Π/Σ 改变内核的形态：内核不再只是“步骤重放器”，而是 **dependent type checker**。

- 命题 = 类型；证明 = 项；`Kernel::check(Γ, term, type, signature)` 做类型检查（参数顺序按 RFC-011c
  §5.8）。
- `LogicSignature` 保留为**公理/库接口**：经典公理、商、外延、SMT 引理、环境契约；不是整个类型论。
- `Certificate`/`ProofStep` 是**过渡形态**：用于外部 lemma/公理库的步骤重放；Π/Σ 内部证明用 proof
  term。
- SMT/证明搜索产出 proof term/lemma/提示；内核检查；`unsat` 不构成 `Proved`。
- 路径敏感 Hoare/程序逻辑：用依赖类型编码命题与证明，或作为独立 judgment + proof
  term；两种都由内核检查。
- 信任基更大：内核 + defeq + 宇宙/归纳族/终止/擦除 + 公理库；必须小、纯、可审计。
- 迁移：`MonoType`/HM → Π/Σ；`DepFn` 激活；`Refined` 成为谓词/精化层；Σ 记录复用。

## 5. 规格与业务等价

### 5.1 规格表面

已裁决：**不新增关键字**。规格只用现有构造；三条规则、两条通用约定与评审门禁见 §5.1a。

### 5.1a 直觉与规则预算

**直觉 = 规则压缩 + 组合可预测 + 错误可解释。**
不是“像自然语言”或“少写字”，是学完少数规则后能预测没见过的组合。

基本规格表面只有三条规则和两条通用约定：

| 类别   | 内容                                                                                                                                    | 写法                                                                                                 |
| ------ | --------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| 规则 1 | `Name: Type = { ... }` 或 `Name: (params) -> Type = { ... }` 命名类型/类型族，体是类型表达式；记录和命题都是类型表达式，`Type` 统一二者 | `Money: Type = { amount: Int, currency: Currency }`；`TotalOptEquiv: (cart: Cart) -> Type = { ... }` |
| 规则 2 | 证明是返回命题类型的函数                                                                                                                | `total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }`                                     |
| 规则 3 | 前置 = 参数类型；后置 = 返回类型                                                                                                        | `g: (x: Positive(x)) -> Int`；`f: (x: Int) -> (r: NonNegative(r))`                                   |
| 约定 1 | 大写类型、小写函数（主流命名约定；`Assert` 是类型，`assert` 是函数）                                                                    | `Money`/`total_ref`；`Assert`/`assert`                                                               |
| 约定 2 | 一个概念一种写法；只留 canonical。同义/别名标 `legacy`；非必要在实现中直接删，不保留无限期兼容                                          | 具体清单由 §10.2c 的 P0.7 矩阵定                                                                     |

“必要”只包括：已发布契约/ABI、现有语料迁移、外部工具链；其余直接删。删除按 D 类/破坏性变更登记，基线同提交再生。

除此之外没有规格专用语法：没有 `theorem`/`requires`/`ensures`/`invariant`/`Prop`/`by`
关键字（见 §9.8 D12）；循环不变式用精化变量；证明是函数，不是独立的证明语言。

**高级规则隔离**（不要求写业务规格的人记）：

- `Assert` 是编译期条件类型（RFC-011 §4.3：true → `Void`，false →
  `Never`），不是通用运行时命题包装；不进基本规格表面。
- q ∈ {0, 1, ω} 是类型级读数；编译器推断，基本规格不要求手写。
- `Terminates`/资源协议等按域库/高级文档。

**规则预算（评审门禁）**：

任何新语法提案必须回答：

1. 加了哪条规则？删了哪条旧规则？只加不删 = 拒绝。
2. 是不是现有规则的局部 desugar？引入新语义 = 不是语法优化。
3. 能否用同一形状写出 3 个跨域例子（业务/物理/控制）？
4. 新用户学 1 页规则 +
   3 个例子后，能否写出第 4 个域？AI 给 3–5 个 in-context 例子后，语法/语义通过率如何？
5. 错误信息能否用一句话说出违反的一般规则 + 最小反例 + 修法？

**已知代价**：

- 每个具名规格要两行：命题类型 + 证明函数；工具糖（snippet/formatter）可隐藏样板，但不改语法。
- `Type = { ... }`
  的体是记录还是命题，由内容（字段/表达式）决定；这是类型表达式的两种形态，不是两条规则；canonical 格式帮助阅读。
- 精化参数会重复值名（`PositiveFloat(dt)`）；这是“精化 = 类型族应用到值”的一般规则，不是特例；库别名/诊断可减轻。

**度量**：首次写规格时间、预测第 4 个域的正确率、help 查询次数、错误率；AI 的语法/语义通过率、token、修复轮数。不用“好看”作为验收。

### 5.2 等价种类与作用域

| 种类     | 规格                  | 自动化                  |
| -------- | --------------------- | ----------------------- |
| 观察等价 | 纯函数同输入同输出    | 符号执行/SMT/归纳       |
| 迹等价   | IO 交互序列相同/细化  | 会话逻辑/共归纳；阶段 6 |
| 细化     | impl 行为 ⊆ spec 行为 | 关系 Hoare；阶段 4      |
| 翻译验证 | source ≡ IR ≡ machine | 编译器后端；系统级      |

作用域三选一：全称 / 有界（业务域）/ 性质。阶段 4 先做**纯函数 + 有界/结构归纳**；全称等价在归纳模板成熟后扩展。

### 5.3 业务模板

| 业务       | 规格                                                    | 类型层抓手                    |
| ---------- | ------------------------------------------------------- | ----------------------------- |
| 购物车总价 | `total(perm(xs)) = total(xs)` + `total_opt ≡ total_ref` | 置换群作用/商类型；Money 单位 |
| 折扣/定价  | `discount` 单调、非负、总额不变式                       | 精化/区间；单位               |
| 库存       | 库存 ≥ 0；扣减不超量                                    | 精化/边界；DB 事务协议        |
| 对账       | 明细和 = 汇总；顺序无关                                 | 置换不变量；Σ 记录            |
| 权限/协议  | 操作序列符合协议                                        | 资源/协议类型（阶段 6）       |

### 5.4 规格成本

- 顶层规格不可省：参考实现、pre/post、或性质；外部可起草，人确认；
- 每行代码不写注解；只在**循环不变式/调用合约/资源协议**处补少量；
- 规格行数、自动证明比例、验证时间是产品度量；
- “简单”不等于“弱”：参考实现 + 一个 `Type` 命题/类型族往往比逻辑公式更易写、更易审。

### 5.5 与翻译验证的关系

同一套 L2 关系规范可服务两个目标：

1. 业务等价：`impl ≡ ref`；
2. 编译器翻译验证：`source ≡ IR`、`IR ≡ machine`。

系统级“no
error”要求后端可信；翻译验证把后端从信任基里挪出去（按编译逐次验证，而不是证明整个 LLVM）。这是 L2 的第二个用途，也是系统级设计的前置。

## 6. IO 与资源（阶段 6）

### 6.1 资源类型

IO 不是“把交互压扁成值”。类型携带状态/协议/足迹：

```
File: Resource
read:  (f: File[Open]) -> (String, File[Open])
close: (f: File[Open]) -> File[Closed]
```

`read`
的类型不只是“返回 String”；它声明资源状态、协议下一步、payload 的定义域。值只是协议的一步投影。

### 6.2 资源 Hoare

```
{ File(f, Open) } read(f) { File(f, Open) * result ∈ domain(File) }
{ File(f, Open) } close(f) { File(f, Closed) }
{ P * Q } c { P' * Q }        // frame：不相交资源可组合
```

- 线性/仿射：`File` 采用 Move；共享句柄按库类型的 Dup/Drop 契约复制与释放；
- 协议：`use-after-close`、`double-close`、`read-after-close` 是类型错误；
- Σ/记录：资源字段的依赖/见证擦除沿用 RFC-027 §14。

### 6.3 环境公理与监控

- 文件系统/网络/DB 的语义不在内核；作为 `libraries` 的公理登记；
- 证明结论是“如果环境遵守契约，则程序迹满足规格”；
- 无法证明的环境假设用运行时监控/契约测试兜底；证明与监控互补；
- 公理不可藏进编译器；每个环境契约有哈希、可替换、可审计。

### 6.4 并发

- `spawn`
  与共享库值需要任务作用域、Future 结果依赖、跨任务能力，以及会话类型/依赖-保证（rely-guarantee）/分离逻辑扩展；
- 死锁、活性、线性资源的并发共享是最难的部分；阶段 6 最后做；
- 先顺序、单资源、有限状态；再做多资源帧规则；最后并发。

§7 已删除（不引入 LLM/外部生成器框架）；后续编号保留，避免跨文档引用漂移。

## 8. 编译器架构与阶段

### 8.1 新增阶段

RFC-039 的阶段表是可穷举枚举。本设计需要：

| 阶段                    | 作用                                         | 归属       |
| ----------------------- | -------------------------------------------- | ---------- |
| VerificationElaboration | 把规格/精化/资源协议展开成义务与 State       | L2 前端    |
| CertificateCheck        | 内核重放证书；产出 Proved/Disproved/Unproven | L2 语义    |
| ProofExecution          | 证明函数执行（阶段 1）；阶段 2 并入内核      | L1/L2 编排 |

是否新增 `Stage` 变体，取决于 `Stage::ALL`/`ProgramKind::stages()`
的拓扑与义务账本；不得手工接线（RFC-039
§阶段契约）。阶段 1 可先把证书检查放在 TypeCheck 之后、ProofExecution 之前；阶段 2 再枚举化。

### 8.2 义务账本

- 证书/义务是跨阶段产出还是树内事实，按 `TypeCheckResult` 字段普查登记；
- 新增字段必须同步 `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture 义务表，否则
  `check-obligations.py` 红；
- 阶段 1 不把证书塞进
  `TypeCheckResult`（无跨阶段消费者）；证书检查在 sema 树内完成，避免义务账本膨胀；
- 阶段 4 的缓存/跨模块导出再登记为义务。

### 8.3 LSP / IDE

- 展示义务、反例、缺失的不变式、证书失败步骤；
- “为什么这个分支不通过”可跳转；
- 不展示 tactic 状态；
- 诊断与 E4018/E4023 同源，不另造一套；诊断/义务/证明状态是编译器 UX，不是 LLM/外部生成器框架。CI 按 sha 验收，失败不可合并。

### 8.4 缓存与增量

- 证书按 `signature_hash` + 命题 + Γ 哈希缓存；
- 阶段 4 再做；阶段 1 只保证内核检查，不做缓存；
- 缓存失效必须响亮；不得“大致兼容”。

## 9. RFC 修订包

### 9.1 原则：修改为主，新增为辅

- 能在既有 RFC 内就地修正的，改既有 RFC；
- 只有“新的语言表面/新的语义对象”才新增 RFC；
- 新增优先做**子 RFC**（027c/011c），不新开顶级 RFC；
- RFC 修订必须给依据、给反例、给状态；不以 SPEC 为依据（RFC 是 SPEC 的上游）。

### 9.2 RFC-027：内核、Γ、SMT 降级、证明函数

| 条款                        | 现状                                          | 修订                                                                              |
| --------------------------- | --------------------------------------------- | --------------------------------------------------------------------------------- |
| §4 `Kernel::check` 输入     | 三参数（signature, certificate, proposition） | 四参数 `check(Γ, proof, proposition, signature)`；`Assumption` 只引用 Γ 变量      |
| §4.2 `ProofStep.context`    | 证书自带 Γ，未与真实 Γ 对账                   | 删除该字段；`GammaVar` 必须命中入口 Γ；证书不提供假设                             |
| §4.1 `CheckVerdict`         | 与现有 `ProofResult` 并存风险                 | 公共 `CheckVerdict<Checked>`；实现 `Result<C, ProofFailure>` 适配；失败侧唯一代数 |
| §8.1 禁止 `Unsat ⇒ Proved`  | 已写                                          | 保持；验收见 §8.7                                                                 |
| §8.3 proof-producing 适配器 | 设计                                          | 阶段 2 实现；阶段 1 的 `unsat` 只作 `ProducerHint`，缺证书报 Unproven（已批准 B） |
| §4.3 证明函数               | 一类证明项                                    | Π/Σ 下要求返回命题的 proof term；`Bool` 执行仅迁移期兼容，显式登记信任假设        |
| §8.4 预算/重放              | 设计                                          | 内核重放步数硬上限独立于 producer 预算；超限报 Unproven                           |
| §4.1 `SortSpace`            | 二值 Proof/Data                               | 三值 Data/Proof/TypeLevel + space 模板；未解出报错                                |
| §13/§14 擦除/Σ              | 证书/q=0/witness；per-family space            | proof term/TypeLevel 擦除；space 模板 + TypeLevel 字段                            |

**逐条清单**：[rfc-027-revisions.md](./rfc-027-revisions.md)（P0-03）。

**状态**：用户批准 B，RFC-027 正文已按清单落地；代码修复归 P2（P2-05）与并行轨道 D。

### 9.3 RFC-011 / RFC-010 / SPEC：类型精度

| 条款        | 现状                                                 | 修订                                                                                                 |
| ----------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| 数值宽度    | `Int(w)` 存在，但算术/派发宽度不敏感                 | 核心只认 `Int(w)`/`Float(w)` 构造子；宽化/溢出/算术规则由数值库签名/公理提供；验证代码默认显式 widen |
| 隐式转换    | 赋值位允许 Int→Float；算术混合 widening 到 Float(64) | 验证代码禁止隐式转换；显式 `widen`/`to_float`；窄化必须检查                                          |
| 运算符类型  | 白名单快路径 + 接口表                                | 运算符的 domain/codomain/溢出写进公理；类型检查器用公理，不 hardcode widening 表                     |
| 路径合流    | `FlowSensitiveGamma` 无 join                         | RFC-027 §12 增加 join/析取精化；或 path split 的判据                                                 |
| 未知类型    | `TypeRef("?")` 兜底                                  | 验证代码中未知类型报错/Unproven；边界（FFI/反射）定义契约                                            |
| 义务穷尽    | 义务按语法位置与已知值选择性生成                     | RFC-027 §3.4：处理不了的形状报 `Unproven`，不得跳过                                                  |
| SMT 翻译    | `/`、`%` 按 SMT-LIB 的 `div`、`mod` 翻译             | RFC-027 §8.3：逐运算符保真；不一致的运算符不翻译                                                     |
| 单位/商类型 | 无                                                   | 作为 L4 域库，不进 RFC-011 核心；类型层提供标签/维度参数                                             |

**注意**：数值政策的 A/B 选择（严格名义 vs 显式 widening 格）是 D 类决策，需用户裁决；先做 type-leak
audit 给出红态数据。

宽度格与转换的协调设计见 [B1 设计稿](./numeric-widths.md)，待裁决项集中在其 §16。

### 9.4 RFC-039：阶段、义务、架构

| 条款                   | 现状                       | 修订                                                                                          |
| ---------------------- | -------------------------- | --------------------------------------------------------------------------------------------- |
| 阶段表                 | 12 阶段；无证书检查        | 增加 `VerificationElaboration`/`CertificateCheck` 的候选；或明确证书检查在 TypeCheck 内的位置 |
| 义务账本               | `TypeCheckResult` 字段普查 | 若证书/义务跨阶段，登记 `INVENTORY`/`NON_OBLIGATION_FIELDS`/01-architecture；阶段 1 尽量树内  |
| LSP 能力路由           | 现有语义索引               | 增加义务/反例/证书失败步骤的读取面；按登记-消费测试                                           |
| ProgramKind/Stage::ALL | 穷尽枚举                   | 新阶段必须新增变体并更新拓扑/跳过原因；不得手工接线                                           |

### 9.5 RFC-009 / RFC-009a：资源与所有权

| 条款       | 现状                             | 修订                                                |
| ---------- | -------------------------------- | --------------------------------------------------- |
| 所有权模型 | Move/Dup/借用令牌、SMT 回边      | 增加资源逻辑/协议类型（阶段 6）；所有权作为资源谓词 |
| IO/FFI     | 无资源协议                       | 句柄/协议/环境公理；`unsafe` 边界契约               |
| 并发       | spawn/共享库值与 Future 结果协议 | 任务作用域、跨任务能力、显式依赖；阶段 6 最后做     |

### 9.6 RFC-036 / RFC-013：测试与诊断

- 测试：证书/内核的对抗性测试、变异测试、覆盖率证书的测试形态，补进测试规范；
- 诊断：优先复用 E4018（精化违反）/E4023（无法证明）；证书拒绝走 `UnprovenReason::BeyondKernel`
  文案，不新增码表条目；
- 若新增码：必须同步 `locales/zh.json`/`locales/en.json` 与生成器；不在本设计阶段做。

### 9.7 子 RFC-027c：L2 关系规范

**为什么需要**：L2 需要新的**语义对象**（程序间关系/证明义务），但**不需要新关键字**；表面用现有
`Type` 家族/精化/证明函数表达，不塞进 RFC-027 的“编译期谓词”正文；子 RFC 保持 027 的契约稳定。

**范围**：

- 规格表面（Type 家族/精化/证明函数；不新增关键字）；
- 关系语义（观察等价/迹等价/细化/翻译验证）；
- 全称 vs 有界 vs 性质；
- 与 State/Hoare/证书内核的接口；
- 与翻译验证/后端的关系（只定接口，不实现后端）。

**裁决**：用户选择 B（修改 + 子 RFC-027c）。**替代方案 A**（并入 RFC-027 新增章节）已讨论，不采用。

**草案**：`rfc/draft/027c-relation-specs.md`。

### 9.8 决策表

| #   | 决策                         | 选项                                                 | 推荐                                                                               | 是否需用户裁决                 |
| --- | ---------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------ |
| D1  | `Kernel::check` 是否收 Γ     | 收/不收                                              | 收                                                                                 | 是（RFC 语义修订）             |
| D2  | 数值宽度政策（P1/数值库）    | A 严格名义/B 显式格/C 现状                           | A（验证代码）+ B 库；核心只给类型构造子；协调稿见 [B1 设计稿](./numeric-widths.md) | 是（B1 §16 待裁决；不挡 A-01） |
| D3  | 路径合流                     | 析取 join/path split                                 | 析取 join 默认，path split 兜底                                                    | 是（设计选择）                 |
| D4  | 证明函数阶段 1 信任          | Bool 执行/必须 proof term                            | 迁移期 Bool 兼容 + 显式登记；新代码 proof term                                     | 是（信任假设）                 |
| D5  | L2 载体                      | 027c/并入 027                                        | **已裁决：B（027c）**                                                              | 已裁决                         |
| D6  | 顶层规格形态                 | 两端等式/参数+返回精化/两者                          | 先两端等式 + 后置精化                                                              | 是（语义选择）                 |
| D7  | SMT 降级                     | 立即降级/等适配器                                    | 先测量（P2-09），再降级                                                            | 是（D 类）                     |
| D8  | 证书是否跨阶段/缓存          | 阶段 1 树内/直接跨阶段                               | 阶段 1 树内，阶段 4 缓存                                                           | 否（工程）                     |
| D9  | Π/Σ 核心载体                 | 011c/040/并入 011                                    | **已裁决：A（011c）**                                                              | 已裁决                         |
| D10 | Π/Σ 与验证层顺序             | 先核心/并行原型/后迁移                               | **已裁决：并行（A/B/C）**                                                          | 已裁决                         |
| D11 | SMT 信任策略                 | 小内核+证书/验证求解器+翻译/混合                     | A 小内核+证书（默认）；B/C 后续                                                    | 是（TCB 取舍）                 |
| D12 | 规格表面是否新增关键字       | 新增 theorem/requires/ensures/Prop/by / 仅用现有构造 | **已裁决：不新增关键字**（Type 家族/精化/证明函数）                                | 已裁决                         |
| D13 | 整数 `/`、`%` 的负操作数语义 | 都向零截断/都向下取整/维持现状并写进 SPEC            | 维持现状并写进 SPEC；验证层按各自语义显式改写后翻译                                | 是（SPEC 未规定）              |
| D14 | 终止良基性硬义务的诊断码     | 复用 E4021/一般性 `Unproven` 码/新码                 | 复用 E4021                                                                         | 是（实现轮）                   |
| D15 | RFC-027 §11 自动分派的去留   | 保留为设计目标/删除并统一到 §3.4                     | 删除自动分派；运行时检查由显式构造承担                                             | 是（F 类）                     |

**D2 的边界**：Π/Σ 核心只把 `Int(w)`/`Float(w)` 当作不同的类型构造子，并提供 `Nat`/`Int` 与
`add`/`mul` 的可归约项来支撑索引。宽化、溢出、算术引理和运算符结果规则由数值库的
`LibraryRef`/公理提供；核心不实现算术判定器。D2 归 P1 类型精度，不挡 A-01。

### 9.9 子 RFC-011c：完整 Π/Σ 核心

**为什么需要**：完整 Π/Σ 是新的核心类型论（Π/Σ、归纳族、宇宙、defeq、elaboration、终止、擦除），不是 RFC-011 现有“泛型/值依赖”正文的增量；并入会让 011 失去可读性/可评审性。

**范围**：

- Π/Σ、归纳族、宇宙、definitional equality、proof term、elaboration、终止/正性、擦除；
- 与 `MonoType`/HM/单态化的迁移接口；`DepFn` 激活；Σ 记录复用；
- 与 RFC-027（内核/公理库）、027c（程序逻辑）的接口。

**载体选项**：

| 选项 | 做法                     | 评价                                                              |
| ---- | ------------------------ | ----------------------------------------------------------------- |
| A    | 改 RFC-011 + 子 RFC-011c | 推荐；与 027c 同逻辑；011 保持泛型/值依赖正文，011c 承载 Π/Σ 核心 |
| B    | 新顶级 RFC-040           | 干净但新顶级；与 011 权威重叠                                     |
| C    | 全部并入 RFC-011         | 011 过载；评审困难                                                |

**裁决**：A（011c）。与 027c 同逻辑：011 保持泛型/值依赖正文，011c 承载 Π/Σ 核心。

**草案**：`rfc/draft/011c-dependently-typed-core.md`。

## 10. 实施路线

### 10.0 WBS（执行清单）

用法：每项一句陈述句；完成打勾；编号用于提交/issue；设计理由见 §1–§9，阶段细节见 §10.1–§10.10。完成 = 产出物 + 对应测试/文档 + 门禁通过；不在此重复验收细节。
进度：29/76（P0-00 至 P0-03、A-01 至 A-10、B-01 至 B-05、C-01 至 C-04、D-01、D-02、D-03、M1、M2、M3 已完成）。

#### P0 契约与测量

- [x] P0-00 写出设计纲要、三条规则与 WBS。
- [x] P0-01 写出 RFC-011c 草案（Π/Σ 核心）。
- [x] P0-02 写出 RFC-027c 草案（L2 关系与三条规则）。
- [x] P0-03 写出 RFC-027 修订清单（Γ/内核/SMT/证明函数）。

#### 里程碑 M1

- [x] M1 D1–D12 的取舍边界见 §9.8。

#### A Π/Σ 核心（P0.5/P0.6）

- [x] A-01 定义核心 Term/Type/Context/Proof 表示。
- [x] A-02 实现 Π/Σ/宇宙/累积性检查。
- [x] A-03 实现 defeq（βδι/η/递归子）。
- [x] A-04 实现双向 elaboration/元变量/隐式参数。
- [x] A-05 接 `DepFn`/`MonoType`/HM 迁移接口。
- [x] A-06 建 Π/Σ 核心测试与语料。
- [x] A-07 实现归纳族/递归子/模式匹配。
- [x] A-08 实现 proof term/`space`/擦除。
- [x] A-09 内核化终止/正性/宇宙检查。
- [x] A-10 跑对抗/变异测试。
- [ ] A-11 核心接生产：源级子集经 elaboration 进核心并回到 IR；`src/middle/dep_core`、`dep_bridge`、`verification`
      三个原型模块按 01-architecture 职责表定生产位置。
- [ ] A-12 核心整数表示（RFC-011c Q13）裁决并实现。
- [ ] A-13 legacy 路径迁移与删除（RFC-011c §5.10）。

#### 里程碑 M2

- [x] M2 Π/Σ 核心 MVP 通过。

#### B 规格-实现对账/基础可用性（P0.7）

- [x] B-01 打通泛型约束端到端（记录字段/跨模块/嵌套）。
- [x] B-02 实现记录模式与穷尽性。
- [x] B-03 收编 GAT/条件类型/类型族/Σ 到 011c。
- [x] B-04 删除非必要 legacy 别名。
  - 剩余 C5/C7/C8/C11 是语义迁移而非别名，追踪见 #632；功能优先，按阶段迁移。
- [x] B-05 建 canonical 格式与示例语料。

#### 里程碑 M3

- [x] M3 基础可用性通过。

#### C 验证层原型（并行）

- [x] C-01 在现有子集上跑义务生成/内核骨架原型。
  - 原型在 `src/middle/verification/`：规格 → 义务 → producer 候选 → 内核检查 → 三值裁决；
    证明项检查复用 `dep_core::Kernel`，不接生产判定路径。
- [x] C-02 在原型里验证三条规则规格。
  - 三条规则以核心项形状验证（记录/类型族、命题型证明函数、前置/后置即参数/返回类型）；
    surface 语法到核心项的 elaboration 属 P1/P2，原型不假装接通。
- [x] C-03 建 type-leak 红态用例。
  - 四类泄漏（宽度/合流/unknown/证明信任）在 `tests/integration/type_leak_audit.rs`
    以 manual 档常驻；红态数据用于 D 类裁决与 P1/P2 修复，默认套件不受影响。
  - 数值政策（§9.3）与 unknown 边界（§3.3）是 D 类裁决点；本项只给裁决数据，
    不改变生产判定路径。
- [x] C-04 建诊断/证明状态接口原型。
  - `ProofState`/`ObligationView` 复用 E4023/E4018，不新增码位；失败诊断带命题、原因与位置。

#### D 义务穷尽（现行管道，并行）

轨道编号与错误类型的字母无关。本轨道只改现行管道的义务生成与判定，不依赖 Π/Σ 核心。

- [x] D-01 建义务丢失红态用例。
  - §1.2.6 的六种形状与 §1.2.7 的翻译不保真在 `tests/integration/type_leak_audit.rs`
    建档；未修复形状以 manual 档常驻，转绿后迁入默认通道；
    本项只给判据，不改变生产判定路径。
- [x] D-02 义务生成覆盖全部表达式位置；处理不了的形状报 `Unproven`，不得跳过。
  - 统一表达式走查覆盖控制流与复合表达式；无法形式化的实参报 E2031，语法位置审计
    已迁入默认通道。
- [x] D-03 值未知与多自由变量的义务不得跳过：判不出即 `Unproven`。
  - 未知值与多元符号约束照常进入三值判定；柯里外层与导入调用无法对齐时
    保守报 E2031，合法精化证据继续通过；循环出口验证仍由 D-05 处理。
- [ ] D-04 精化变量自环：赋值后重新验证它自己的类型约束。
- [ ] D-05 循环不变式按出口整体验证（回边、`break`）；循环体内不以不变式为假设。
- [ ] D-06 终止义务 fail-closed：`while true` 上的显式测度照常判定，良基性与递减都必须
      `Proved`，测度按路径判定。
  - 良基性硬义务是用户可见的行为变更（D/F 类），落地前经用户裁决；`explicit_termination_measure.yx`
    随之改写。
- [ ] D-07 SMT 翻译逐运算符保真对偶测试；不保真的运算符不翻译。
- [ ] D-08 再生语料/IR 基线，行为变更按语义修正分流登记。

#### P1 类型精度

- [ ] P1-01 修数值宽度与运算结果类型。
- [ ] P1-02 加显式 widening/narrowing。
- [ ] P1-03 加路径合流 join/析取。
- [ ] P1-04 收紧 unknown/`TypeRef("?")`。
- [ ] P1-05 加名义类型用例并先红后绿。
- [ ] P1-06 再生语料/IR 基线。

#### P2 内核

- [ ] P2-01 建 kernel 模块与接口。
- [ ] P2-02 接 proof term/defeq/宇宙/归纳族/终止/擦除。
- [ ] P2-03 接 LogicSignature 公理/库。
- [ ] P2-04 接 Γ/Assumption/ModelCheck。
- [ ] P2-05 把 SMT 降级为 hint/证书。
- [ ] P2-06 跑伪造/篡改/未登记公理的对抗测试。
- [ ] P2-07 跑撤内核必红的变异测试。
- [ ] P2-08 proof-producing 适配器：`linarith` 等规则登记进签名，`unsat` 展开成可重放步骤。
- [ ] P2-09 测量 SMT 降级的影响面：现行语料里仅靠 SMT 蕴含级通过的义务清单（D7 的「先测量」）。

#### P3 路径状态

- [ ] P3-01 接 State 三投影。
- [ ] P3-02 加分支 join/析取。
- [ ] P3-03 接循环不变式与调用合约。
- [ ] P3-04 跑语料零漂移/分类。

#### P4 L2 切片

- [ ] P4-01 实现三条规则规格表面（含谓词体的量词形态与绑定变量形态，RFC-027「语法」的实现状态）。
- [ ] P4-02 写参考/优化实现。
- [ ] P4-03 做纯函数/有界/结构归纳检查。
- [ ] P4-04 跑通一条业务等价定理。
- [ ] P4-05 度量规格行数/自动证明/验证时间。

#### 里程碑 M4

- [ ] M4 内核 + L2 切片在核心上跑通。

#### P6 IO/资源

- [ ] P6-01 实现资源类型/协议。
- [ ] P6-02 实现资源 Hoare/帧规则。
- [ ] P6-03 建环境公理/运行时监控。
- [ ] P6-04 跑顺序单资源→多资源→并发。
- [ ] P6-05 建 use-after-close 等拒绝用例。

#### P7 域库

- [ ] P7-01 做业务域垂直切片。
- [ ] P7-02 做系统域垂直切片。
- [ ] P7-03 做仿真域垂直切片。

#### X 横切

- [ ] X-01 做 canonical formatter。
- [ ] X-02 做 LSP/诊断/证明状态。
- [ ] X-03 建示例语料与工具链示例。
- [ ] X-04 接 CI/sha 验收门禁。
- [ ] X-05 同步 RFC/SPEC 文档。
- [ ] X-06 每阶段按规则预算复盘。

### 10.1 阶段总表

| 阶段                         | 任务                                                                                                 | 依赖          | 验收                                                              | 风险         |
| ---------------------------- | ---------------------------------------------------------------------------------------------------- | ------------- | ----------------------------------------------------------------- | ------------ |
| P0 契约与测量                | 本文定稿；type-leak audit 红态用例；RFC-027c/011c 修订草案                                           | —             | 决策表 D1–D15 有结论；audit 有失败清单/分类                       | 决策拖延     |
| P0.5 Π/Σ 核心骨架            | Π/Σ、宇宙、defeq、elaboration；DepFn 激活；MonoType/HM 迁移接口                                      | P0 的 D9      | 依赖函数/对、宇宙、defeq 端到端；语料迁移分类                     | 最大工作单元 |
| P0.6 归纳族/证明项/终止      | 归纳族/递归子/proof term/终止/正性/擦除                                                              | P0.5          | Vec/Eq/Fin 归纳族；proof term 检查；终止/正性/擦除                | 研究级       |
| P0.8 义务穷尽（并行轨道 D）  | 现行管道 fail-closed：义务位置、未知值、多自由变量、自环、循环出口验证条件、终止硬义务、SMT 翻译保真 | —             | 红态用例转绿；合法程序零回归（或逐条 D 类裁决）；基线同提交再生   | 破坏性       |
| P1 类型精度（Π/Σ 核心上）    | 数值宽度/隐式转换/路径合流/unknown；红→绿；基线                                                      | P0.5、D2/D3   | 红态用例转绿；合法程序零回归（或逐条 D 类裁决）；数值宽度走库策略 | 破坏性       |
| P2 内核（dependent checker） | proof term 检查/defeq/宇宙/归纳族/终止/擦除；LogicSignature 公理库；SMT 降级；对抗测试               | P0.5/P0.6、P1 | proof term 类型检查；伪造/未登记公理拒绝；无旁路 Proved           | 信任面增大   |
| P3 路径状态                  | State/join；分支析取；循环不变式接口；与 P1/P2 接线                                                  | P1、P2        | `if` 后精化保留；循环不变式可检查；语料零漂移或分类               | 状态爆炸     |
| P4 L2 切片                   | Type 家族/精化/证明函数；ref/opt；纯函数+有界/结构归纳；证书内核；度量                               | P2、P3        | 一条业务等价定理通过；规格行数/自动证明率/验证时间有数            | 规格成本     |
| P6 IO/资源                   | 资源类型/协议/帧/环境公理；顺序单资源→多资源→并发                                                    | P2、P3        | use-after-close 等类型错误；环境契约可审计                        | 并发最难     |
| P7 域库                      | 业务（Money/置换）/系统（资源）/仿真（张量/单位/守恒）                                               | P4、P6        | 每个域一条垂直切片；度量                                          | 范围蔓延     |

### 10.1a 并行轨道（已裁决）

D10 选择并行。轨道如下（D 轨道于 2026-12-12 义务丢失审计后增设）：

| 轨道                       | 内容                                                                                 | 起止 | 合并点                          |
| -------------------------- | ------------------------------------------------------------------------------------ | ---- | ------------------------------- |
| A Π/Σ 核心                 | P0.5/P0.6：Π/Σ、归纳族、宇宙、defeq、elaboration、proof term                         | P0 → | M2 核心 MVP                     |
| B 规格-实现对账/基础可用性 | 泛型约束/记录模式可用；GAT/条件/类型族/Σ 收编                                        | P0 → | M1 边界；M3 基础可用            |
| C 验证层原型               | type-leak audit；内核骨架；L2 规格草案；在现有子集上原型                             | P0 → | M2/M3 后接内核；M4 L2 切片      |
| D 义务穷尽                 | 现行管道 fail-closed：义务生成穷尽、自环、循环出口验证条件、终止硬义务、SMT 翻译保真 | P0 → | 不依赖 A/B/C，可先于 P1/P2 落地 |

合并点：

- M1：D1–D12 的取舍边界见 §9.8；D2 归 P1 数值库策略；
- M2：Π/Σ 核心 MVP（Π/Σ/defeq/elaboration）可用，C 轨道迁到核心；
- M3：基础可用性（泛型约束/记录模式）通过；A/B 对齐；
- M4：内核 + L2 切片在核心上跑通。
- D 轨道不设里程碑：各项直接并入现行管道，`tests/integration/type_leak_audit.rs`
  第 5、6 类随之转绿。

轨道之间不互相阻塞；接口/契约在 M1 对齐。任何轨道不得把“spec-only 特性”带进合并。

P5 已删除（不引入 LLM/外部生成器框架）；P6/P7 编号保留。

### 10.2 P0：契约与测量

产出：

- 本文（设计纲要）定稿；
- RFC-027 修订清单（Γ 入参、SMT 落地判据、证明函数信任）；
- RFC-011/010/SPEC 修订草案（数值/路径/未知）；
- RFC-011c 草案（Π/Σ 核心）；
- RFC-039 阶段/义务修订草案；
- 决策表 D1–D12 的结论。

不做：生产代码变更；只做 scratch 批次树的临时补丁/测量。

### 10.2a P0.5：Π/Σ 核心骨架

任务：

1. Π/Σ 类型表示与检查；`DepFn` 激活；`MonoType`/HM 迁移接口；
2. 宇宙/累积性/`space`/proof irrelevance；
3. definitional equality（βδι/η/递归子）；归一化/可转换性；
4. elaboration：双向检查/元变量/隐式参数/错误信息；
5. 测试：依赖函数/对、宇宙、defeq；现有语料迁移分类。

验收：依赖函数/对、宇宙、defeq 端到端；迁移清单/分类；不破坏现有语料（或逐条裁决）。

### 10.2b P0.6：归纳族/证明项/终止

任务：

1. 归纳族/递归子/模式匹配（Vec/Eq/Fin/List）；
2. proof term / `space` / proof irrelevance / 擦除；
3. 终止/正性/宇宙检查内核化；
4. 与 RFC-027 内核/公理库接口。

验收：归纳族/递归子端到端；proof term 检查；终止/正性/擦除判据；对抗测试。

### 10.2c P0.7：规格-实现对账（并行轨道 B）

任务：

1. 对照矩阵：类型系统 spec 的每个特性 × 规范章节 × 实现位置 × 测试 × 目标阶段；
2. 泛型约束：`T: Add` 端到端（记录字段/跨模块/嵌套）；修缺口；
3. 记录模式：parser/checker/穷尽性；从零到可用；
4. GAT/条件类型/类型族/Σ：收编到 011c；不能收编的显式延期/删除；
5. 规则：011c 不新增 spec-only 特性；每个特性有实现/验收计划。
6. canonical/legacy/删除：每个同义/别名定 canonical；legacy 非必要直接删；删除登记 D 类。

验收：矩阵完整；泛型约束/记录模式端到端通过；GAT/条件/类型族/Σ 有去向；无 spec-only 特性。

### 10.2d P0.8：义务穷尽（并行轨道 D）

现行管道在内核落地之前就必须做到「处理不了的义务报错」。本轨道只改现行管道的义务生成与判定，不依赖 Π/Σ 核心。

任务：

1. 义务生成覆盖全部表达式位置；处理不了的形状报 `Unproven`；
2. 值未知、多自由变量的义务不得跳过；
3. 精化变量自环：赋值后重新验证；
4. 循环不变式按出口整体验证（回边、`break`），循环体内不以不变式为假设；
5. 终止义务 fail-closed：`while true` 上的显式测度照常判定，良基性与递减都必须
   `Proved`，测度按路径判定；
6. SMT 翻译逐运算符保真对偶测试；不保真的运算符不翻译；
7. 语料与 IR 基线再生，行为变更按语义修正分流登记。

验收：`type_leak_audit.rs`
第 2、5、6 类转绿且断言不变；对照程序仍报原诊断码；原先符合规范的程序零回归（因跳过义务而通过的语料逐条分类，A
类修实现、D/F 类先裁决）；终止硬义务经用户裁决后落地，`explicit_termination_measure.yx`
改写为带下界精化的正例并补负例。

### 10.3 P1：类型精度（Π/Σ 核心上）

数值宽度与隐式转换的实现位置以 [B1 设计稿](./numeric-widths.md) 为准；核心只把 `Int(w)`/`Float(w)`
当作不同的类型构造子（§9.8 的 D2 边界），不实现算术判定器。

任务：

1. 数值宽度：`Int32+Int64`
   两个顺序、`Int32*Int32`、`Mod`、`Float32+Float64`、`Int+Float`；先红后绿；
2. 隐式转换：赋值位 Int→Float；显式 `widen`/`narrow`；
3. 路径合流：`y = if x > 0 { x } else { -x }` 后 `y >= 0`；析取 join 或 path split；
4. unknown：`TypeRef("?")` 在验证代码中报错/Unproven；FFI 契约；
5. 名义：`UserId`/`OrderId`、`Int`/`Count` 混用。

验收：每条红态用例先红后绿；合法程序零回归（D 类逐条裁决）；语料/IR 基线同提交再生。

### 10.4 P2：内核（dependent type checker）

任务：

1. 内核 = dependent type checker：proof term 检查、defeq、宇宙/归纳族/终止/擦除；
2. `LogicSignature` 作为公理/库接口（经典/商/外延/SMT 引理/环境契约）；
3. `Certificate`/`ProofStep` 保留为外部 lemma 的过渡；
4. `predicate.rs` 接入：`Unsat`→hint；`Sat`→ModelCheck；`Proved`→内核；
5. 对抗/变异测试：篡改/换哈希/未登记公理/伪 Γ/坏模型/超预算；撤掉内核必须红。

6. proof-producing 适配器（P2-08）与 SMT 降级影响面测量（P2-09）。

验收：proof term 类型检查；伪造/未登记公理拒绝；无旁路 `Proved`；SMT 结论不构成 Proved；RFC-027
§8.3/§8.7 更新；D 类行为变更经裁决。

### 10.5 P3：路径状态

任务：

1. `State = (Γ, Ω, Ρ)` 的统一读法；`check_predicate` 提升；
2. `FlowSensitiveGamma::join`；分支析取；kill/barrier 规则；
3. 循环不变式接口（人/工具给，编译器不猜）；
4. 与 Σ/资源断言的接线；
5. 测试：分支合流、循环不变式、路径分裂。

验收：合流后精化保留；义务生成穷尽，处理不了的形状报 `Unproven`；循环不变式可检查；不把未知当已知。

### 10.6 P4：L2 切片

任务：

1. 规格表面最小面（Type 家族/精化/证明函数；不新增关键字），含谓词体的量词形态与绑定变量形态；
2. 参考实现 + 优化实现 + 定理；
3. 纯函数/有界/结构归纳的检查器；
4. proof term/证书内核检查；
5. 度量：规格行数/自动证明比例/验证时间。

验收：一条业务等价定理通过；失败有反例/义务诊断；不静默放行。

### 10.8 P6：IO/资源

任务：

1. 资源类型/协议；线性/仿射；
2. 资源 Hoare/帧规则；
3. 环境公理库/运行时监控；
4. 顺序单资源→多资源→并发。

验收：use-after-close/double-close/协议顺序被类型/证明拒绝；环境契约可审计。

### 10.9 P7：域库

- 业务：Money/单位/置换不变量/对账；
- 系统：资源/协议/FFI 契约/并发；
- 仿真：张量/单位/守恒/参考 kernel 等价。

每个域只做一条垂直切片；不以“域库全量”作为阶段验收。

### 10.10 现在不要做

- Lean 的数学库/战术生态/全量 mathlib（不做通用定理证明器）；
- 完整 IO/并发 Hoare（阶段 6）；
- 群/商类型/单位/物理/仿真的核心实现（只做域库切片时再动）；
- 原生后端/翻译验证（系统级另立）；
- 非程序验证所需的数学形式化。
- 不引入 LLM/外部生成器框架；LLM/工具生成的代码/规格/证明只是外部输入。

## 11. 验收与度量

### 11.1 内核 soundness

| 测试                                 | 预期                        |
| ------------------------------------ | --------------------------- |
| 篡改证书步骤结论                     | Unproven                    |
| proof term 类型不符                  | Unproven                    |
| 未登记公理/库条目                    | Unproven                    |
| 换 signature_hash                    | Unproven                    |
| 未登记规则                           | Unproven                    |
| 证书自带伪 Γ / Assumption 不在真实 Γ | Unproven                    |
| Sat 模型不满足命题取反               | Unproven（不得 Disproved）  |
| 超过重放步数                         | Unproven                    |
| 合法证书                             | Proved，且 `checked` 可复现 |

对抗性测试必须带“先红后绿”证据；撤掉内核必须红（变异测试）。

### 11.2 类型精度

- 数值：两个操作数顺序、宽度、混合、`Mod`、`Float32/Float64`；
- 路径：合流后的析取/精化；
- unknown：验证代码拒绝；
- 名义：类型混用拒绝/显式转换。
- 义务：§1.2.6 的六种形状全部报错（并行轨道 D）；

### 11.3 端到端

- 业务等价定理（P4）通过；
- 规格行数/自动证明比例/验证时间/误报率有实测；
- 失败诊断可行动。

### 11.4 门禁

改代码：

```
cargo fmt
cargo clippy --all --all-features --all-targets -- -D warnings
python scripts/dev/testsuite.py run fast
python scripts/ci/check-test-channel.py
python scripts/ci/check-obligations.py
python scripts/ci/check-boundary.py --strict
python scripts/ci/check-fanout.py --strict
python scripts/ci/check-docs-truth.py
python scripts/ci/check-docs-refs.py
```

改文档：

```
cd docs
pnpm docs:build
pnpm lint:md
pnpm format:md:check
```

改 RFC 另跑：

```
python scripts/rfc/check_tracking.py
```

### 11.5 基线与行为变更

- P1/P2 改变行为（宽度拒绝、SMT-only 变 Unproven）属 D 类：用户裁决 + 基线同提交再生 +
  diff 人工 review；
- 并行轨道 D 的行为变更分两类：违反已写条款的（§1.2.6 前五行、终止的路径义务）按 A 类先红后绿；终止良基性硬义务按 D/F 类先裁决。
- 语料/IR 快照不得“红了就改”；先分类再改；
- 不删测试换绿灯；测试退役走三扇门（条款/病史/证明）。

## 12. 风险与开放问题

### 12.1 风险

| 风险             | 说明                                            | 缓解                                                            |
| ---------------- | ----------------------------------------------- | --------------------------------------------------------------- |
| 一般等价不可判定 | 全称等价对任意程序不可能自动                    | 限定片段/有界/性质；Unproven 而非乱判                           |
| 规格瓶颈         | 业务意图形式化成本高；规格错则证明错            | 外部起草 + 人确认；参考实现降低门槛                             |
| 信任链           | 内核可信，但解释器/后端/环境不在证明内          | 阶段 1 显式登记；阶段 2 证明项；系统级翻译验证                  |
| Π/Σ 核心         | elaboration/defeq/终止/宇宙/归纳族/迁移是研究级 | P0.5/P0.6 分阶段；先 Π/Σ/defeq/elaboration；归纳族/证明项后置   |
| 性能             | 证书生成/重放/缓存可能拖慢编译                  | 预算/增量/缓存；先小片段                                        |
| 外部证明生成错误 | 外部证明默认 TCB 外                             | 内核拒绝；诊断修复；不静默                                      |
| 公理错误         | 公理错则证明无意义                              | manifest/hash/审计；内核小；公理按域拆                          |
| 范围蔓延         | 业务/系统/仿真/群/单位都想做                    | 一核多库；每阶段一条垂直切片                                    |
| 规格-实现倒挂    | 规范超前，基础特性不可用                        | §10.2c 对照矩阵；基础可用性并行轨道；011c 不新增 spec-only 特性 |
| RFC 流程         | 修订/新增 RFC 的评审成本                        | 先 027c/011c；修订为主                                          |

### 12.2 开放问题

1. 顶层规格先做 `impl ≡ ref` 还是 pre/post？（D6）
2. 有界验证的“覆盖率证书”形态与可信度？
3. 路径合流的析取规模控制（剪枝/抽象）？
4. 证明函数的类型化证明项如何与现有 `Bool` 证明函数兼容？
5. 资源/IO 的环境公理由谁维护、如何版本化？
6. 群/商类型/单位进入 L4 的时机与接口？
7. 翻译验证的后端接口与系统级路线？
8. 证书缓存/跨模块导出的契约（阶段 4）？
9. SMT 信任策略：小内核+证书 / 验证求解器+翻译进 TCB / 混合？（D11）
10. 整数 `/`、`%` 对负操作数的语义（D13）：SPEC 未规定，现行 `/` 向零截断而 `%` 取非负余数；
11. 终止良基性硬义务的诊断码（D14）；
12. RFC-027 §11 自动分派的去留（D15）；
13. 核心整数表示与 q 的决定方式（RFC-011c Q13、Q14）；
14. wasm 下终止义务未判定时的现行行为未实测，目标行为是按证不出报错（RFC-027「开放问题」）。

### 12.3 未核实

- §1.2.1–§1.2.5 引用的现有行为来自仓库检索/阅读，以 `tests/integration/type_leak_audit.rs`
  的红态用例为准；§1.2.6、§1.2.7 是 2026-12-12 在 revision `60166139e` 上的实测。
- RFC 条款的行号/章节号以当前 `dev` 的正文为准；修订前重新核对。
- 性能/覆盖率数字在 P4 之前没有实测，不得写死目标。

## 13. 附录

### 13.1 术语

| 术语               | 含义                                                                       |
| ------------------ | -------------------------------------------------------------------------- |
| State              | 程序点的路径条件 + 精化 + 资源断言                                         |
| Transition         | Hoare 三元组 `{P} stmt {Q}`                                                |
| Spec               | pre/post、两端等式、不变量（用 Type 家族/精化表达）                        |
| Certificate        | 证明项/推导序列（Π/Σ 下为 proof term）                                     |
| Producer           | TCB 外、产出候选证书/提示的组件（SMT/符号执行/证明搜索）；不是指实现不可靠 |
| Kernel             | 唯一可信的证明检查器/重放器                                                |
| CheckedCertificate | 内核验证过的证书                                                           |
| VC                 | 验证条件                                                                   |
| SP/WP              | 最强后置条件/最弱前置条件                                                  |
| Γ/Ω/Ρ              | 路径条件/精化映射/资源断言                                                 |
| Π 类型             | 依赖函数类型 `(x: A) -> B(x)`                                              |
| Σ 类型             | 依赖对 `(x: A, B(x))`                                                      |
| 归纳族             | 索引归纳类型（Vec/Eq/Fin）                                                 |
| 证明项             | 命题的居民；Curry-Howard                                                   |
| elaboration        | 隐式参数/元变量/双向检查                                                   |
| defeq              | βδι/η/递归子归约后的定义相等                                               |
| 宇宙               | Type_n（内部层）；防 Girard 悖论；命题与数据共用宇宙，由 `space` 读数区分  |
| 擦除               | 证明/编译期项不进入运行期                                                  |

LLM/工具/人写出的代码、规格、证明是外部输入，不是编译器组件；编译器只提供验收与诊断。

### 13.2 示例：购物车总价

```
Currency: Type = { code: String }
Money: Type = { amount: Int, currency: Currency }
LineItem: Type = { unit_amount: Money, qty: Int }
Cart: Type = { items: List(LineItem), discount: Money }

total_ref: (cart: Cart) -> Money = { ... }
total_opt: (cart: Cart) -> Money = { ... }

TotalOptEquiv: (cart: Cart) -> Type = {
    total_opt(cart).amount == total_ref(cart).amount and total_opt(cart).currency.code == total_ref(cart).currency.code
}
total_opt_equiv: (cart: Cart) -> TotalOptEquiv(cart) = { ... }
```

验收点：同币种；非负；折扣范围；优化前后等价；proof term/证书内核检查。

> 已裁决不新增关键字：规格用 `Type` 家族 + 证明函数；现行语法以 RFC-027 §4.3 为准。

### 13.3 文档地图

| 文档                                                                                                            | 作用                               |
| --------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| [RFC-027](../../rfc/accepted/027-compile-time-evaluation-types.md)                                              | 证明管道/内核/Σ/终止               |
| [RFC-011](../../rfc/accepted/011-generic-type-system.md)                                                        | 量词读数/值依赖/Σ                  |
| [RFC-010](../../rfc/accepted/010-unified-type-syntax.md)                                                        | 统一类型语法/宇宙                  |
| [RFC-039](../../rfc/accepted/039-compiler-architecture.md)                                                      | 四层/阶段/义务                     |
| [RFC-009](../../rfc/accepted/009-ownership-model.md) / [009a](../../rfc/accepted/009a-borrow-proof-pipeline.md) | 所有权/借用证明                    |
| [RFC-036](../../rfc/accepted/036-test-framework.md)                                                             | 测试/门禁                          |
| [SPEC type-system](../../reference/language-spec/type-system.md)                                                | 类型系统规范                       |
| [01-architecture](../architecture/01-architecture.md)                                                           | 分层/阶段/义务                     |
| [03-ir-and-criteria](../architecture/03-ir-and-criteria.md)                                                     | 判据/语义修正分流                  |
| [rfc-027-revisions.md](./rfc-027-revisions.md)                                                                  | RFC-027 逐条修订与验收映射         |
| [B1 数值宽度与转换设计](./numeric-widths.md)                                                                    | 宽度格/转换/溢出；待裁决项在其 §16 |
| [test-specification](../test-specification.md)                                                                  | 测试写法/准入                      |
| [coding-rules](../coding-rules.md)                                                                              | 代码规则                           |
| [docs-rules](../docs-rules.md)                                                                                  | 文档规则                           |

代码入口：`src/frontend/core/sema/proof/`（证明管道）、`layers/predicate.rs`（精化）、`layers/equivalence.rs`（判等）、`judgement.rs`（判定点）、`proof_execution.rs`（证明函数）、`src/driver/stage.rs`（阶段）、`src/driver/obligations.rs`（义务账本）。

### 13.4 变更清单（实施时同步）

| 类别       | 文件/目录                                                                                                                                        | 变更                                                                       |
| ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------- |
| Π/Σ 核心   | `src/middle/dep_core/`、`src/middle/dep_bridge/`（原型，无生产调用点）                                                                           | Π/Σ/宇宙/defeq/归纳族/证明项/擦除；MonoType/HM 迁移                        |
| 内核       | `src/middle/verification/`（原型，无生产调用点）；生产接入位随 P2-01 定                                                                          | 义务、`LogicSignature`、证书、producer 候选、内核检查；接入 `predicate.rs` |
| 证明类型   | `src/frontend/core/sema/proof/`                                                                                                                  | CheckVerdict；证书/命题类型；Γ 入参                                        |
| 精化层     | `src/frontend/core/sema/layers/predicate.rs`                                                                                                     | 接入内核；SMT 降级；ModelCheck                                             |
| 义务穷尽   | `sema/checker/refinement.rs`、`sema/proof/dep_graph.rs`、`sema/proof/smt/translate.rs`、`sema/layers/predicate.rs`、`sema/layers/termination.rs` | 义务生成穷尽；自环；循环出口验证条件；终止硬义务；翻译保真                 |
| 路径状态   | `assumptions.rs`、`checker/refinement.rs`                                                                                                        | join；State 读法；循环不变式                                               |
| 基础可用性 | parser/checker/pattern 匹配                                                                                                                      | 泛型约束端到端；记录模式；穷尽性                                           |
| 数值精度   | `operators.rs`、`inference/expressions/mod.rs`、`solver.rs`、`operator_interfaces.rs`                                                            | 宽度名义；显式 widening；运算符公理                                        |
| 未知类型   | `types.rs`、`checker/interface.rs`、IR/lower                                                                                                     | `TypeRef("?")` 收紧；FFI 契约                                              |
| L2         | 语法/前端/检查器                                                                                                                                 | Type 家族/精化/证明函数；垂直切片                                          |
| 诊断       | `codes/e4xxx.rs`、`locales/*`                                                                                                                    | 复用 E4018/E4023；必要时新增                                               |
| 阶段/义务  | `driver/stage.rs`、`driver/obligations.rs`、01-architecture                                                                                      | 新阶段/义务登记                                                            |
| 测试       | `sema/kernel/tests/`、`layers/tests/`、`tests/integration/`                                                                                      | 对抗/变异/端到端                                                           |
| 基线       | `tests/baselines/`、`src/middle/ir/tests/snapshots/`                                                                                             | D 类变更同提交再生                                                         |
| 文档       | RFC-027/011/010/039、SPEC、本设计                                                                                                                | 修订/新增 027c/011c                                                        |

### 13.5 非目标与后续

本设计完成后，后续工作单元（不在本文范围）：

- 完整 IO/并发/所有权的 Hoare 逻辑；
- 原生后端/翻译验证/系统级；
- 群/商类型/单位/物理/仿真域库；
- Lean 数学库/战术生态（不做通用定理证明器）。

---

## 14. 结论

本设计的核心是一句话：**程序是状态迁移，类型是路径敏感的状态谓词，规格是关系，证书由小内核检查，SMT/证明搜索默认在 TCB 外，结论需证书；可验证后提升。**
它以完整 Π/Σ 为语言基础，把类型/证明/程序逻辑/所有权/自动化组合成一个可审计的验收编译器。它不是 Lean 克隆；差异化在程序逻辑与验收工程。

优先级：**先 Π/Σ 核心，再类型精度，再内核，再路径状态，再 L2 切片，最后 IO/资源/域库。**
工程上按并行轨道：A
Π/Σ 核心、B 规格-实现对账/基础可用性、C 验证层原型；M1 边界先落地，避免“规范承诺 > 实现可用”。
任何阶段都不以“更强的设计”作为卖点；以“证书可通过内核、诊断可修复、类型不漏”为验收。

本文是设计纲要；RFC 修订以第 9 节为清单，实施以第 10 节为路线。下一步是并行轨道 D（§10.0 的 D-04 起，现行管道的义务穷尽）与核心接生产（A-11 起，RFC-011c）。
