# 编译器架构 · 附属文档

> 本目录展开 [RFC-039 编译器架构](../../rfc/accepted/039-compiler-architecture.md) 定义的四层契约。
> 只写**当前生效的规范与代码事实**：不记录设计过程、实施批次、历史缺陷或已废弃方案。

## 阅读顺序

| 顺序 | 文档                                                                | 解决什么问题                                            |
| ---- | ------------------------------------------------------------------- | ------------------------------------------------------- |
| 1    | [RFC-039 正文](../../rfc/accepted/039-compiler-architecture.md)     | 四层模型、阶段契约、判据分级、术语表                     |
| 2    | [HOWTO.md](../HOWTO.md)                                             | 实现者手册：动工前自检表与补丁判定                       |
| 3    | [coding-rules.md](../coding-rules.md)                               | 三条禁令、D0–D4 决策程序、红线与 review 清单（规则本体） |
| 4    | [01-architecture.md](01-architecture.md)                            | 四层与依赖、目录职责、功能路由、阶段与义务账本           |
| 5    | [02-frontend.md](02-frontend.md)                                    | 词法、语法、类型表示与类型表                             |
| 6    | [03-ir-and-criteria.md](03-ir-and-criteria.md)                      | IR/SSA、lowering、字节码、等价性判据                     |

## 文档清单

| 文档                                            | 层次     | 主题                                                        |
| ----------------------------------------------- | -------- | ----------------------------------------------------------- |
| [01-architecture.md](01-architecture.md)        | 跨层/L1  | 依赖方向、目录职责、功能路由、阶段集合、Program/Driver、义务账本 |
| [02-frontend.md](02-frontend.md)                | L2       | 词法结构、Pratt 语法、优先级表、类型表示、类型身份、类型表门禁 |
| [03-ir-and-criteria.md](03-ir-and-criteria.md)  | L3/跨层  | IR 结构、SSA 不变量、校验/快照、lowering、字节码、C1–C6 判据 |

这些文档不是 RFC，不参与 `scripts/rfc/check_tracking.py` 的状态追踪；它们是 RFC-039 的组成部分。
