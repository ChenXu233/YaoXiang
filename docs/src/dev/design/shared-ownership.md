---
title: '标准库共享所有权改造计划'
description:
  'Issue #640 的实施工作分解：共享所有权库化、旧 RC/Weak 通道退役、AOT
  通用库调用、兼容性与净缩减度量；spawn 与任务协议移交并行专项'
---

# 标准库共享所有权改造计划

> **状态**：RFC-009 与 RFC-024 已修订；A0 与 B0 已完成；C1 与 C2 正在实施，C2 的 AOT 首个切片见提交
> `8b14e56c4`。spawn
> 与任务协议移交并行专项，移交边界见本计划 §9「并行专项：移交边界」。
> **总裁决与证据**：[Issue #640](https://github.com/ChenXu233/YaoXiang/issues/640)。  
> **基线修订**：`6471ef9461615110734aad300f6dfbd85bba151b`。

本文是面向贡献者的实施计划。本文只规定工作分解、依赖、验收与度量；语言语义由既有 RFC 就地修订后分别承担，本文不是第二套所有权或并行权威。

## 1. 目标

本计划把共享所有权从语言专用机制迁移到普通标准库类型，同时保留直觉化语法：

- 删除语言级 `ref`，保留 `&T`/`&mut T` 与自动借用。按
  [RFC-009「借用」](../../rfc/accepted/009-ownership-model.md#_2-借用)交付独立于共享句柄的运行期引用；
- 在类型或构造处一次确认共享策略，后续按类型自动执行 Dup/Drop；
- 共享、Weak、区域和环策略由标准库提供；
- 类型签名直接承载资源、访问与跨任务能力；
- 为 spawn 保留扩展接口：`TaskSafe`
  类型约束与任务边界值隔离；旧 spawn 通道冻结，并对共享句柄捕获失败关闭；
- 删除语言级 RC 专用通道；
- 让 AOT 消费通用类型、证明、调用与 Drop 事实，不再重建所有权语义。

本计划先解决所有权在 IR 与后端上的表示。spawn 的结构化改造依赖本计划交付的所有权事实，由并行专项另行实施。

## 2. 非目标

本轮不做以下事项：

- 不把 `&T`/`&mut T` 立即改成普通库类型；
- 不等待完整 Π/Σ 内核才允许首个共享库原型；
- 不删除证明内核、通用 Drop、借用活性图或内存安全测试；
- 不用裸 `Unsat`、`Unproven` 或自动运行时检查替代证明；
- 不把 String/Bytes、闭包环境、Vec/Dict 的内部 RC 与语言级 ref 混成同一删除项；
- 不实现 TaskScope/Future 协议、任务原语 ABI、`spawn while`/`spawn if`/`spawn expr`
  等新形态与原生结构化任务；
- 不删除变量名调度 DAG、ExecutionPlan、ResourceKey 与旧 Spawn/SpawnFromList 指令；这些通道保持冻结，由并行专项替换；
- 不承诺所有共享与环都能在编译期静态回收；
- 不以“净缩减 30%”作为删除正确机制或测试的理由。

## 3. 术语与权威边界

- **共享句柄**：标准库中具有公开复制、访问和析构契约的所有权句柄。`Shared` 只是工作名。
- **任务作用域**：保证子任务不超过约定作用域，并在关闭时执行 join 的库协议。`TaskScope`
  只是协议职责名。
- **任务结果**：表示任务就绪、读取、结果和错误的库类型。`Future` 只是协议职责名。
- **跨任务能力**：决定一个值能否穿越任务边界的通用类型约束；正式名称为
  `TaskSafe`（RFC-011 与 RFC-024 已定名）。
- **访问路径**：用于区分变量、字段和派生借用来源的编译期事实。

TaskScope、Future 的正式模块与函数名由并行专项裁决（#647）；共享类型公共命名见本计划 §7「C1：通用类型与可信资源 ABI」（#645）。

语义修改顺序固定为：

1. RFC-009 与 RFC-024；
2. RFC-009a、RFC-011 与 RFC-027；
3. RFC-008、RFC-032、RFC-010、RFC-026、RFC-018；
4. SPEC、开发契约、标准库参考与用户文档；
5. 生成器、翻译工作流与跟踪表。

任何实现文档与 RFC 冲突时，先停止实现并核对权威链，不在后端另造语义。

## 4. 总体工作分解

| 工作项 | 内容                                                        | 依赖          | 放行条件                                                                                |
| ------ | ----------------------------------------------------------- | ------------- | --------------------------------------------------------------------------------------- |
| A0     | 裁决、文档映射与度量基线                                    | 本计划与 #640 | 范围、删除/替换/保留账和兼容性口径完整                                                  |
| B0     | 普通 Call、CallDyn 与 owned dead def 的独立安全修复         | 无            | 未修修订红判据、当前修订绿判据、O0/O2 与 VM 对照齐备                                    |
| C1     | 通用类型、Dup/Drop、普通借用引用、`TaskSafe` 与可信资源 ABI | A0            | 类型驱动；普通借用、按值交接和终结析构在 VM/AOT 贯通；资源 ABI 和任务边界值隔离有正负例 |
| C2     | 本地 Shared/Weak 纵向切片                                   | C1            | 类型→IR→VM/AOT 全链路通过；未知形态与旧 spawn 捕获共享句柄带位置拒绝                    |
| E1     | 旧语料迁移与语言级 ref 删除                                 | C2            | 迁移覆盖完整；无旧语法和 escaped_refs 生产者                                            |
| E2     | 旧 RC/Weak IR、字节码与 VM 面删除                           | E1            | 字节码升版、旧产物拒绝、opcode 与义务门禁对账                                           |
| F2     | AOT 通用库调用                                              | C2、B0        | 声明支持集内 VM/O0/O2 等价，未支持形态带位置拒绝                                        |
| G0     | 文档、兼容性与净缩减收口                                    | E2、F2        | 本计划工作项全部终端化，账本和文档无欠账                                                |

B0 与 A0 可以并行。C2 的施工可以与 C1 收尾交叠，C2 验收以 C1 验收为前提。C2 的 VM 与 AOT 适配可以分开施工，但在 C2 总体验收前不得宣称 Shared 已具备双后端支持。

D1 与 F1 移交并行专项，工作项编号与实现 Issue（#647、#650）保留给该专项。F2 只保留 AOT 通用库调用，原生结构化任务并入并行专项。

## 5. A0：裁决、证据与基线

A0 只建立计划和对账，不改语言行为。

### 5.1 基线与计量口径

基线为
`6471ef9461615110734aad300f6dfbd85bba151b`。计量只读取该 revision 的 Git 跟踪文件。代码统计非空非注释行，Markdown 统计非空行。

| 类别           | 文件数 |    行数 | 路径与规则                                                                                |
| -------------- | -----: | ------: | ----------------------------------------------------------------------------------------- |
| 生产代码       |    398 | 132,666 | `src/` 下的 Rust、C、C 头文件与 YX，排除 `src/**/tests/`                                  |
| 测试           |    974 |  92,910 | `tests/` 与 `src/**/tests/`；其中全 `src/` 测试代码为 68,499 行，仓内独立测试为 24,411 行 |
| 全 `src/` 代码 |      — | 201,165 | 上述扩展名下的全部生产与测试代码，作为防搬迁副指标                                        |
| Markdown 源文  |    193 |  47,810 | 跟踪的 Markdown，排除英文镜像与生成物                                                     |
| 生成物与镜像   |    450 |  90,407 | `docs/src/en/`、IR 快照、语料基线、义务与普查生成表                                       |

生产代码中的遗留行内测试随宿主文件计量，最终按 diff 归属。测试与文档不计入生产代码净缩减分母。

符号与关键字扫描给出以下候选容量。各组存在共用文件，最终结算使用 §14 的 D/R/K 与实际 diff，避免重复累计。

| 扫描组                  | 文件数 | 宿主文件容量（行） | 用途                                                                                  |
| ----------------------- | -----: | -----------------: | ------------------------------------------------------------------------------------- |
| `ref` 前端与逃逸通道    |     32 |             19,409 | 定位语法、语义、格式化与 LSP 接线                                                     |
| RC/Weak IR、字节码与 VM |     22 |              8,648 | 定位专用指令、opcode、执行与测试                                                      |
| spawn 调度与资源通道    |     40 |             14,296 | 定位任务拆解、ExecutionPlan、ResourceKey 与语料                                       |
| AOT 所有权与回收        |      6 |             28,362 | 定位分析、代码生成、runtime.c 与原生集成测试                                          |
| 迁移候选并集            |     82 |             60,640 | 作为后续符号级复核的文件清单                                                          |
| 借用与证明保留扫描      |    117 |             71,226 | 识别 `Type::Ref`、`MonoType::Ref`、`PtrFromRef`、`evidence_ref`、`refined_*` 等保留面 |

### 5.2 用户可见迁移表

| 当前形态                                                                                       | 目标形态                                                                       | 迁移与验收                                                                                              |
| ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------- |
| `value = ref input`，由编译器选择 Rc/Arc                                                       | 在构造或类型声明处选择标准库共享策略                                           | C2 验证构造、赋值、传参、返回与聚合均按该类型 Dup/Drop 执行                                             |
| `Arc(T)`、`Option(Arc(T))` 类型注解                                                            | 使用所选共享句柄及其升级结果类型                                               | 迁移 `option.yx`、`option_annotation_mismatch_err.yx` 与 `ref_shared.yx`，保留泛型匹配正负例            |
| `weak.new` / `weak.upgrade`                                                                    | Weak 观察共享句柄，升级返回 Some/None                                          | `weak_ops.yx` 同时覆盖存活升级、释放后 None、控制块存活和原子升级竞态                                   |
| `shared = ref data` 后在 spawn 中捕获                                                          | 删除 `ref` 构造；旧 spawn 捕获共享句柄带位置拒绝，跨任务共享捕获由并行专项提供 | E1 重写 `spawn_ref.yx` 删除 `ref` 行；C2 增加旧 spawn 捕获 LocalShared、AtomicShared 与 Weak 的拒绝用例 |
| `ref` 作为保留关键字                                                                           | `ref` 成为普通标识符                                                           | 退役 `ref_keyword_bug.yx` 的旧诊断判据，并以普通绑定用例覆盖新行为                                      |
| 自动借用与返回借用使用 `&T`/`&mut T`                                                           | 保持源码写法；运行期跨调用传递必要的访问位置                                   | C1 对照非内联跨模块调用；不能混用采用不同借用 ABI 的产物，字节码按实际兼容边界迁移                      |
| type-system 的任务内静默、跨任务 lint，RFC-008 的环策略，以及 manifesto-wtf 的“不会泄漏”旧叙述 | 使用 Weak、满足所有权与逃逸契约的区域或专用环策略                              | 覆盖强环生命周期、Weak 断环和区域关闭时的集中析构                                                       |
| 含旧 RC/Weak opcode 的字节码                                                                   | 使用新版本字节码与普通库调用编码                                               | E2 单独对账六个退役 opcode、编解码、升版和旧产物诊断；C1 借用编码与并行专项 Spawn 组变更各自结算        |

受影响文档见 §12，初始删除、替换与保留账见 §14。生产者/消费者表给出每项证据所在路径与符号。

### 5.3 所有权机制生产者/消费者

| 机制                      | 生产端                                                                                                                      | 消费端与当前证据                                                                                                                                                                                                      | 迁移落点                                                                                                                     |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `ref` 词法、语法与 AST    | `lexer/state.rs`、`tokens.rs` 的 `KwRef`；`parser/pratt/nud.rs` 产 `Expr::Ref`                                              | `ast/mod.rs`、formatter、sema inference/refinement/ownership/termination/dead_code/semantic_tokens、spawn placement、lower query/expr 均消费专用变体                                                                  | E1 删除专用分支；`ref_keyword_bug.yx` 按普通标识符条款更换判据                                                               |
| ref 类型与逃逸事实        | inference 生成 `MonoType::Generic Arc`；`layers/ownership.rs` 维护 `ref_vars`、`escaped_refs`、`spawn_ref_graph`            | `checker/orchestration.rs` 写入 `TypeCheckResult.escaped_refs`，`driver/obligations.rs` 登记义务，`lower/expr/reference.rs` 选择 RcNew/ArcNew。escaped 记录共享绑定名，lowering 查询来源名，现有 5 份快照全部为 RcNew | C1/C2 以类型化捕获取代；E1 同步义务、诊断与语料                                                                              |
| RC IR 与执行              | `lower/expr/reference.rs` 产 `RcNew`/`ArcNew`；`middle/ir/ir.rs` 定义四个 RC 变体                                           | `codegen/translator.rs`、bytecode mod/opcode/decode、VM `exec_arc` 消费；VM 两种 New 都调用 `RuntimeValue::into_arc`。`ArcClone` 与 `ArcDrop` 没有 IR 生产者                                                          | C2 替换为库类型和普通调用；E2 删除专用通道                                                                                   |
| Weak 活跃路径与死 opcode  | `std.weak` native 直接产生 `RuntimeValue::Weak` 与 Arc 结果                                                                 | `WeakNew`/`WeakUpgrade` 只有 BytecodeInstr/opcode/decode/VM，列入 `EXPECTED_UNENCODED`，没有 IR 变体或 translator 编码器。native 语料不依赖这两个 opcode                                                              | C2 迁移 native 库路径与全部 Weak 测试；E2 回收未编码 opcode，不能把 native 路径当作零生产者删除                              |
| 义务、诊断与工具面        | `Obligation::EscapedRefs`、E2029 的 proof verdict/码表/locales；bindgen `sanitize_ident`、LSP `KEYWORDS`、VSCode tmLanguage | Driver 义务 17 项，LSP 关键字 17 项、补全总数 24 项；opcode 与文档表还有机械对账                                                                                                                                      | E1/E2 分别变为 16、16、23；义务测试改用其它样例，E0018 继续服务其它关键字；bindgen 允许普通 `ref` 标识符，grammar 走同步生成 |
| Arc/Weak 类型特判与序列化 | `mono.rs::is_arc/is_weak/type_name`、`TraitData::satisfies`、`ownership.rs::classify_mono`；`.42` 类型号 Arc=45、Weak=46    | 目前按类型名赋予 Dup；借用 `MonoType::Ref=49` 属于另一通道。`is_weak`、`ValueType::Ref`、`RuntimeValue::is_arc` 有零消费候选                                                                                          | C1 改为普通泛型库类型与通用 Dup 注册；45/46 由新序列化契约决定，49 保留；零消费候选在删除前复核公共 API                      |
| 普通借用与内部 RC         | `Type::Ref`、`MonoType::Ref`、`PtrFromRef`、Borrow/Release；String/Bytes、闭包环境、Vec/Dict 的 RC                          | 两者均与 `Expr::Ref` 和 RcNew/ArcNew 分属不同通道；静态借用事实不等于后端持有份额                                                                                                                                     | 语义和守护判据进入 K；普通借用降级接线与新表示同时进入 R；内部 RC 不随关键词退役删除                                         |

`spawn_ref_graph`
还在每个函数开始时重置，却在模块末尾检环，因此现有图只保留最后被检查函数；SpawnFor 不建图，字段写也只覆盖特定赋值形状。这些路径进入 R 的捕获与环策略迁移，E2029 按 D 退役，通用借用证明继续保留。

### 5.4 并行机制生产者/消费者

| 机制           | 生产端                                                                                                                      | 消费端与当前证据                                                                                                                                                                                                                  | 迁移落点                                                                                                                                               |
| -------------- | --------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| spawn 专用 AST | `parse_spawn` 只接受 block/for，产 `Expr::Spawn{body:Block}` 与 `Expr::SpawnFor`                                            | formatter、placement、inference、refinement、ownership、dead_code、termination、semantic_tokens、existential、lower free-var/query/expr 消费。`spawn while`、`spawn if` 与 `spawn expr`（含 `spawn call(x)`）当前没有入口         | RFC-032 统一为 `Spawn{body:Expr}`，保留 block/for 源码并扩展新形态；先撤销其中 ExecutionPlan、reads/writes/resource_vars 与保留 SpawnFromList 的旧条款 |
| 静态调度分析   | `spawn/analysis.rs` 按变量名收集 reads/writes/resource_vars，`build_execution_plan` 生成 RAW/WAW 与同名资源边               | `lower/expr/spawn.rs` 与 `lower/loops.rs` 消费；`ExecutionPlan.groups` 仅用于 normalize 和分析测试，运行时另按 TaskMeta 建图                                                                                                      | F1 删除调度 DAG；通用环境、Future 和显式依赖接管                                                                                                       |
| 捕获与结果     | `lower/expr/spawn.rs` 用 reads 构造 SynthEnv；`lower/loops.rs` 顺序收集闭包 list；`dispatch.rs` 将 spawn for 推导为 List(T) | VM 两个 SpawnFromList 分支都丢弃结果；普通 Spawn 写回 closure 寄存器。`spawn_for.yx` 不读取结果，快照还有结果类型与 closure 返回类型断链                                                                                          | D1 统一类型化环境和 Future 结果；新增非 Void、输入顺序、部分失败与结果 Drop 测试                                                                       |
| 静态与动态依赖 | `ExecutionPlan.task_deps` 经 translator/decode 到 VM；`executor.rs::deps_from_args` 再从 Async 参数/env 发现依赖            | `ops/call.rs` 合并两类 TaskId；内部 Async 当前立即 force。`Frame::push_spawn_group` 没有生产调用者，记录不会形成非空组，Return join 通常为空，实际等待在 Spawn 臂                                                                 | D1/F1 统一为 Future 读取与 close；库 API、spawn 糖和嵌套 return 共用一套证明                                                                           |
| 资源控制边     | `resource_vars`/`task_resources` 产 ResourceKey；Standard `CallNative` 另产固定 `ffi` key                                   | `TaskMeta.resources` 经 `resource_last`、`control_deps`、`dependents_control`、`remaining_control` 形成控制边并驱动取消、ready/reachability；Embedded 拒绝 deps/resources。spawn for 只对单项建表，第二个及以后任务读取不到资源项 | F1 删除资源名控制边，并迁移 FFI 与运行时资源测试；库同步和显式结果依赖接管                                                                             |
| 通用运行时底座 | VM 创建 TaskId/TaskOutcome、TaskMeta.hard deps、worker 与队列                                                               | runtime 提供显式依赖、错误、取消、环、公平性、固定 worker、共享就绪队列与协作时间片                                                                                                                                               | K 保留通用能力；TaskScope 决定语言层 join、错误选择与结果释放                                                                                          |

本表的迁移落点 D1/F1 移交并行专项；本计划保留该表作为基线证据。

### 5.5 VM/AOT 差异与可信 ABI 基线

| 主题           | 基线事实                                                                                                                                                          | A0 结论                                                                                              |
| -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| 对象与布局     | `runtime.c::YxObjectHeader` 为 32B，含 refcount/kind/size/destroy；retain/release 为非原子。当前 AOT 支持集内 Tuple/Enum 均为扁平值，Struct 由 `layout.flat` 决定 | 现有对象头进入 K；`llvm-aot-execution.md` 按当前 `ScalarType`/`llvm_type` 修正布局描述               |
| AOT 所有权事实 | `OwnedValueRule` 按 ScalarType 特判；Perceus/FBIP 只覆盖受限形态；普通调用结果接管分散。`OwnedValueRule::Shared` 是内部分类，不是库 Shared                        | R 替换为通用类型契约和统一调用结果接管；底层 RC、reuse/CoW、`YX_RC_TRACE` 进入 K                     |
| ref 与 Spawn   | LLVM analysis 对未支持指令形成带位置拒绝，没有 RcNew/ArcNew 或 Spawn 发射臂，也没有 VM fallback                                                                   | 删除 ref 不会删除现成 AOT 能力；Shared 与结构化任务的原生支持全部进入 R                              |
| Drop 判据      | VM 的 Drop/Release/ArcDrop 均为 NOP，Rust 值生命周期负责回收；AOT 的 Drop 对应实际 RC 结算                                                                        | C2 至少一条判据穿透 AOT 分配、释放与最终 destroy，VM 结果用于行为对照                                |
| 二进制契约     | VM 使用装箱 RuntimeValue/Rust Arc，AOT 使用 `{ptr,len}`、`{fnptr,envptr}` 与 `payload-32`；CallDyn 的 `dst=None` 还会退化为 Void                                  | 新 ABI 显式声明环境所有权、返回类型、结果、错误与任务依赖；现有 extern-C 编组不构成 Shared/Task 契约 |

含未提交修改的文档必须基于当前工作树合并，不得通过 checkout、格式化器或生成器覆盖并行工作。

## 6. B0：独立内存安全修复

B0 处理现有 AOT 所有权消费缺陷，不承担新架构迁移。

### 基线缺口与独立判据

以下为基线静态核查结果，B0 实施时先在未修修订运行红判据。`tests/integration/native_aot.rs`
使用 O0/O2 与 VM 对照；恰好一个 owned 分配的合成用例要求 `(alloc, free, live) = (1, 1, 0)`。

| 路径                     | 当前缺口                                                             | 独立夹具                                                                                |
| ------------------------ | -------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| direct Call `dst=None`   | `codegen.rs` 的直接调用分支绕开 `write_call_result`                  | 普通函数分别返回 String/Vec，验证返回 ABI 与恰好一次释放                                |
| direct Call owned 死 SSA | `analysis.rs` 已登记 `dead_owned_call_results`，直接发射分支尚未消费 | `make()` 表达式语句与合成 `dst=Some`、零使用、无 Drop，各覆盖 String/Vec                |
| CallDyn `dst=None`       | `destination_scalar_type(None)` 固定为 Void，结果释放也未接入        | 闭包经函数值返回 String/Vec；在 `llvm/tests/codegen.rs` 断言间接 ABI 保留返回类型       |
| CallDyn owned 死 SSA     | 分析臂未登记，发射臂未调用统一结果接管                               | 闭包调用表达式语句与合成零使用/无 Drop，各覆盖 String/Vec                               |
| 非 Call owned dead def   | `lower/release.rs` 明确排除无使用者 dead def                         | 分别直驱 String Add、AllocArray、MakeClosure、NewTuple、CreateVariant，核对递归释放次数 |
| 借用与非 owning 负例     | 类型相同不意味着拥有权相同                                           | 覆盖 LoadIndex、`borrowed_values`、dead VariantPayload，防止过度释放                    |

已有修复继续保留：dict 自引用覆写，以及 list.get/list.set/list.pop/append 的结果接管。`test_native_dict_overwrite_from_own_string_value_is_memory_safe`、`test_native_discarded_list_get_string_is_released`、`test_native_discarded_list_vec_results_are_released`、`test_native_discarded_list_append_vec_result_is_released`
已覆盖对应路径；set/pop 可补同形守护，但不重报为未经核实的新缺陷。

### 验收

- 每个缺陷先在未修修订上转红；
- 普通函数和闭包返回 String/Vec 的丢弃结果恰好释放一次；
- O0/O2 与 VM 的结果一致；
- 不为 Shared 预留专用后门；
- 该工作项单独提交、单独回退。

### 复审结论与残余边界

独立二次复审通过：15 条 B0 回归、17 条保护、121 条 LLVM 单测、fmt、clippy、fast 与 B0-only
census 均通过。owning Phi 的 unknown incoming 带位置拒绝，多个 Void
Ret 与跨块 mutation 的丢弃结果按 Ret 指令序号分别结算，Vec(String) 的容器与元素递归释放均有 O0/O2 证据。

以下形态不由本批证据覆盖，后续工作需单独判定：

- 被丢弃的 FBIP 拼接链、VariantPayload 到 dead Tuple/Enum、死 NewDict/CreateStruct；
- generic Struct 的 `dst=None` 当前仍为显式不支持；
- after-mutation 目前只承诺定义同块，跨块 mutation-only 且没有 discarded Ret 的形态；
- `dropped_values` 仍是全函数保守门，某分支显式 Drop、另一分支 discarded Ret 的路径敏感组合。

## 7. C1：通用类型与可信资源 ABI

### 类型与降级

C1 需要把使用次数和资源操作拆成两个正交维度：

- Move/Dup/ValueCopy 决定值如何使用；
- 复制、retain、release、destroy 决定资源如何结算。

Dup 的具体行为由类型实现提供。编译器只调用通用 Dup/Drop 降级例程，不识别 Shared、Rc、Arc 等具体名称。基线中的 IR
`Dup` 经 translator 映为 NOP，C1 需要建立真实的库复制调用与释放接线。

Dup/Drop 可以是普通 YX 函数或 native 实现。隐式调用遵循公开签名、效果、失败和终止性契约，使用普通函数的类型检查与证明入口，不设置 Dup 专用纯函数检查器；缺少必要事实时返回
`Unproven`。

### 已裁决公共契约

- 公共类型名为 `std.ownership.LocalShared(T)`、`std.ownership.AtomicShared(T)` 与
  `std.ownership.Weak(S)`，Weak upgrade 返回 `Option(S)`；
- 跨任务能力定名为
  `TaskSafe`，按原语、聚合载荷和闭包环境递归派生；LocalShared 禁止跨任务，AtomicShared 要求载荷 TaskSafe 且访问只读或具有同步契约；
- 隐式 Dup 不返回 Result，安全构造的 OOM 为致命失败，Weak 以 None 表示已释放，任务创建使用独立 SpawnError；
- VM 的 LocalShared 使用真正的非原子 Rc 控制块，与 AtomicShared 分离，任务边界同时由类型和运行时检查保护。

### 证明与调用契约

按 [RFC-009「来源、返回与存储」](../../rfc/accepted/009-ownership-model.md#_2-2-来源、返回与存储)与
[RFC-009a「所有者、返回来源与字段访问路径」](../../rfc/accepted/009a-borrow-proof-pipeline.md#所有者、返回来源与字段访问路径)交付普通借用：

1. **签名与证明**：调用解析确定实体和实参槽位；导出契约按结果位置记录可能的来源和路径。定义侧验证实现，跨模块调用只消费导出契约。分支汇合保留共同保证、合并候选来源；写入使重叠路径的旧假设失效。
2. **IR 与执行**：lowering 把已验证的借用访问降级为非拥有位置，保留
   `Call`/`CallDyn`、投影、返回、存储和汇合所需的访问位置；VM 和 AOT 消费相同的交接事实。品牌、路径与义务用于编译期，后端不因借用产生分配、retain、release、载荷 Drop 或运行时借用检查。
3. **边界结算**：正常退出、`return`、`?`
   和循环出口复用借用活性与拥有值结算。未转出的临时借用结束；结果携带的借用继续约束来源。IR/VM 保留非拥有访问的区分，原生端按
   [RFC-018「类型映射」](../../rfc/accepted/018-llvm-aot-compiler.md#_3-类型映射)落实调用约定。

普通值按类型交接析构责任；返回借用仅交出访问位置。B0 的拥有型结果接管和死值回归继续有效，不能把借用结果接入持有者回收路径。函数、方法、外部绑定与重载复用同一份已解析的契约。

新资源路径只接受结构证明或经内核检查的证书。现有 legacy 证明路径的行为迁移另案处理，不在本计划中顺便改变。

### 按值调用与终结析构

按 [RFC-009「Move」](../../rfc/accepted/009-ownership-model.md#_1-1-move)和
[RFC-009「Drop 与释放」](../../rfc/accepted/009-ownership-model.md#_3-2-drop-与释放)交付普通按值调用：

1. 先完成普通借用的跨模块首片，验证调用与结果区分非拥有引用和拥有值。
2. 接通自定义 `Drop(Self)` 的终结入口及剩余字段结算，统一检查显式 Dup 与聚合派生。先证明同一 `self`
   不会再次进入析构，再切换普通按值形参。
3. 按
   [RFC-007「实参求值顺序」](../../rfc/accepted/007-function-syntax-unification.md#实参求值顺序)统一普通调用、方法和重载的实参求值。显式实参按书写序求值，求值所得的值按已解析的形参槽位交接。省写的位置仍按原有命名规则绑定并按类型结算；没有体内名字的位置也保留责任。L3 交付各路径的接收、转移和结算事实，VM/AOT 消费该事实。
4. 新路径通过「按值调用与终结析构验收」后，退役被新路径替代的返回形参摘要、调用方补释放和形态特判。B0 的拥有型结果接管与死值回归继续守护，不为同一结果并设两条释放路径。

### 可信 ABI

标准库所需的最小 ABI 只覆盖：

- 分配与释放；
- 共享句柄的构造、复制、读取与析构；
- 原子共享操作；
- Weak 的降级与升级。

任务创建、等待、结果和错误传递原语属于并行专项。

native/unsafe 实现属于信任边界。调用方证明不替代对 ABI 实现的审计和测试。

### 实施切片与接合

- C1A 已使用内部测试句柄验证类型契约、跨模块导出、普通 Call 与 Consume/Borrow 事实，并通过独立复审；generic 生命周期本体与执行链、discarded
  direct Call 死结果均有 lowering 与 VM 直驱；closure
  upvalue、global（含跨模块限定名与别名）的 Dup 读取、Consume 临时值及局部 owning Drop 均有直驱；
- C1A 的 lowering 与 VM 直驱覆盖直接调用结果经同块 `Move`、独占前驱上的前向 `Phi` 转发后丢弃的路径。
  编译器只在产生持有者的分支执行用户 Drop。具名绑定、真实返回和混合分支中的局部读取保留原有所有权。
  `CallDyn`
  丢弃结果、具名绑定结果、返回/转发与循环出口的用户 Drop 均有 VM 直驱；调用点实参的 Dup/Move/借用复用
  `CallOwnership`
  事实；函数沿直线单返回路径直接返回、经元组或构造器转交 Move 形参时，实参所有权随返回值转交，调用方不再单独释放实参临时值。这是 Drop-only 形参的回归切片，普通按值调用的完整交接按「按值调用与终结析构」实施；
  `wrapped`
  中定义块支配全部使用、且定义先于同块使用的跨轮回边 SSA 值，按块级活跃性在本轮最后使用后且不再活出时发
  `Drop(Value)`（寄存器分配仍把 `wrapped` 整值保守扩到函数末）；入口路径可绕过定义或同块先用后定义的
  `wrapped` 形态仍整值跳过；
  非调用来源的死值按“是否产生新持有者”分流：C1 的聚合派生覆盖 struct/tuple，其新建自有结果仍由
  `Call`/`CallDyn`/`CreateStruct`/`NewTuple` 候选识别，`LoadField`/`LoadIndex`
  与块尾局部读取是别名或读借用，不另造持有者；丢弃的块尾局部读取、元组字段读取，以及
  `if`/`match`/`while`/`for`
  的新鲜元组均有 VM 直驱；内建资源生产者（`NewDict`/`CreateVariant`/`MakeClosure`/`AllocArray`/`AllocFixedArray`/`StringConcat`）的零使用结果也在定义点发行释放事实，用户 Drop 仍只由类型契约触发；
  生命周期方法体中的无捕获、带或不带显式函数类型标注的局部闭包（按声明签名展开参数类型）与已知具名函数值（含返回闭包后的再次调用）已由
  `call_contract.rs` 展开结构步骤并生成 `CallContract`；捕获、未知形参/类型、函数值实参等形态仍返回
  `Unproven` 并带位置拒绝；
  方法声明的 ownership 检查已遍历方法体并合并其释放计划；类型体内联匿名方法体由推断层按注解签名展开 lambda 后同样纳入遍历；方法返回借用由
  `Type.method`
  规范键登记来源与字段路径摘要，同模块 `&self.field`
  的写入失效、局部逃逸与方法体局部 Drop 均有判据；方法摘要随 `ModuleInfo.method_borrow_summaries`
  导出，跨模块合法方法返回 `&T`
  的写入失效正例与缺摘要负例均有判据；临时值或非稳定接收者的方法调用返回借用时，缺摘要按单态化调用结果失败关闭；类型体内联匿名函数的直接 lambda，以及外部绑定到同模块函数（单个绑定位置或默认绑定）的返回借用摘要已与语句级方法同源登记并导出；重载候选若返回来源与形参名表完全一致则共享摘要、否则保持
  `Unproven`；多绑定位置与导入函数外部绑定仍缺精确摘要；函数或方法返回
  `&mut T`
  时来源必须是同权限的 `&mut` 形参及其字段路径，调用方绑定写令牌，来源权限不匹配仍按 `Unproven`
  拒绝。单一来源摘要是当前切片证据；按结果位置传播多候选来源、返回实际引用和两端消费仍需交付；结构或元组字段读取按字段路径登记并发射隐式 Dup，根绑定与调用结果等非变量根的元组下标读取按元素类型登记隐式 Dup，结构体构造器字段实参按所有权转交，避免构造期临时值双重 Drop；具名嵌套 Struct 字段按声明身份递归解析并结算 Drop，泛型实参实例化后的字段类型先代入再递归判定；
- C1B 已交付 `std.ownership.LocalShared` 的真正非原子 Rc/Weak 底座及任务值隔离，并通过独立复审；root
  live
  Weak 没有图内强所有者、构造期强 Arc 回边继续显式拒绝，Heap 为逐节点快照，生产任务接线归并行专项；其 TypeVar 快照与测试普查随集成统一再生；
- C1C 的 AtomicShared/Atomic Weak
  VM 原生底座已交付并通过独立复审；C1 范围内承接共享底座的跨后端消费边界接合，同步可变载荷、root
  live Weak 没有图内强所有者、构造期强 Arc 回边继续显式拒绝；
- B0 的拥有型结果接管与死结果判据保留；C1 的按值调用交接与新类型生命周期按同一份结算事实接入；
- C1 完成需要通用类型契约、`Call`/`CallDyn`
  的 Dup/Drop 降级、按值形参交接与终结析构、来源与访问路径证明、普通借用引用的运行期接线、`LocalShared`/`AtomicShared`/`Weak`
  普通库类型接入、`TaskSafe`
  类型约束、失败关闭、最小 ABI 与跨后端边界证据全部到位；首个测试句柄通过只代表切片完成；
- C1 的“任务边界”范围是 `TaskSafe`
  类型约束与任务边界值的隔离契约（`src/backends/runtime/task_value.rs`），两者构成并行专项消费的扩展接口。任务创建、等待、结果和错误传递原语、`TaskScope`/`Future`
  库协议、`spawn` 糖与生产任务接线归并行专项；
- C1 的跨后端证据覆盖通用类型契约驱动的普通调用与用户
  `Drop`、普通借用引用的传参与返回、共享句柄底座的 VM 与 AOT 消费边界。未支持形态带位置拒绝。完整 Shared/Weak 源级纵向切片的 AOT 最终 destroy 判据归 C2，原生结构化任务支持归并行专项。

## 8. C2：Shared/Weak 纵向切片

首个切片只覆盖非逃逸本地共享。跨任务、强环、逃逸借用和可选区域分配分别扩面。

### 正向覆盖

- 构造、赋值、传参、返回与 Phi；
- 闭包环境和结构体字段；
- 分支、循环和提前返回；
- 最后一个持有者销毁恰好一次；
- Weak 在存活时升级成功，在释放后返回 None；
- Weak 打断一个可执行的双向引用样例。

### 负向覆盖

- owner 移动或释放后继续使用借用；
- Weak 的 None 分支访问值；
- 不支持的跨任务、逃逸或区域形态；
- 旧 spawn 任务体捕获 `LocalShared`、`AtomicShared` 或
  `Weak`：前端带位置拒绝，旧 spawn 降级不传递共享句柄；
- 复制、释放和析构次数不匹配。

VM 的 Drop 空操作不能作为回收证据。至少一条判据必须穿透 AOT 的分配、释放和最终销毁。

## 9. 并行专项：移交边界

spawn 与任务协议由并行专项另行实施。本计划交付并行专项所需的所有权事实与扩展接口；本计划期间旧 spawn 通道保持冻结。

### 保留的扩展接口

| 接口                    | 载体                                                                                    | 本计划内交付                                                   |
| ----------------------- | --------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| `TaskSafe` 类型约束     | `src/frontend/core/sema/task_safe.rs`；条款见 RFC-011 与 RFC-024 §2.1「类型化捕获环境」 | C1：递归派生与 Safe/Unsafe/Unproven 三态判定                   |
| 任务边界值隔离          | `src/backends/runtime/task_value.rs`                                                    | C1：拒绝 LocalShared 与本地 Weak，AtomicShared 生成隔离快照    |
| 普通借用引用            | RFC-009 的引用表示与 RFC-009a 的来源、访问路径及活性事实                                | C1 交付普通 VM/AOT 接线；任务存续、权限交接与 close 由 D1 接入 |
| 通用闭包环境            | `SynthEnv`、`capture_operand`、MakeClosure/LoadUpvalue                                  | 保留现状；并行专项扩展为类型化捕获事实                         |
| 共享句柄与通用 Dup/Drop | `std.ownership` 与 `src/middle/lower/lifecycle.rs`                                      | C1/C2；并行专项在任务环境中复用                                |

### 冻结的旧通道

- `Expr::Spawn`、`Expr::SpawnFor`、ExecutionPlan、ResourceKey、`Instruction::Spawn` 与
  `SpawnFromList` 保持现状；本计划不扩展、不删除这些通道；
- 旧 spawn 任务体捕获共享句柄时，前端带位置拒绝（C2 负例）；
- VM 在非创建线程上操作 LocalShared 或本地 Weak 时返回运行时错误；AOT 对 Spawn 保持带位置拒绝。

### 并行专项启动条件

并行专项启动前，以下三项须写入 RFC-024 或对应 RFC：

1. **块内依赖**：RFC-024 §1.1「任务拆解」规定 `spawn {}` 的每个直接子表达式提交为一个任务；RFC-024
   §1.2「作用域与局部绑定」的示例把含局部绑定与后续使用的块作为一个任务。旧实现以变量名 DAG 为块内语句排序。删除该 DAG 后，块内语句之间存在数据依赖时的语义尚未裁决。
2. **取消**：RFC-024
   §4.2「错误传播」规定 close 等待全部已提交任务后传播提交序首错，未规定取消。运行时现有
   `TaskStatus::Cancelling`
   与取消分支，见 §14「净缩减三本账」R 账「Resource 标记与资源控制边」。并行专项须裁决 TaskScope 的取消语义；候选方向是首错后协作式取消其余任务，close 仍等待被取消任务结束。
3. **同步原语与访问契约**：迁移目标中的 Mutex、Channel 与库同步契约在 `std`
   中尚无对应类型。`check_task_safe` 对 nominal
   Struct 载荷的只读访问返回 Unproven，因为前端尚无 nominal 访问契约表示。删除资源名串行与隐式共享写回之前，须先交付同步原语与 nominal 访问契约。

### 并行专项承接的工作项

| 工作项         | 内容                                                                            | 实现 Issue                    |
| -------------- | ------------------------------------------------------------------------------- | ----------------------------- |
| D1             | 通用捕获事实、TaskScope/Future 协议、任务原语 ABI 与 spawn 新形态               | #647                          |
| F1             | 隐式调度 DAG、资源名串行与旧 Spawn/SpawnFromList 退役                           | #650                          |
| 原生结构化任务 | AOT 任务 ABI、环境所有权、返回与错误编码；spawn 糖与库任务 API 共用最小任务 ABI | 原属 #651，由并行专项另行登记 |

F1 的退役清单：

- 删除按变量名集合生成 RAW/WAW 边的静态调度 DAG；
- 删除 ExecutionPlan 在共享 IR 中的调度权威地位；
- 统一任务结果的动态依赖来源；
- TaskScope/Future 落地后删除旧 `Instruction::Spawn`/`BytecodeInstr::Spawn` 与
  `SpawnFromList`，普通 Call/CallDyn 和最小任务 ABI 接管；
- 每组 Spawn 指令变更分别进行 `.42` 升版、opcode 库存、编解码、旧产物诊断与执行测试对账；
- 删除 ResourceKey 按变量名生成控制依赖的路径；
- 调度器 worker 数、共享就绪队列和协作时间片不进入语言语义。

并行专项待裁决的库设计：Future 读取与等待糖的直觉写法、作用域可变借用在 join 后的父路径恢复，以及 TaskScope、Future 的正式模块与函数名（#647）。

### 验收形状：语法职责

- `spawn {}` 覆盖结构化作用域，并按直接子表达式源码顺序组合子表达式结果；
- `spawn for` 表达并行迭代，按迭代输入顺序收集结果；
- `spawn while` 在父作用域顺序求值条件，并按迭代顺序结算结果（含零轮）；
- `spawn if` 在父作用域求值条件，提交选中分支并产生该分支结果；
- `spawn expr`（含 `spawn call(x)`）提交单个表达式任务并产生表达式结果；
- 语法糖生成显式任务环境，作用域关闭时执行 join，常用等待与结果样板可以由糖消除。

普通 Lambda 继续禁止隐式捕获。spawn 糖与库任务 API 必须共用同一份环境和任务能力证明。上述形态的精确定义由 RFC-024
§1.1 与修订后 RFC-032 承担，本小节规定 D1 的验收覆盖形状；各形状的非 Void 结果与部分失败用例均为必选项。

### 验收形状：捕获矩阵

| 形态           | 验收要求                                           |
| -------------- | -------------------------------------------------- |
| Move 值        | 所有权移入任务，源路径随后不可读                   |
| 库共享值       | 类型具备所需 Dup 与跨任务能力；每个持有者分别 Drop |
| 只读作用域借用 | 不超过任务作用域，父任务恢复写入前已经结束         |
| 可变作用域借用 | 访问路径不重叠；证明能力未落地前保持拒绝           |
| 任务结果       | 就绪、读取、错误和逃逸由结果类型表达               |
| 不可证明形态   | 带位置拒绝，不自动改共享类型或串行                 |

普通 Struct/List/Dict 不得经 spawn 形成语言核心的隐式共享写回。需要共享写回时，必须使用具有公开契约的库类型。

### 验收形状：join 与错误

- 关闭任务作用域前必须等待全部子任务；
- 错误优先级按 RFC-024「错误传播」执行：close 等待全部已提交任务后按提交序传播首个错误，或组合全部成功结果；
- 失败、提前 `return` 与 `?`
  路径同样完成剩余任务的 join，并结算其余结果、Future、捕获环境 Drop 与父路径能力恢复；
- 嵌套作用域继承捕获事实，不建立彼此不可见的独立资源盲区。

### 迁移输入

| 当前形态                                           | 目标形态                                                                                                                                              | 迁移与验收                                                                                                                                                                    |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| spawn 捕获共享句柄                                 | 构造具备跨任务能力的共享句柄，并捕获该句柄绑定                                                                                                        | 任务实际捕获共享句柄；`compare_concurrency.yx` 增加结果值断言                                                                                                                 |
| 普通 Struct/List/Dict 经 spawn 隐式共享写回        | 使用具有公开可变访问与同步契约的库类型                                                                                                                | 增加 Move 捕获正例、共享写回正例和普通容器冲突负例                                                                                                                            |
| FilePath、HttpUrl、DBUrl、Console 按资源名自动串行 | 使用顺序求值、Future 依赖、Mutex、Channel 或库同步契约                                                                                                | 覆盖互斥路径放行、读写冲突诊断和显式同步结果顺序                                                                                                                              |
| `spawn for` 的结果                                 | TaskScope 按输入顺序收集 Future 结果                                                                                                                  | 增加非 Void 结果与部分失败用例；当前 VM 丢弃结果的路径由新协议替换                                                                                                            |
| `spawn { a, b, c }` 的结果                         | TaskScope 按直接子表达式源码顺序组合结果（RFC-024 §1.1）                                                                                              | 增加多结果非 Void、解构赋值与部分失败用例；与块内语句值出口的交互按修订后 RFC-024/RFC-010a 核对                                                                               |
| `spawn while`                                      | RFC-032 新增形态；按迭代顺序收集结果（含零轮），条件在父作用域顺序求值，close 等待全部已提交任务并传播提交序首错；需要前轮结果或错误时读取对应 Future | 新增跨轮提交、显式等待、条件错误与 close 测试；9469 旧 RFC 的结果收集未定义，`?` 停止后续迭代，未 `?` 的错误被吞并继续，迁移时分别由条件 Future read/`?` 与任务体显式处理表达 |
| spawn 块/迭代的错误                                | close 等待全部任务，按提交序传播首个错误                                                                                                              | 覆盖失败后的剩余任务 join、结果 Drop、条件错误和提前返回                                                                                                                      |
| 含旧 Spawn/SpawnFromList 的任务指令                | TaskScope/Future 落地后删除旧 Spawn 与 SpawnFromList，由普通 Call/CallDyn 和最小任务 ABI 接管                                                         | 每次指令变更分别升版并登记 opcode 库存、编解码、旧产物诊断与执行测试                                                                                                          |

## 10. E1/E2：迁移与旧通道删除

### 先迁移

- `tests/yaoxiang/05-ownership/ref_shared.yx`；
- `tests/yaoxiang/04-concurrency/spawn_ref.yx`；
- `src/std/tests/weak_ops.yx`；
- `tests/yaoxiang/02-type-system/sum-types/option.yx`；
- `tests/yaoxiang/06-compile-errors/patterns/option_annotation_mismatch_err.yx`；
- `tests/yaoxiang/06-compile-errors/types/ref_keyword_bug.yx`；
- `tests/yaoxiang/99-demos/compare_concurrency.yx`；
- 所有权、parser、formatter、VM Weak 与 spawn 捕获测试；
- 使用 ref 构造指针的 unsafe 夹具、使用 ref 构造共享值的 W1003 夹具，以及 Driver 义务测试中的 escaped_refs 样例；
- bindgen `sanitize_ident`、LSP 补全和 VSCode tmLanguage；
- 教程、README 和现行规范中的可执行示例。

迁移 `spawn_ref` 时删除 `ref` 构造行，该用例的任务体只捕获
`data`。共享句柄的跨任务捕获正例归并行专项，本计划以 C2 的旧 spawn 拒绝负例覆盖该边界。`compare_concurrency`
删除 `ref` 用法，结果值断言随并行专项补齐。E1 对账 `Obligation::ALL`
从 17 项变为 16 项，LSP 关键字从 17 项变为 16 项，补全总数从 24 项变为 23 项。

### 再删除

- `KwRef` 与 `Expr::Ref`；
- ref 的 parser、formatter、语义遍历和补全分支；
- `ref_vars`、`escaped_refs`、`spawn_ref_graph` 及对应跨阶段义务；
- `RcNew`、`ArcNew`、`ArcClone`、`ArcDrop` 的 IR 与执行通道；
- 不再具有生产者的 Weak 专用字节码路径。

`Type::Ref`、`MonoType::Ref`、`PtrFromRef` 和普通借用/Release 保留。

旧 RC 指令已有真实生产者。E2 回收 `RcNew`、`ArcNew`、`ArcClone`、`ArcDrop`、`WeakNew`、`WeakUpgrade`
六个 opcode，`check-boundary.py` 按执行该批次前的库存核减六项。移除 `EXPECTED_UNENCODED`
中两个 Weak 条目，提升 `.42` 的
`file::VERSION`，并同步编解码、库存与旧产物重建诊断。版本号按该批次实际入口版本递增。
C1 的借用布局或编码不兼容时由 C1 先升版；`Spawn`/`SpawnFromList`
的 opcode 删除与升版由并行专项结算。G0 对账实际产物版本和 opcode 库存。`std.weak`
native 与对应运行时测试按新库路径保留。

## 11. F2：AOT 通用库调用

- 共享库调用走普通 Call/CallDyn；
- 所有调用族共用按类型区分的结果交接；扩展支持集时沿用 C1 的非拥有引用表示，不把借用结果接入拥有型释放；
- 通用 Drop 和类型化析构替代 ref 专用指令；
- 未支持的动态形态在构建期带位置拒绝，不回退 VM。

String/Bytes、闭包环境、Vec/Dict 的 RC 退役或保留分别由后续工作项证明，不计入“删除 ref”的虚假代码收益。

## 12. 文档改造清单

| 类别                  | 路径与当前证据                                                                                                                                                                                                                                | 工作项与目标                                                                                                                                                                      |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 所有权与类型 RFC      | `accepted/009a` 已写入 TaskScope 来源与 close 条款（其头部实施状态注明代码接线未启动）；`accepted/011` 已写入通用 Dup/Drop、跨模块签名与 `TaskSafe` 条款（缺代码落地）；`accepted/027` 已接入三值与证明契约                                   | C1 把 RFC-009a/011 已写条款中的通用 Dup/Drop、`TaskSafe` 与来源/路径证明接入代码，并核对 RFC-027 义务与证书接线；TaskScope 来源与 close 接线归并行专项；借用活性 DAG 进入 K       |
| 并行 RFC              | `accepted/008` 的 spawn 内 DAG/拓扑排序、`ref → Rc/Arc` 逃逸分析与自动降级 Weak 环检测；`accepted/010` 的「`spawn {}` 利用 `{}` 依赖驱动语义」与旧 `008` 引用；`review/032` 的 ExecutionPlan、reads/writes/resource_vars 和保留 SpawnFromList | 并行专项改普通求值、统一 spawn 形状和 TaskScope/Future；`accepted/008` 收缩为调度器与最小运行时 ABI，按当前固定 worker/ready queue/coop yield 核运行时，不沿用未实现调度承诺      |
| 执行与 FFI RFC        | `accepted/018` 的 ref 胖指针、RC 指令、静态 spawn 与资源串行；`accepted/026` 以 `.drop` 识别资源并自动串行                                                                                                                                    | E1/E2/F2 把 ref 胖指针与 RC 指令改为普通 Call/CallDyn 与通用 Dup/Drop；静态 spawn、资源串行与任务 ABI 归并行专项；借用 Ref 与内部 RC 保留                                         |
| 诊断 RFC 与文案       | `accepted/013` 的 E2029；`proof/verdict.rs`、`util/diagnostic/codes/e2xxx.rs` 与六个 locales 的 spawn ref 环条目                                                                                                                              | 撤销生产者后保留码号且永不复用；同提交核对码表、六个 locale、测试和 RFC 生命周期，错误码页构建期生成                                                                              |
| 条件 RFC              | `010a` 的 `spawn {}` 尾表达式值出口与 `return` 归块表述；draft `002` 的 FilePath/HttpUrl/Console 同路径自动串行、`034` 的 `ref 共享` 展示；`011c`/`027b`/`027c` 的 q/证书/关系规格；`039` 与 `architecture/02` 的阶段模型                     | 只在对应工作推进时改接线；`impl ≡ ref`、`total_ref`、参考实现和借用 Ref 保持原义                                                                                                  |
| 借用引用              | RFC-009、RFC-009a、RFC-018、类型系统「借用引用」与并发规范「作用域借用」                                                                                                                                                                      | C1 按「证明与调用契约」交付实际引用、证明擦除、跨模块和跨后端判据；作用域任务接线归 D1                                                                                            |
| SPEC concurrency      | `reference/language-spec/concurrency.md` 的普通块依赖排序、自动 Rc/Arc、否定 spawn while、资源名串行与旧运行时文法                                                                                                                            | E1 删除自动 Rc/Arc 叙述；统一 spawn 形状、捕获矩阵、TaskScope/Future、提交序结果/首错和 close 的整篇改写归并行专项                                                                |
| SPEC 类型、语法与 FFI | `syntax.md` 的 RefExpr/关键字与共享写回；`type-system.md` 的 ref Dup、环策略和借用限制；`ffi.md` 的资源自动串行                                                                                                                               | C1/E1 按 ValueCopy/Move/Dup 与借用重写 RefExpr、ref Dup 与环策略；共享写回、跨任务借用限制与资源自动串行归并行专项；顶层初始化依赖序和 `ref_data = &value` 借用保留               |
| 标准库参考            | `reference/stdlib/weak.md` 的 ref/Arc 与 upgrade 缺口；`stdlib/index.md`、`language-spec/stdlib.md` 的模块全景；`concurrent.md`/`net.md` 的任务链接                                                                                           | C2 写正式强弱句柄、Some/None、控制块和原子升级；任务 API 由并行专项按实际 exports 更新。生成区与手写区分别处理                                                                    |
| 开发契约              | `architecture/01` 的 17 项义务；`architecture/03` 的版本与等价判据；`llvm-aot-execution.md` 的旧布局/RC/ExecutionPlan；`verification.md` 的 ref/spawn 资源；formatter `types.md` 的 ref 规则                                                  | C1/E2/F2/G0 同步义务字段、版本、布局、普通调用与 Drop 次数；任务 ABI、结果/错误顺序与父路径恢复归并行专项；Γ 隔离负例保留                                                         |
| 教程与指南            | `tutorial/advanced/ownership`、`getting-started`、`tutorial/index.md`；`guide/language-overview.md` 的 ref/spawn；`reference/index.md` 的关键字表                                                                                             | C2/G0 使用正式库 API；spawn 捕获与结果/close 示例归并行专项；区分无全局 GC 暂停与具体回收成本                                                                                     |
| 现行叙事              | `explanation/manifesto.md`、`manifesto-wtf.md`、`2006-born-language-design.md`；`docs/src/index.md` 的 DAG/编译期安全承诺；`tests/yaoxiang/99-demos/COMPARISON.md` 的 ref 替代同步概念                                                        | G0 更新库共享与通用跨任务能力，Future 与显式同步叙述归并行专项；保留文体和历史代际叙事，删除不可证的成本与认知承诺                                                                |
| README                | 根 `README.md` 的 ref/自动 Rc-Arc；`docs/gh/README.en.md` 的对应英文内容                                                                                                                                                                      | C2/G0 分别同步库共享与准确成本口径；`docs/gh` 不在 docs auto-translate 覆盖内                                                                                                     |
| 语料与直驱测试        | 七个 ref 语料、`spawn_capture_standard.yx` 隐式写回、spawn env/VM/runtime/bytecode/driver/ownership/unsafe/W1003 测试                                                                                                                         | ref 语料按测试意图迁移；`spawn_capture_standard.yx` 隐式写回拆成 Move/库共享正例和普通容器冲突负例的工作归并行专项；保留 unsafe、W1003、hard dependency、Γ 隔离与通用 opcode 判据 |
| 工具与生成链          | `src/std/gen_docs.rs`/`gen_interfaces.rs`、code-tables、`check-obligations.py`、`test-gate-census.py`、`check-docs-truth.py` 的 ref 词表、LSP、bindgen、VSCode tmLanguage                                                                     | C1/C2/E1/E2 先改权威源再生成；检查器词表随 lexer 更新；生成区、普查表、TRACKING、英文镜像与错误码页走各自工作流                                                                   |

保留白名单包括 `Type::Ref`、`MonoType::Ref`、`PtrFromRef`、Borrow/Release、RFC-009a
DAG、通用 Drop/ReleasePlan、String/Bytes 与容器内部 RC，以及 git ref、`ref_data`
借用变量、`impl ≡ ref`、`total_ref`、`refactor`、LSP
references 和模块循环引用。通用规则文件、deprecated/rejected/archive/blog 历史文本不改写。

## 13. 测试、基线与兼容性门禁

每个实现工作项至少回答：

1. 条款依据或病史是什么；
2. 未修修订上的红判据是什么；
3. 哪个正确替代实现仍能通过；
4. 生产端与消费端是否都被直驱；
5. 同类未修路径是否有探针；
6. 不支持形态是否带位置拒绝；
7. 是否改变原先合规程序的对外表现。

### 普通借用引用验收

- 真实源码驱动自动 `&T`/`&mut T`
  调用、固定字段和运行时选中的返回借用；在不依赖内联的跨模块调用中，读取或更新实际选中的原对象。覆盖条件汇合以及经聚合存取的借用位置。
- 保留活跃借用时，拒绝局部来源逃逸、冲突写入、释放或使位置失效的移动与容器变更；最后一次使用后，对应合法操作通过。运行时选择有多个尚不能排除的来源时，对全部候选验证冲突。
- 对照 IR 与声明支持集内的 VM、AOT
  O0 和 O2：定长原生引用需要物化时使用目标指针布局；运行期不携带品牌、活性和证书。创建、复制或结束借用不增加分配、retain、release、借用检查或被借值的 Drop 次数。
- 编码变更按实际兼容边界升版或证明兼容；不兼容的旧产物给出重新构建诊断。原生编译与链接两端使用同一借用 ABI，受影响模块必须用同一 ABI 重新构建。

### 按值调用与终结析构验收

- 对照位置调用、命名顺序与声明不同的直接调用和方法重载：有副作用的显式实参按书写顺序各执行一次，结果落入正确的形参。格式化不重排实参表达式。统一求值顺序引起的行为差异单独审查。
- 以声明签名驱动实际调用。对比实现头写全、只写前缀和不写任何形参的合法形式：有副作用的实参仍求值；未转出的拥有值在函数出口恰好析构一次。带名实参的绑定和声明名的体内可见性保留。
- 用带可观察析构的资源区分退出路径：实参求值途中 `?`
  退出时，后续实参和被调方均不执行，调用方回收已准备但未交接的值；进入普通调用后，由被调方结算仍持有的值。覆盖正常退出、提前
  `return`、`?` 及条件转交或返回资源。
- 追踪被析构对象与字段的资源身份：`Drop(Self)`
  的自定义析构体只进入一次，之后结算仍持有的字段。覆盖析构体合法接管资源后原聚合不再结算该份责任，并拒绝再次析构或整体移出
  `self`。自定义 Drop 无显式 Dup 时，字段可复制也不派生 Dup。
- 在未修修订确认红例；用真实源码贯通直接调用、间接调用与跨模块调用，声明支持集内比较 VM、AOT
  O0 和 O2 的析构次数与可观察顺序。基线只记录条款允许的变化。

基线直接受影响快照共 18 个：`src/middle/ir/tests/snapshots/` 下 `tests/yaoxiang/04-concurrency/`
的 12 个 spawn 用例，`99-demos/` 下
`closure_concurrency`、`compare_concurrency`、`spawn_pipeline`，以及
`05-ownership/ref_shared`、`02-type-system/sum-types/option` 与
`src/std/tests/weak_ops.snap`。其中 5 个含 RcNew。普通借用 Ref 判据继续保留；C1 按实际引用降级的影响同批再生相关快照与语料基线。spawn 调度、捕获与结果协议引起的再生由并行专项承担。

`tests/baselines/corpus-parity.jsonl` 与 `examples/corpus_probe.rs`
含有并行修改，再生前必须基于当前工作树合并并人工 review。

必须同提交对账：

- IR 快照；
- 语料差分基线；
- TypeCheckResult 与 Driver 义务库存；
- opcode 单源、字节码版本与边界库存；
- 诊断码表和 locales；
- 测试资源画像与测试普查；
- AOT 等价账本。

不得删除红测试换绿。旧测试只有在条款撤销且替代覆盖成立后，才按测试退役流程处理。

## 14. 净缩减三本账

30% 只是待验证假设。最终度量必须覆盖事先声明的整个子系统闭包，包括所有新增目的地。

### 删除账 D

记录无继任者的纯删除。每项附零生产者、零消费者或条款撤销证据。

### 替换账 R

同时记录旧实现与新实现。搬家、改名和把逻辑移到另一层不计净删除。新增文件全部进入新实现行数。

### 保留账 K

记录保留理由与守护测试。借用 Ref、通用 Drop、证明内核、运行时原语和安全测试不得为了达到比例被移除。

### 初始账目

初始账目按符号与职责登记。D 记录没有继任者的实现片段，替代能力的旧新两端同时进入 R；同一宿主文件可以按不同片段分别归入 D、R、K。对应提交使用统一计数与
`git diff --numstat`
结算行数。每个旧 hunk 只归一个主账，跨项引用仅表示依赖；新增行只在 R 计一次，R 各项与 D 不直接相加。工作项列为「并行专项」的条目不计入本计划的净缩减结算，由并行专项按同一口径另行结算。

| 账  | 项目                         | 当前证据与载体                                                                                                                                                                                                                                                                                            | 结算条件或保留理由                                                                                                                                       | 工作项       |
| --- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------ |
| D   | 语言级 `ref` 语法与 AST 形状 | `KwRef`、`Expr::Ref`、parser/formatter/sema 专用分支，以及 bindgen `sanitize_ident`、LSP `KEYWORDS`、VSCode tmLanguage 的 ref 项                                                                                                                                                                          | 条款撤销后旧语法没有继任者；`ref` 的普通标识符用例另行覆盖                                                                                               | E1           |
| D   | 零生产 RC/Weak 通道          | `ArcClone`/`ArcDrop` 没有 IR 生产者；`WeakNew`/`WeakUpgrade` 没有 IR 或 translator 编码器                                                                                                                                                                                                                 | 以零生产证据删除对应 IR/opcode/编解码/VM 片段；活跃 RcNew/ArcNew 与 native Weak 分别进入 R                                                               | E2           |
| D   | 无执行消费者的调度分组       | `ExecutionPlan.groups`、`TaskGroup` 与静态拓扑分组                                                                                                                                                                                                                                                        | groups 仅在 normalize 与分析测试中出现，Future 协议没有该数据结构的继任者                                                                                | 并行专项     |
| D   | 旧环承诺与诊断               | type-system 的任务内静默、跨任务 lint、RFC-008 环策略、manifesto-wtf 的“不会泄漏”旧叙述与 E2029 生命周期                                                                                                                                                                                                  | 撤销旧承诺，退役生产者、文案与 locales；码号保留且永不复用，图代码在 R 的捕获与环策略迁移中结算                                                          | E1、G0       |
| R   | ref 构造与活跃 RC 通道       | `generate_ref_expr_ir`、`RcNew`/`ArcNew` 的 IR/opcode/编解码/VM、`Arc(T)`、`MonoType::is_arc`/`classify_mono`，以及 `RuntimeValue::Arc`、`ValueType::Arc`、`into_arc` 和 Arc 的 value_type、explicit_clone、Display、PartialEq、Hash、std.io、TypeOf 消费臂                                               | 标准库共享句柄、普通 Dup/Drop 与可信 ABI 同时计入旧新两端                                                                                                | C1、C2、E2   |
| R   | ref 逃逸与环图               | `ref_vars`、`inside_spawn`、`current_spawn_refs`、`field_assignments`、`escaped_refs`、`spawn_ref_graph`、`ref_holds_ref`、`detect_spawn_cycle`、`detect_cycle_dfs`，以及 `check_function`/`check_module`/`check_ownership`/`check_ownership_with_smt` 的返回位和 orchestration 到 TypeCheckResult 的接线 | Weak/区域环策略、旧 spawn 共享捕获拒绝与新义务表同时入账；通用捕获事实归并行专项                                                                         | C2、E1       |
| R   | 活跃 Weak 库路径             | `std.weak` native、`RuntimeValue::Weak`、`ValueType::Weak`、`from_arc_into_weak`、`upgrade`、Option(Arc(T))，以及 Weak 的 value_type、explicit_clone、Display、PartialEq、Hash、std.io、TypeOf 消费臂；Arc 仅作为依赖引用                                                                                 | 新库 Weak、Some/None、控制块生命周期和原子升级协议同时入账；未编码 opcode 只在 D 结算                                                                    | C2、E2       |
| R   | 变量名依赖边                 | `build_execution_plan`、`ExecutionPlan.task_deps` 与 bytecode 依赖表                                                                                                                                                                                                                                      | Future 读取、普通求值和显式同步同时计入旧新两端；groups 只在 D 结算                                                                                      | 并行专项     |
| R   | Resource 标记与资源控制边    | Resource trait、`ResourceKey`、`TaskMeta.resources`、`resource_last`、`control_deps`、`dependents_control`、`remaining_control`、`CallNative::ffi` 及 `TaskStatus::Cancelling` 与取消/ready/reachability 分支                                                                                             | 库访问、互斥、同步和显式结果依赖同时入账；覆盖 Embedded 拒绝、ready/reachability 与资源测试                                                              | 并行专项     |
| R   | `SpawnFromList` 专用通道     | lower、IR、bytecode、VM 的列表闭包路径                                                                                                                                                                                                                                                                    | TaskScope/Future 的有序结果替代旧实现；并行专项单独结算 opcode、版本、旧产物和测试                                                                       | 并行专项     |
| R   | Async 表示与依赖来源         | `RuntimeValue::Async`、`AsyncState`、`make_async_pending`、`force_value_in_place/clone`、`deps_from_args`                                                                                                                                                                                                 | 统一迁移为 Future 的状态、读取和结果协议，证明依赖只从 Future read 产生                                                                                  | 并行专项     |
| R   | spawn 语法与执行             | `Expr::Spawn`、`Expr::SpawnFor`、lower 与 VM 任务闭包                                                                                                                                                                                                                                                     | RFC-032 统一语法、显式环境、TaskScope/Future 与 close 同时入账；旧 `Instruction::Spawn`/`SPAWN` 在 TaskScope/Future 落地后删除，并由并行专项单独结算格式 | 并行专项     |
| R   | AOT 所有权事实来源           | `OwnedValueRule`、分散的调用结果接管、按 ScalarType 特判                                                                                                                                                                                                                                                  | 类型驱动 Dup/Drop 与所有调用族统一结果接管；B0 独立结算                                                                                                  | B0、C1、F2   |
| R   | 普通借用运行期降级           | 普通借用的访问位置形成、调用和结果表示；不计入下面 K 项的借用证明                                                                                                                                                                                                                                         | 旧新接线按实际 diff 同计；通过「普通借用引用验收」后结算                                                                                                 | C1、F2       |
| R   | 原生结构化任务               | LLVM 当前对 Spawn 使用带位置拒绝                                                                                                                                                                                                                                                                          | Task ABI、环境所有权、返回与错误编码属于新增替换面                                                                                                       | 并行专项     |
| R   | 文档、语料与生成物           | RFC/SPEC、七个 `ref` 关键字语料、spawn 快照、义务与 opcode 表                                                                                                                                                                                                                                             | 迁移与再生同时记录，英文镜像和生成表走工作流                                                                                                             | E1、G0       |
| K   | 借用与活性证明               | `&T`、`&mut T`、`Type::Ref`、`MonoType::Ref`、`PtrFromRef`、`ref_bindings`、`last_created_token`、`classify_var` 的普通借用分支、RFC-009a DAG                                                                                                                                                             | 补来源接线，保留借用证明能力；TaskScope 与 close 接线归并行专项                                                                                          | C1           |
| K   | 证明内核与精化证据           | `evidence_ref`、`refined_*`、Kernel/证书管线                                                                                                                                                                                                                                                              | 继续承担失败关闭的可核证明，不参与词面删除                                                                                                               | C1           |
| K   | 通用析构与 RAII              | Drop、Release、活性分析、作用域出口与递归字段析构                                                                                                                                                                                                                                                         | 作为库类型资源结算的共同基础                                                                                                                             | C1、C2       |
| K   | AOT 本地回收表示             | 32B 对象头、非原子 RC、destroy 槽、`YX_RC_TRACE`                                                                                                                                                                                                                                                          | 服务 String、闭包环境、Vec/Dict 与堆 Struct；跨任务原子能力另建                                                                                          | C1、F2       |
| K   | VM 本地表示                  | String=`Arc<str>`、Bytes=`Arc<[u8]>`、`Handle=Arc<Mutex<HeapValue>>`                                                                                                                                                                                                                                      | 与 AOT 布局分别计量，继续服务 VM 的 String、Bytes、List/Dict 等运行时值                                                                                  | C1、C2       |
| K   | 布局与优化                   | 当前 AOT 支持集内 Tuple/Enum 扁平值、Struct `layout.flat`、Perceus/FBIP、reuse/CoW                                                                                                                                                                                                                        | 保留现有布局与优化目标，文档按当前 ScalarType/llvm_type 修正                                                                                             | F2、G0       |
| K   | 通用闭包环境                 | `SynthEnv`、`capture_operand`、MakeClosure/LoadUpvalue、创建点 upvalue 类型                                                                                                                                                                                                                               | 扩成类型化捕获事实，普通 Lambda、spawn 糖与库任务 API 共用                                                                                               | C1、并行专项 |
| K   | 调度器实现                   | TaskId/TaskOutcome、显式 hard dependency、固定 worker、共享就绪队列、协作时间片、环与公平性检查                                                                                                                                                                                                           | 仅收缩语言语义，通用运行时能力继续服务 TaskScope                                                                                                         | 并行专项     |
| K   | 格式安全检查                 | `.42` 的同版校验与旧版本拒绝机制                                                                                                                                                                                                                                                                          | 保留版本边界检查；每组 opcode 变更分别升版并给出旧产物重建诊断                                                                                           | E2           |
| K   | 通用诊断与序列化             | 其它关键字的 E0018、E2029 码号不可复用记录、借用 `MonoType::Ref=49`、Borrow/Release 类型往返、opcode 单源与解码门禁                                                                                                                                                                                       | 只退役 ref 专属期望，通用诊断和格式检查继续生效                                                                                                          | E1、E2       |
| K   | 安全判据                     | 借用、Drop、字典/列表回收、VM/AOT 等价与负向测试                                                                                                                                                                                                                                                          | 按条款迁移或增加守护，不以缩减为由删除                                                                                                                   | 全部         |

### 报告口径

- 生产代码使用统一的非空非注释行统计；
- 测试和文档分别报告；
- 与 `git diff --numstat` 对账；
- 同时公开全 `src/` 生产代码净变化；
- 只有替代实现、迁移和旧路径删除全部完成后才出最终结论。

未达到 30% 时，结论是假设未成立，不扩大删除范围。

## 15. 当前看板

- [x] 总架构 Issue 与联合修订范围已建立：#640；
- [x] 实施计划与文档权威边界已建立；
- [x] A0 完成生产者/消费者与度量基线；
- [x] B0 完成独立内存安全红绿证据；
- [x] RFC-009 与 RFC-024 完成就地修订；
- [ ] C1 通用类型、普通借用引用与资源 ABI 通过评审（实现 Issue
      #645）；须通过「普通借用引用验收」和「按值调用与终结析构验收」；
- [ ] C2 本地 Shared/Weak 纵向切片通过（实现 Issue #646）；AOT 首个切片已合入，总体验收未完成；
- [ ] E1 完成语料迁移与语言级 ref 删除（实现 Issue #648）；
- [ ] E2 完成旧 RC/Weak IR、字节码与 VM 面删除（实现 Issue #649）；
- [ ] F2 完成 AOT 通用库调用（实现 Issue #651）；
- [ ] G0 完成文档、兼容性与净缩减收口（实现 Issue #652）。

D1（#647）、F1（#650）与原生结构化任务移交并行专项，不在本看板跟踪。

## 16. 后续库设计工作项

以下事项在对应实现 Issue 中裁决，不阻塞本计划启动：

- 作用域可变借用的路径拆分（C1 来源/路径证明，#645）；
- 可选作用域区域的归属、逃逸提升和集中析构（C2 扩面，#646）；
- 旧 RC/Weak 字节码版本迁移和旧产物诊断（E2，#649）；普通借用编码兼容由 C1 验证；
- wasm、无 OS 线程和无 AOT 目标的库导出边界（C1 #645 与 C2 #646 按导出模块归属裁决）。

任务相关的库设计见本计划 §9「并行专项：移交边界」。

## 参考

- [Issue #640：总裁决、证据与替代方案](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009：所有权模型](../../rfc/accepted/009-ownership-model.md)
- [RFC-009a：借用证明管道](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-024：并行模型](../../rfc/accepted/024-concurrency-model.md)
- [RFC-027：编译期谓词与统一静态验证](../../rfc/accepted/027-compile-time-evaluation-types.md)
- [RFC-018：LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md)
- [LLVM AOT 执行计划](./llvm-aot-execution.md)
- [验证核心设计](./verification.md)
