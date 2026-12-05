# 编译器架构 · 附属设计文档

> 本目录展开 [RFC-039 编译器架构](../../rfc/accepted/039-compiler-architecture.md) 定义的四层契约。
> 每篇只写**当前生效的规范与代码事实**：不记录设计过程、实施批次、历史缺陷或已废弃方案。

## 阅读顺序

| 顺序 | 文档                                                            | 解决什么问题                                                              |
| ---- | --------------------------------------------------------------- | ------------------------------------------------------------------------- |
| 1    | [RFC-039 正文](../../rfc/accepted/039-compiler-architecture.md) | 四层模型、阶段契约、判据分级、术语表                                       |
| 2    | [HOWTO.md](../HOWTO.md)                                         | 实现者手册：动工前自检表与补丁判定                                         |
| 3    | [coding-rules.md](../coding-rules.md)                           | 三条禁令、D0–D4 决策程序、红线与 review 清单（规则本体）                   |
| 4    | [01-routing.md](01-routing.md)                                  | 加一个特性该改哪里：依赖方向、目录职责、功能路由                           |
| 5    | [07-equivalence-oracle.md](07-equivalence-oracle.md)            | 一次改动靠什么证明没改坏：C1–C6、三层判据、语义修正分流                    |
| 6    | [02](02-stage-contract.md)–[05](05-frontend-paradigm.md)        | 各层的结构、数据流与不变量                                                 |

## 文档清单

| 文档                                                | 层次    | 主题                                                       |
| --------------------------------------------------- | ------- | ---------------------------------------------------------- |
| [01-routing.md](01-routing.md)                      | 跨层    | 依赖方向、目录职责、功能路由表、扩展检查清单               |
| [02-stage-contract.md](02-stage-contract.md)        | L1 编排 | 阶段集合与顺序、Program/Driver、义务账本与结算、诊断聚合   |
| [03-type-unification.md](03-type-unification.md)    | L2/L3   | AST 类型与 `MonoType` 的分工、转换边界、类型身份、类型表门禁 |
| [04-ssa.md](04-ssa.md)                              | L3 IR   | IR 结构、SSA 不变量、校验器、快照、寄存器分配、`.42` 格式   |
| [05-frontend-paradigm.md](05-frontend-paradigm.md)  | L2 前端 | 词法结构、Pratt 语法、声明式优先级表、错误恢复             |
| [07-equivalence-oracle.md](07-equivalence-oracle.md)| 跨层    | 等价性判据 C1–C6、三层验证、语义修正分流、回归门禁         |

## 交叉引用约定

- 引用本文档集内部：`[05-frontend-paradigm.md](05-frontend-paradigm.md)`
- 引用 RFC 正文：`[RFC-039](../../rfc/accepted/039-compiler-architecture.md)`
- 引用其他 RFC：`[RFC-013](../../rfc/accepted/013-error-code-specification.md)`

这些文档不是 RFC，不参与 `scripts/rfc/check_tracking.py` 的状态追踪；它们是 RFC-039 的组成部分。
