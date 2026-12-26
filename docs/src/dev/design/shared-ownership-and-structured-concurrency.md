---
title: '标准库共享与结构化并行改造计划'
description:
  'Issue #640 的实施工作分解：共享所有权库化、spawn 结构化、AOT/IR 退役、兼容性与净缩减度量'
---

# 标准库共享与结构化并行改造计划

> **状态**：RFC-009 与 RFC-024 已修订，A0 与 B0 已完成，C1 正在实施。
> **总裁决与证据**：[Issue #640](https://github.com/ChenXu233/YaoXiang/issues/640)。  
> **基线修订**：`6471ef9461615110734aad300f6dfbd85bba151b`。

本文是面向贡献者的实施计划。本文只规定工作分解、依赖、验收与度量；语言语义由既有 RFC 就地修订后分别承担，本文不是第二套所有权或并行权威。

## 1. 目标

本计划把共享所有权和任务策略从语言专用机制迁移到普通标准库类型，同时保留直觉化语法：

- 删除语言级 `ref`，保留第一阶段的 `&T`/`&mut T`；
- 在类型或构造处一次确认共享策略，后续按类型自动执行 Dup/Drop；
- 共享、Weak、区域和环策略由标准库提供；
- 类型签名直接承载资源、访问与跨任务能力；
- 保留 `spawn {}`、`spawn for` 等糖，底层统一任务作用域与结果协议；
- 删除变量名调度 DAG、资源名自动串行和语言级 RC 专用通道；
- 让 AOT 消费通用类型、证明、调用与 Drop 事实，不再重建所有权语义。

## 2. 非目标

本轮不做以下事项：

- 不把 `&T`/`&mut T` 立即改成普通库类型；
- 不等待完整 Π/Σ 内核才允许首个共享库原型；
- 不删除证明内核、通用 Drop、借用活性图或内存安全测试；
- 不用裸 `Unsat`、`Unproven` 或自动运行时检查替代证明；
- 不把 String/Bytes、闭包环境、Vec/Dict 的内部 RC 与语言级 ref 混成同一删除项；
- 不要求用户把 `spawn for` 改写为 par_map；库入口可以作为降级目标，但不取代直觉糖；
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

TaskScope、Future 的正式模块与函数名由 D1 裁决（#647）；共享类型公共命名见本计划 §7「C1：通用类型与可信资源 ABI」（#645）。

语义修改顺序固定为：

1. RFC-009 与 RFC-024；
2. RFC-009a、RFC-011 与 RFC-027；
3. RFC-008、RFC-032、RFC-010、RFC-026、RFC-018；
4. SPEC、开发契约、标准库参考与用户文档；
5. 生成器、翻译工作流与跟踪表。

任何实现文档与 RFC 冲突时，先停止实现并核对权威链，不在后端另造语义。

## 4. 总体工作分解

| 工作项 | 内容                                                | 依赖          | 放行条件                                                                        |
| ------ | --------------------------------------------------- | ------------- | ------------------------------------------------------------------------------- |
| A0     | 裁决、文档映射与度量基线                            | 本计划与 #640 | 范围、删除/替换/保留账和兼容性口径完整                                          |
| B0     | 普通 Call、CallDyn 与 owned dead def 的独立安全修复 | 无            | 未修修订红判据、当前修订绿判据、O0/O2 与 VM 对照齐备                            |
| C1     | 通用类型、Dup/Drop 降级与可信资源 ABI               | A0            | 无具体共享类型名特判；证明失败关闭；最小资源与任务原语 ABI 及跨后端边界有正负例 |
| C2     | 本地 Shared/Weak 纵向切片                           | C1            | 类型→IR→VM/AOT 全链路通过；未知形态拒绝                                         |
| D1     | 通用捕获事实、任务作用域与结果协议                  | C1            | 捕获矩阵、join、错误和任务能力均有正负例                                        |
| E1     | 旧语料迁移与语言级 ref 删除                         | C2、D1        | 迁移覆盖完整；无旧语法和 escaped_refs 生产者                                    |
| E2     | 旧 RC/Weak IR、字节码与 VM 面删除                   | E1            | 字节码升版、旧产物拒绝、opcode 与义务门禁对账                                   |
| F1     | 隐式调度 DAG 与资源名串行退役                       | D1            | Future/结果依赖单源；无 ExecutionPlan 与 ResourceKey 语言专用路径               |
| F2     | AOT 通用库调用与结构化任务支持                      | C2、D1、B0    | 声明支持集内 VM/O0/O2 等价，未支持形态带位置拒绝                                |
| G0     | 文档、兼容性与净缩减收口                            | E2、F1、F2    | 全部工作项终端化，账本和文档无欠账                                              |

B0 与 A0 可以并行。C2 的 VM 与 AOT 适配可以分开施工，但在 C2 总体验收前不得宣称 Shared 已具备双后端支持。D1 不必等待 C2 的 AOT 部分。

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

| 当前形态                                                                                       | 目标形态                                                                                                                                              | 迁移与验收                                                                                                                                                                    |
| ---------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `value = ref input`，由编译器选择 Rc/Arc                                                       | 在构造或类型声明处选择标准库共享策略                                                                                                                  | C2 验证构造、赋值、传参、返回与聚合均按该类型 Dup/Drop 执行                                                                                                                   |
| `Arc(T)`、`Option(Arc(T))` 类型注解                                                            | 使用所选共享句柄及其升级结果类型                                                                                                                      | 迁移 `option.yx`、`option_annotation_mismatch_err.yx` 与 `ref_shared.yx`，保留泛型匹配正负例                                                                                  |
| `weak.new` / `weak.upgrade`                                                                    | Weak 观察共享句柄，升级返回 Some/None                                                                                                                 | `weak_ops.yx` 同时覆盖存活升级、释放后 None、控制块存活和原子升级竞态                                                                                                         |
| `shared = ref data` 后在 spawn 中捕获                                                          | 构造具备跨任务能力的共享句柄，并捕获该句柄绑定                                                                                                        | 重写 `spawn_ref.yx`，使任务实际捕获 `shared`；`compare_concurrency.yx` 增加结果值断言                                                                                         |
| 普通 Struct/List/Dict 经 spawn 隐式共享写回                                                    | 使用具有公开可变访问与同步契约的库类型                                                                                                                | 增加 Move 捕获正例、共享写回正例和普通容器冲突负例                                                                                                                            |
| FilePath、HttpUrl、DBUrl、Console 按资源名自动串行                                             | 使用顺序求值、Future 依赖、Mutex、Channel 或库同步契约                                                                                                | 覆盖互斥路径放行、读写冲突诊断和显式同步结果顺序                                                                                                                              |
| `spawn for` 的结果                                                                             | TaskScope 按输入顺序收集 Future 结果                                                                                                                  | 增加非 Void 结果与部分失败用例；当前 VM 丢弃结果的路径由新协议替换                                                                                                            |
| `spawn { a, b, c }` 的结果                                                                     | TaskScope 按直接子表达式源码顺序组合结果（RFC-024 §1.1）                                                                                              | 增加多结果非 Void、解构赋值与部分失败用例；与块内语句值出口的交互按修订后 RFC-024/RFC-010a 核对                                                                               |
| `spawn while`                                                                                  | RFC-032 新增形态；按迭代顺序收集结果（含零轮），条件在父作用域顺序求值，close 等待全部已提交任务并传播提交序首错；需要前轮结果或错误时读取对应 Future | 新增跨轮提交、显式等待、条件错误与 close 测试；9469 旧 RFC 的结果收集未定义，`?` 停止后续迭代，未 `?` 的错误被吞并继续，迁移时分别由条件 Future read/`?` 与任务体显式处理表达 |
| spawn 块/迭代的错误                                                                            | close 等待全部任务，按提交序传播首个错误                                                                                                              | 覆盖失败后的剩余任务 join、结果 Drop、条件错误和提前返回                                                                                                                      |
| `ref` 作为保留关键字                                                                           | `ref` 成为普通标识符                                                                                                                                  | 退役 `ref_keyword_bug.yx` 的旧诊断判据，并以普通绑定用例覆盖新行为                                                                                                            |
| type-system 的任务内静默、跨任务 lint，RFC-008 的环策略，以及 manifesto-wtf 的“不会泄漏”旧叙述 | 使用 Weak、满足所有权与逃逸契约的区域或专用环策略                                                                                                     | 覆盖强环生命周期、Weak 断环和区域关闭时的集中析构                                                                                                                             |
| 含旧 RC/Weak opcode 的字节码                                                                   | 使用新版本字节码与普通库调用编码                                                                                                                      | E2 将 VERSION 从 5 升为 6（E2 阶段值），验证旧产物诊断、79→73 的 opcode 库存和编解码边界；F1 删除 Spawn 组后继续升版                                                          |
| 含旧 Spawn/SpawnFromList 的任务指令                                                            | TaskScope/Future 落地后删除旧 Spawn 与 SpawnFromList，由普通 Call/CallDyn 和最小任务 ABI 接管                                                         | 每次指令变更分别升版并登记 opcode 库存、编解码、旧产物诊断与执行测试                                                                                                          |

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
| 借用与现有内部 RC         | `Type::Ref`、`MonoType::Ref`、`PtrFromRef`、Borrow/Release；String/Bytes、闭包环境、Vec/Dict 的 RC                          | 与 `Expr::Ref` 和 RcNew/ArcNew 分属不同生产链                                                                                                                                                                         | 全部进入 K；按符号核对，不做词面删除                                                                                         |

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

- 返回借用必须记录派生自哪个参数；
- 写入必须使受影响访问路径上的旧假设失效；
- 分支汇合只保留所有路径共同成立的事实；
- 循环和提前返回必须结算同一份所有权事实；
- 跨模块调用只依赖导出类型签名，不反查实现体。

新资源路径只接受结构证明或经内核检查的证书。现有 legacy 证明路径的行为迁移另案处理，不在本计划中顺便改变。

### 可信 ABI

标准库所需的最小 ABI 只覆盖：

- 分配与释放；
- 共享句柄的构造、复制、读取与析构；
- 原子共享操作；
- Weak 的降级与升级；
- 任务创建、等待、结果和错误传递。

native/unsafe 实现属于信任边界。调用方证明不替代对 ABI 实现的审计和测试。

### 实施切片与接合

- C1A 已使用内部测试句柄验证类型契约、跨模块导出、普通 Call 与 Consume/Borrow 事实，并通过独立复审；generic 生命周期本体与执行链、discarded
  direct Call 死结果均有 lowering 与 VM 直驱；closure
  upvalue、global（含跨模块限定名与别名）的 Dup 读取、Consume 临时值及局部 owning Drop 均有直驱；
- C1A 的 lowering 与 VM 直驱覆盖直接调用结果经同块 `Move`、独占前驱上的前向 `Phi` 转发后丢弃的路径。
  编译器只在产生持有者的分支执行用户 Drop。具名绑定、真实返回和混合分支中的局部读取保留原有所有权。
  `CallDyn` 丢弃结果已与 direct `Call`
  共用同一候选识别、定义点释放与用户 Drop 降级管线（局部 lambda 物化返回类型的 `expr_value_type`
  回退同步补齐）；具名绑定 `CallDyn` 结果（如 `kept = make_fn()`）也已接入上游 `typed_drops`：
  未注解局部函数/lambda 绑定的返回位在候选推断一致且不含未解类型变量时回写 `type_ledger` 与
  `scope`（非拒绝式，不一致候选不写回），使 `kept` 在作用域出口及提前 `return`
  路径执行类型化用户 Drop
  （带 `Dup` 契约的类型按 RFC-009 §1.2 在返回时执行 `Dup` 并释放原绑定）；循环词法块内 `CallDyn`
  绑定局部的每轮出口 Drop 已接通（类型化 Drop 槽位查找与通用 Drop 统一走当前词法链 `lookup_local`，
  消除 lowering `symbols` 与所有权 `scope_vars`
  双栈深度错位导致的循环内 E3005）；重赋值路径（`overwrite_drops`）在右值为 `Dup`
  契约类型时，`Move` 进目标局部槽的持有者只由重赋值守卫与槽出口各释放一次（值释放事实
  不再额外降级成第二次用户 Drop），循环与分支下重赋值旧持有者的守卫结算亦有 VM
  直驱；`while` 表达式体尾值绑定的类型账本键在嵌套语句检查返回后恢复（`check_stmt` 保存
  并还原 `current_stmt_key`），该绑定因此进入 `typed_drops`，单轮循环的持有者由作用域
  出口执行一次用户 Drop；多轮 `while` 的体尾值写入结果槽前，经体尾语句边界的条件化 typed
  Drop 释放上一轮持有者（`scope_drops` 记条件项，lowering 先落临时值、在旧值 Drop 后
  `Move` 进结果槽并重设 owning 标志；条件 Drop 守卫调用改用独立的 Void SSA 结果，
  避免无 dst 的字节码调用覆写槽 0）；赋值右值、按值实参等消费位置上的 `if` 分支尾、
  块尾、`while` 体尾与 `match` 各 arm 尾读取 `Dup` 契约变量时会补登隐式 Dup 点
  （此前未登记，同一持有者会被两处 Drop）；尾读 Move 契约变量也登记 move 点，
  把该 Var span 记入 consume_value_moves（lowering 把尾读 SSA 结果计作
  owned_move，分支尾实参才进入 owned_values 而非仍走通用 Drop），并在消费
  表达式后的 merge 节点补 VarOp::Move（此前只按 Read 统计，原槽与结果槽各
  Drop 一次而 live 下溢）；赋值初始化器为 `Expr::Block` 时，`walk_expr` 已遍历其
  语句，旧的“递归处理 Lambda/Block 函数体”又 `walk_stmts` 一遍，令新补的 merge `VarOp::Move`
  被第二遍读误报 E2014（`h = { source }`）；移除这次重复 block
  遍历后 block 尾 move 计数为 dups=0、drops=1、live=0、destroys=1（Lambda 的
  单独体遍历保留）；`match` 的 scrutinee 与各 arm 体也接入分支 CFG
  遍历，arm 内对外层变量的读/移动进入数据流（pattern 绑定按 arm 声明登记，避免
  循环中误报 E2014；此前 match 整体落到 `_` 被跳过）；`expr_value_type` 补
  Match 结果类型（沿各 arm 尾值与 if 尾递归），消除 match 结果寄存器预置
  Load Void 后 SSA/Phi 继承 Void 的类型错误——值释放规划据真实类型为分支尾
  实参插 Drop，并纠正 15 份快照中的结果槽/值类型；只有非 Void 返回的函数体
  才对尾表达式做隐式返回值消费（Void 函数体尾是丢弃语句，否则 `if ... else { h }`
  会把 h Move 掉却无人 Drop）；函数体尾表达式隐式返回也按同一尾值口径登记
  （直接尾读与 `if` 分支尾均进入 `dups`），并把 Move/Phi 转交链上的持有权传到
  最终使用者（转交源
  的 `Drop(Value)` 不再降级成第二次用户 Drop，实参在 callee 运行期间仍存活）；
  显式 `return` 携带分支表达式时先捕获返回语句的 plan id 再生成表达式，不再因体尾
  语句改写 `current_plan_id` 而漏消费 return Drop 计划（E3005），该路径的
  Dup/Drop 计数正确；新建资源的调用结果（构造器、`if`/块尾）在字段读取、按值实参等非聚合转交
  使用上的 `Drop(Value)` 都按类型 Drop 契约结算（此前只认 Dup/consume 结果，
  通用 Drop 在 VM 为 NOP 而泄漏）；同时沿 Move/Phi 反追聚合写入源并从
  owned_values 剔除，避免把 StoreIndex、StoreField、NewTuple、CreateStruct、
  MakeClosure 等的源误当临时值再 Drop（曾使 for 列表字面量元素多一次 Drop）；
  按值 Move 形参的析构责任移入 callee：函数出口、return 与提前退出候选纳入形参，
  lowering 为形参初始化 owning 标志，调用方不再用 consume_value_moves 另发实参
  Drop（否则返回同形参时双 Drop）；Dup 形参仍走调用方 Dup 结果释放；
  局部已注解 lambda 赋值的按值 Move 形参也进入 return/early-drop 与出口 Drop 候选，
  并以形参声明类型显式初始化 closure lifted function 的 owning 标志（此前 E3005
  「Drop 计划缺少 … owning 标志」；无显式 Drop 契约的未解 TypeVar 不入册）；
  元组聚合按 RFC-009 §1.3/§3.2 派生 Dup 与递归 Drop：全字段可复制时整体 Dup；
  构造元组的 Dup 字段读取补登记隐式 Dup（整体复制经 lowering 合成 `__yx_aggregate_dup_<type>`
  逐字段调用已证明的 `dup` 并重建元组），元组字段读取在 LoadField 后按 planned Dup
  发字段 `dup`；字段含显式 Drop 的元组进入 typed_drops 与 return 候选，lowering 合成
  `__yx_aggregate_drop_<type>` 逐字段调用 Drop（嵌套元组递归），聚合局部槽的 owning
  flag 按计划聚合类型创建（槽类型占位 Tuple(Void,..) 不丢契约）；字段路径查询先剥
  `&T` 再选字段，避免把 `&Struct.field` 误当整个 Struct；Struct 聚合按同一条 §1.3
  派生仍可整体 Dup（has_explicit_drop 只认显式 trait，聚合 Drop 契约另走
  has_drop_contract）；Struct 与经 struct_definitions 解析的 TypeRef 字段递归生成
  Dup/Drop helper，结构体构造器调用实参从调用方临时值释放中剔除（所有权转入字段）；
  非调用来源死值：未被使用的元组字面量 SSA 结果进入 discarded 集合（释放侧共用
  call_value_result 扩为 Call/CallDyn/NewTuple/CreateStruct，定义点补 Drop 并走
  聚合 Drop helper），不再泄漏字段；元组字面量元素类型由 expr_value_type 逐位写回
  （跳过通用 pre-note 写出的 Tuple(Void,..) 占位），使值与释放规划可见真实字段类型；
  元组字面量解构赋值 `(a, b) = (...)` 的绑定名登记 scope_vars/Declare/record_binding，
  按 record_consumed_value_dups(rhs) 补字段隐式 Dup；lowering 快路径用 expr_value_type(elem)
  初始化各绑定 owning flag，作用域出口 typed Drop 生效（此前 DestructureAssign 未进
  ownership 遍历，资源字段泄漏）；非字面量 `Expr::Var` 的 Dup 元组解构也按字段在
  绑定名 span 登记隐式 Dup，lowering 在 LoadIndex 后 emit_planned_dup 并把临时元组
  SSA 的类型清为 Void 以免整元组再次 Drop；非字面量 RHS 的解构绑定统一登记
  scope_vars/Declare：Move/Linear 元组变量整值记为消费移动并清除源 owning 标志，
  调用或其他临时元组把字段逐个转交绑定且把临时聚合 SSA 清为 Void，Dup 契约字段直接
  接管原值而不复制；lowering 对非 Dup 源解构后的每个绑定按计划类型初始化 owning flag，
  作用域出口或返回时按类型执行用户 Drop；表达式 walker 推断嵌套块时也逐条语句切换类型
  账本键并在退出后恢复外层键（与 StatementChecker 同规），使块内解构等局部绑定按声明键
  查到 Drop 契约，内层退出释放而块后的外层绑定仍正确记账；match 模式绑定在新的资源 scrutinee（非变量/字段/索引）
  上按 arm 局部持有者接入所有权：arm 入口登记 Declare、初始化 owning flag，出臂（含提前 return）
  按绑定类型执行用户 Drop；守卫失败路径先释放本 arm 已绑定的资源再转下一臂；绑定名的尾读在
  消费值位置按 Dup 隐式复制或 Move 转移，丢弃结果的语句位置不复制；出臂恢复同名遮蔽的绑定深度，
  或模式绑定名去重，外层变量在臂后仍可读；变量/字段/索引 scrutinee 的模式绑定仍保持既有单持有者；
  `wrapped` 中定义块支配全部使用、且定义先于同块使用的跨轮回边 SSA 值，按块级活跃性
  在本轮最后使用后且不再活出时发 `Drop(Value)`（寄存器分配仍把 `wrapped` 整值保守扩到函数末）；
  入口路径可绕过定义或同块先用后定义的 `wrapped` 形态仍整值跳过；零迭代 while 的表达式结果仍是
  既有 Void 占位，但直接值绑定先把 owning flag 置 false，只有体尾实际写入结果槽才经
  mark_owning_flag_after_write 置 true，并登记为可能未产出持有者的绑定：其作用域出口、提前返回与
  覆写等 typed Drop 即便计划未标 conditional 也统一经 owning flag 守卫，不再对零迭代的 Void 占位
  调用用户 Drop；多轮 while 体尾读 Dup 契约源变量的每轮隐式 Dup 与旧持有者覆写有 VM 直驱；
  非调用来源的死值按“是否产生新持有者”分流：C1 的聚合派生覆盖 struct/tuple，其新建自有结果仍由
  Call/CallDyn/CreateStruct/NewTuple 候选识别；LoadField/LoadIndex、块尾局部读取是别名或读借用，
  不另造持有者，未绑定的字段/局部结果由原名或聚合所有者结算；6 条原生 VM 直驱分别钉住块尾局部读取
  保留命名所有者、元组字段读取保留元组所有者、丢弃的 if/match 新鲜元组只释放选中分支，以及
  while/for 每轮丢弃的新鲜元组逐轮释放；enum/容器不在 C1 聚合派生范围，仍按各自类型规则另案；
- C1 前端共享类型命名空间、原生生命周期契约与限定注解切片：`std.ownership`
  的点式原生导出名（`LocalShared.new`
  等）按类型前缀收成嵌套合成命名空间，整模块导入、分组导入与模块别名引用可逐段解析；声明检查与表达式推断共用
  `namespace_member_fields`，叶子保留真实 native 签名供调用点实例化。前端初始化又从同一份已登记的
  `native_signatures` 取出 `LocalShared`/`AtomicShared`/`Weak` 的 `dup`/`drop`
  导出，以真实签名和 native 目标登记为可调用的 Dup/Drop 契约，不另写 ABI；所有权层据此把三种共享句柄判为
  Dup、对持有者发出 typed
  Drop，lowering 直接调用对应的原生目标。原生签名注册只对导出模块自己的点式类型头
  把平写名升格为模块限定身份，`std.ownership.Weak` 与旧 `std.weak.Weak` 不再混同；泛型 trait 查询按
  完整名义身份命中模块登记契约。5 条 VM 直驱钉住 LocalShared/AtomicShared 作用域出口、ownership Weak
  降级后复制各持有者分别释放、LocalShared 两次读产生 dup2/drop3，以及带独立命名所有者的丢弃临时值释放；
  LocalShared 的 VM 作用域出口用例显式标注 `std.ownership.LocalShared(Int)`，仍只调用对应原生 Drop。
  类型位的点式路径调用先以 BP_CALL 保留为带完整写名的依赖表达式，再经同一常量续接入口按
  `allow_const_expr` 继续 Pratt（可消费 `foo.bar(1) + 2`，但黑名单阻止吞掉标注后的 `=`）；
  持有 ImportFace 的语义转换才判定它是已声明限定类型还是合法值依赖调用，不按标识符大小写猜词性。
  `StdModule.native_type_arities` 是原生不透明泛型族的权威声明（三个共享类型各恰一个类型参数），随
  `ModuleInfo` 进入签名升格、限定名解析与注解元数校验。`ImportFace` 把 `use std.ownership` 的
  `ownership` 及 `as own` 命名空间别名还原成 `std.ownership`；规范公共名与别名限定写名都可用于
  返回值、局部、记录/结构体字段与嵌套实参。AST 到 MonoType 的唯一结构转换 `from_ast_with` 覆盖全部
  13 个类型变体并接受导入上下文钩子，限定实参表达式与类型树共用同一名字/容器归一，所以
  `LocalShared(List(Int))`、`List(own.LocalShared(Int))`、元组嵌套及纯限定 `std.json.Json` 均保留
  规范身份，裸 `List(Int)` 仍落 Vec 面。限定身份表只收已声明类型（`mono_type` 存在）与原生不透明
  类型头，`std.result.Error`/`std.assert.Assert` 等幻名/类型族不借限定写名获得模块身份。
  注解校验递归下钻限定调用实参：嵌套未知类型报 E1003、内外层漏参/多参报 E1060；纯限定路径先承认
  `resolves_type_name` 已声明类型；函数形参逐项检查后只检查返回位，每条违规仅发一次诊断。
  `ownership_namespace` 34 条前端回归、13 条限定校验边界与 7 条 parser 续接测试锁定上述行为；
  点式调用实参的常量泛型字面量/表达式（`Array(Int, 2)`/`Array(Int, 1 + 1)`）、引用与函数类型实参经
  类型语法递归转换；解析失败恢复位置并回落原值表达式通道，简单名字常量仍保旧 ConstExpr(Call)
  形状。结构化实参成功后也回到统一后缀/常量续接通道（`+ 2`、`.field`、cast 目标），不吞标注等号。
  已导入幻名/类型族（`std.assert.Assert`/`std.result.Error`）在校验面合法可见但不进
  `type_identity`，结构化实参经 `resolve_generic_head` 未解析也不得伪造 Nominal，与简单实参一致；
  真正未知姓名仍 E1003，旧依赖表达式、`std.weak.Weak` 平名及未注解/显式注解共享句柄生命周期保持。
- C1 通用和类型载荷的 Drop 计划：所有权层按`TypeEnvironment.sum_types`与模块注册的声明变体/形参名，
  对每个含 Drop 载荷的变体生成 typed Drop（按真实声明标签而非硬编码 Some）；别名经
  `drop_plan_type` 展开后存入计划，lowering 对任意有 typed_drop 计划的绑定用计划类型初始化 owning
  标志，修复源构造与普通函数返回 `Option(Owned)` 的 E3005。变体模板载荷内 TypeRef 别名在 lower
  判 Drop 与生成 helper 前沿 typecheck bindings 展开（递归环/深度保护），修复
  `Ticket.owned(Owned)`、
  `Fixed(Int).owned(Owned)` 与多元组载荷的 E3005。原生 Weak.upgrade 的 `Option(S)` 路径与源级
  `Option(Owned).some/none`、别名 Some/None、函数返回、用户同名反序变体（以及
  `Ticket`/`Fixed`/`Pair`
  模板别名载荷）共有 11 条新 VM 回归：Some 载荷释放到 (strong,weak)=(0,0)，None 跳过并正常退出；
  lifecycle 125、ownership layers 67、native std ownership
  30 通过。泛型函数体在单态化前按 Move 类型形参
  做所有权决策，返回形参的通用补偿在 IR 装配后识别原泛型 IR 中所有可达 Ret 仅返回同一形参且无形参复制
  的路径（含单次定义具名别名链、first/second、可达 match 合成 Void sentinel 跳过），并沿无捕获闭包
  MakeClosure/Load/Move/同目标 Phi/单次定义本地别名追踪函数值到原泛型目标；仅撤销调用点被返回实参
  临时值的 typed-drop，保留未返回实参与 consume 的释放。13 条 VM 回归覆盖直接/嵌套 id、wrap、
  first/second、本地别名返回、间接 g=id、match 多返回、AtomicShared、Weak、Int 正例与 consume 返回
  Void 仍释放参数；另有真实 Move 类型形参释放缺口：泛型 consume(idVoid) 或不返回形参的
  discard 对 LinearHandle 调用前 DROP_CALLS=0/LIVE=1，调用点仅有通用 Drop 占位且未转 typed。新增
  generic_param_origins 共用数据流与 generic_consumed_params_safely 不动点：仅对声明为裸 T、未返回/未逃逸、
  只经 Load/Move/Phi/Drop 占位或传给已证明安全消费泛型形参的值，在 module_ir 装配后把既有最后使用
  Drop 占位转 typed Drop；Store/闭包/聚合/未知调用保守拒绝。新增7条（LinearHandle consume/discard/
  嵌套红转绿、原生共享/临时/非泛型正例、identity 防误删），test_yx_generic_20、lifecycle 140通过。
  driver 在 link_module_irs 合并且返回补偿后、entry/单态化前调用
  reconcile_linked_generic_consumed_move_drops，复用同一 generic_consumed_params_safely 与替换定位，按
  合并后具体类型和各单元 trait_table/registry 解析显式 Drop
  target，将跨模块已有 Drop 占位 typed 化；
  真实两文件 LinearHandle consume Void/discard Int/nested consume 修前 drop_count=0 转绿，identity
  防误删为绿，新增4条跨模块VM。驱动在合并 IR 上还跑返回补偿，使跨模块 id、具名别名返回、函数值 g=id、
  consume 控制与不同来源不误补偿 5 条 multifile 回归通过；单文件补偿幂等。泛型返回形参又扩展单来源
  聚合树：generic_param_identity_returns 在标量路径失败后，以 ParamReturnTree 沿 Load/Move/Phi、NewTuple/
  CreateStruct/CreateVariant 追踪 Param 与 Tuple/Struct/Variant 子槽；所有可达 Ret 须同树且恰有一个
  Param 出现，条件不同来源/同源多槽/参数多次出现拒绝，只消费最终 Ret 可达构造节点，其它字段与调用拒绝，
  调用点仍仅取消对应实参临时值 typed-drop。tuple wrap(T)->(T,Int) 的 LocalShared 修前 double-release
  红转绿，enum WrapEnum(T).only(x) 绿；tuple LinearHandle 是绿控制。record constructor Call 初版仅
  绿控制，后续已修其真实字段释放并纳入来源树（见下）。新增两模块 tuple wrap LocalShared 与
  LinearHandle 回归（test_yx_crossmodule 6、lifecycle146）：
  临时禁用 linked 的 reconcile_generic_return_aliases 时 Shared 例报 handle 2 unknown/double-release
  红证，恢复后绿，说明既有 linked 返回 pass 自动复用聚合 fallback，无需第二套 hook。残余：跨模块消费
  只处理能找到显式 Drop trait
  target 的具体类型，需聚合 helper/无显式 Drop 的初版仍保守；后续 linked 已复用 generator 接入
  aggregate helper（见跨后端段）。record 字段释放及 constructor Call 返回来源已补：lower
  generic_record_field_types 用 struct_definitions+struct_type_params+replace_type_params 展开 Generic
  record字段，field_needs_drop/aggregate_fields递归；emit_release_drops_filtered对ownership未给typed
  drop的局部按lower字段事实调typed_drop生成helper；emit_early_release_drops无consume_return_drops
  时也在Ret前消费generic release。generic wrap<T>(x)->Box(T)=Box(T)(x) 的LinearHandle调用修前DROP=0
  （holder Generic Box(LinearHandle)无ownership typed plan且drop落Ret后），修后DROP=1；BoxLocal具名
  局部原绿、临时表达式+live anchor绿、generic record holder绿。ParamReturnTree新增单字段TypeDecl
  constructor Call来源Struct树及allowed_nodes校验，holder可递归释放后才取消caller临时drop。新增
  generic_record 6条；test_yx_generic24→26、crossmodule10、lifecycle152→156、driver143/1ignored。
  11个既有快照因generic early release在Ret前执行而重排Drop/Ret/死块并移除不可达Ret，人工逐条审阅后
  同步，canonical_surface另有1行类型纠正见下。单字段投影返回已补：ParamReturnTree新增
  Projection{param,field}，仅当LoadField
  index0来源为裸名匹配TypeDecl单字段record_constructors的参数时
  建立；Provenance构造/校验接受LoadField且dst在allowed_nodes。wrap(resource)产出Box(LinearHandle)
  临时值传unwrap(b)->T=(b)=>{return b.value} 修前DROP=2（整Box临时Drop+返回字段Drop），修后
  DROP=1/LIVE0；本地Box字段投影已绿。新增2 VM测试，generic_record8、test_yx_generic26→28、lifecycle
  156→158、crossmodule10保持。AOT独立回归3条在旧树即绿无需生产修复：local wrap→unwrap LinearHandle
  VM/O0/O2 stdout值7且drop:7一次；temporary同形状before/11/drop:11一次；owned String投影VM/O0/O2输出
  owned-projection且O0/O2 RC均(1,1,0)。多字段安全投影续扩：Box<T>{x:Int,v:T} 的 unwrap_v(b)->T
  =b.v，record_field_types按TypeDecl数据字段顺序建表，Projection允许任意字段index但要求其它字段
  经保守无资源判定（Int/Bool/Float/Void/Never/字面精化/纯标量元组；String/自定义Drop/泛型字段拒绝）。
  多字段record constructor Call也建Aggregate return
  tree：实参数量须等于声明数据字段且所有非provenance
  实参字段无Drop，这是wrap<T>(v)=Box(0,v)临时参数补偿成立所需。旧临时wrap(LinearHandle)->unwrap_v
  VM输出DROP=3（wrap参数临时+unwrap临时整Box+返回字段），修后DROP=1/LIVE0；local旧已绿保持。
  新增2测试，projection11/generic_record10/test_yx_generic28→30/lifecycle158→160/crossmodule10绿。
  资源同侪部分释放又扩展：GenericReturnProof带回projection_field，仅支持String同侪或“全部字段纯标量
  的显式Drop类型”作为非投影兄弟字段；cleanup在generic projection函数每个Ret前插入读取该sibling并
  精确Drop一次（String走LoadField Local→Drop，simple custom走直接typed显式Drop Call），重编jump。
  单文件立即插，多文件延后到linked reconcile避免污染固定点。红证据：Box<T>{prefix:String,v:T}临时
  unwrap_v旧String drop hd2三次(DROP3)；Prefix{Int,显式Drop} local旧prefix Drop0泄漏、temp仍3。
  修后local/temp VM均返回v的LinearHandle DROP1/LIVE0，String
  prefix/自定义Drop计数恰一次。新增2测试，
  projection11→13/generic_record10→12/test_yx_generic30→32/lifecycle160→162/crossmodule10绿。
  AOT多字段投影另被LLVM analysis旧红暴露：O0报LoadField index1越界1-field Struct，因
  generic_struct_instance_scalar按args.len假设每参数一字段，而构造已按TypeDeclBody两字段。analysis
  保存泛型字段模板形状（字段序/具体标量/String保留，类型参数槽编码marker）并据模板逐字段实例化、
  嵌套Struct参数替换，旧零长哨兵兼容；未改codegen。新3条feature llvm local/temp LinearHandle一次drop
  与owned String RC(1,1,0)全绿；相关旧16+新3共19以及全AOT20回归绿。
  复杂资源同侪续扩：单文件generator直接对读取出的sibling Local调用self.typed_drop，复用既有
  aggregate helper递归精确释放String、自定义Drop及自身含资源字段的显式Drop类型，不再仅限纯标量字段。
  Box<T>{prefix:Prefix,v:T}，Prefix{value:Int,label:String}+显式Drop local/temp VM新2测全绿：返回
  LinearHandle DROP1/LIVE0、Prefix Drop hook计数1，内部String经helper释放；projection13→15/
  generic_record12→14/test_yx_generic32→34/lifecycle162→164/cross10。多文件free linked仍保留
  String/简单自定义窄路径，复杂自定义sibling多文件未扩。AOT补3新回归：字面量String prefix local/temp
  VM/O0/O2一次drop；wrap内运行时owned String prefix local O0/O2 RC(2,2,0)（Box结构+String均释放）。
  临时aggregate AOT泄漏续修：owned String prefix temporary unwrap_v(wrap(...)) VM/Drop绿但O0/O2
  RC(2,0,2)红；main临时路径无caller Drop temp Box，callee只释放LoadLocal副本后LLVM retain原temp无人
  释放。现projection caller取消整值aggregate helper时改发shell-only Instruction::Drop{Value(temp)}
  （identity/aggregate仍Void Load），并窄化安全护栏仅其它sibling全纯标量/String/简单标量自定义Drop
  才用shell-only，避免与复杂callee prefix helper二次释放。新AOT回归owned String temp O0/O2
  RC(2,0,2)→(2,2,0)、stdout/LinearHandle Drop通过；最终AOT总回归24条绿，lifecycle164/projection15/
  generic34/cross10保持。LLVM泛型模板另最小扩：模板构造延迟到普通Struct布局固定点之后，具体
  Struct字段Prefix解析为ContainerStruct，修marker decode eager then_some的减法溢出；该布局修复在旧
  控制bin使AOT23相关绿。复杂Prefix AOT仍红并撤回临时用例：local VM hook0，temp shell destroyer+
  callee helper会double release；复杂资源sibling多文件/整Box shell与字段helper所有权合并待完整
  partial-drop设计。残余：多输出/嵌套投影、复杂资源/泛型资源sibling AOT、嵌套/条件不同来源、跨模块
  不可追踪间接值/保守拒绝泛型形参泄漏仍未覆盖；Option仍为Move
  （不做 aggregate Dup），非泛型
  `MonoType::Enum`、Struct 字段内别名 Drop 与限定模块别名的 lower 展开
  仍留后续；
- C1 TaskSafe 类型约束：`TraitTable::with_std` 注册规范 TaskSafe marker，`sema::task_safe` 提供唯一
  三态 `check_task_safe(&MonoType, &TypeEnvironment)`；checker 的 `type_param_bound_status` 对
  TaskSafe 委托该权威：Safe 放行 `Box(Int)`，Unsafe 报 E4001（`Box(LocalShared(Int))`），Unproven
  在类型体与注解约束报带位置 E4023 而非静默跳过。泛型记录模板经 `instantiate_generic_type` 实例化，
  `check_generic`/`check_sum_type` 先审声明 `type_param_bounds`（含幻影参数），Weak 目标先经环境
  展开 TypeRef 别名（Local→Unsafe、Atomic→Safe）。词法泛型作用域随检查上下文传播：裸形参先按当前
  bound 判（T: TaskSafe→Safe，T: Type 未约束→Unproven），不回退 env 同名全局类型，Wrap(T: TaskSafe)
  与注解转调不再误 E4023。函数泛型实参 bounds 在签名扫描保存，调用实例化第三遍后按已解析实参复核：
  推断/显式 id(Int) 通过，id(LocalShared) 报 E4001，未绑定/缺证实参报 E4023；外层 T: TaskSafe
  转调 id(x) 的词法 TypeVar 归一为 T 不再误 E4023，本地 lambda 遮蔽同名模块泛型不再误套旧 bounds。
  39 条 TaskSafe、24 条外层转调/遮蔽/函数别名/分支流与15条跨模块 bounds 回归含生产 checker 驱动的
  struct/tuple/enum、递归环/旧 std.weak.Weak/E4023/词法遮蔽/函数调用正负例。VarInfo 增加
  function_target 绑定元数据，经统一 resolve_function_target：Var/FieldAccess/If 同目标各臂/纯尾表达式
  Block 可传播，不同目标、lambda
  wrapper、循环保守清除；分支写日志按绑定身份与基线分段，if/match 出口
  全路径同 target 保留、否则清除。g=id、if 双臂 id、{id} 后 g(LocalShared) 报 E4001、g(Int) 通过，
  本地 lambda/遮蔽/不一致分支不误套；同模块及跨模块 qualified alias 均覆盖。续用共享
  block_definitely_terminates 保守识别 Return/Break/Continue、必终止 Block/Unsafe/If/Match 全臂；
  If/Match 合并只纳入可继续路径，终止臂上的写入经 scan_start 扫描但不泄漏其 target，修复
  if true{return}else{g=id}、对称臂与 match return 三处漏 E4001。While 条件为字面量 true 且 body 无
  可达 targeting-current-loop break 也纳入必终止，嵌套循环 break 只归内层/Lambda与Spawn不外泄；
  while true{}与嵌套内层break两例后保留g=id E4001，动态cond与while true{break}保守清None不误套，
  task_safe_generic_evidence
  24 绿。方法泛型 bounds 从 checker/signature 的 type_generic_params.constraints
  收集，MethodOverloadCandidates 增与候选同序的 type_param_bounds（append_overload_group、snapshot、
  跨单元注入校验保留），旧 add_with_params/external 空表兼容；resolve_method_overload 返回选中候选
  index及 freshen 后实际 type_args，并修复接收者偏移使 bound_vals[1..] 与真实参数对齐；
  infer_call_expr 仅在选定候选后 record_task_safe_method_call 复用同一 RecordedTaskSafeCall/三态校验。
  Holder.id(self,x) 的 LocalShared 报 E4001、Int 零诊断。跨模块用生产 orchestrator::extract_module_info
  导出并注入 ModuleRegistry::injectable_method_overloads/all_method_bindings 后，h.id 同样 E4001/Int过。
  method.rs 抽 resolve_method_binding_for_call 返回 DefPath 与 has_receiver，原 method_binding_call_key 保持；
  新 associated_function_call_key 仅在接收者属于 type_defs/generic_type_defs（非本地值遮蔽、绑定存在且首参
  非self
  receiver）识别无self关联函数。instantiation.record_associated_task_safe_call 只对带 TaskSafe
  bounds 的关联候选按无receiver偏移匹配位置/具名实参，sandbox
  fresh重命名TypeVar并unify推导实参类型，
  多候选歧义不记录；最终复用 record_task_safe_method_call 的三态校验。Temp.id(LocalShared) 同/跨模块报
  E4001、Int过，泛型调用者传未约束U报E4023，非泛型与本地同名遮蔽不误套。显式类型应用调用点优先
  走 record_explicit_method_task_safe_call，仅全部实参为类型表达式且属type-space方法/关联绑定时进入；
  按候选bounds声明序freshen原TypeVar并逐位绑定显式类型（MetaType经type_arg_of_expr还原真实类型，
  已推断的跨模块具体别名保留），跳过对raw MetaType的误观测；缺省/未绑定TypeVar留给同一校验报E4023。
  后续修复前/中/尾未出现在签名的泛型参数：不再以“签名中出现的TypeVar列表长度”截断候选，而按
  type_param_bounds自身声明槽0..len遍历，有显式实参则绑定、缺失补fresh unresolved；只有真正record
  chosen Some候选才返回handled，chosen None不再压制正常fallback。覆盖(A:Type,B:TaskSafe)中A未出现
  的显式(Int,SharedAlias)方法与关联调用均E4001、Safe(Int,Int)零诊断、缺B位/仅给未约束A而B缺位E4023；
  连同原26用例，task_safe_method_bounds 26→33、evidence24/task_safe39/boundary27/cross15绿。复审后
  再修幽灵泛型与普通Type值实参歧义：Holder.log<T:TaskSafe>(self, ty: Type) 的 h.log(Int) 是给
  ty传运行时Type值而非显式泛型应用，旧识别误绑T=Int并压制正常记录漏报。现在仅当调用处于curried外层
  被调方的位置（f(Int)(...)的inner Call）才允许显式记录；普通方法调用返回false。另method.rs新增
  unresolved_value_method_key，instantiation对值接收者命中方法组、首参非receiver的幽灵形状在单候选
  arity匹配时按空type_args复用同一RecordedTaskSafeCall校验，Holder.log(Int)现报E4023；
  task_safe_method_bounds 33→34绿，显式Temp.id(Int)(7)/m.keep(Int,SharedAlias)(shared)保持绿。
  泛型函数值返回也接通合法无注解语法：get_id = () => id 的 g=get_id();g(LocalShared) 旧漏E4001，
  现VarInfo新增per-binding return_function_target，resolve_return_function_target支持单尾/单return
  lambda、别名链、同目标if，resolve_call_result_function_target对直接getter Call透传目标；外层
  get_id()(args)复用既有TaskSafe
  bounds校验。7条新回归覆盖直接/块显式return/内联/alias链/E4001与Int过/
  非泛型不误套/动态参数不推广。复审再修条件提前返回：ReturnTargetFlow纳入if/else-if条件Expr与block
  控制流，条件必然return时不计不可达分支，可能早返时条件出口与分支出口并集；条件早返id而分支any_id
  现E4001、镜像早返any_id无E4023。复审又发现混合可能出口若返回None会漏：common_exit_target现对
  含任一带TaskSafe bound的混合出口保守传播该bounded target，3条动态flag回归确认flag=true内联拒E4001/
  E4023、flag=false仍保守、纯unbound过；evidence36→46（含3混合+4 mutable正例+3负例/alias）。
  mutable目标改由(函数值目标,返回目标)统一日志跟踪：分支merge/重赋值若所有路径同target保留(含getter
  返回目标重赋值、两臂同为同一target及alias链)，遇other/plain/未知或mixed清空，4个红转绿probe与3负例确认。
  复审再修两项P1：if不同normal出口将value置None绕过common_exit保守；ReturnTargetFlow新增
  alternative_values保留所有可能正常出口，含任一bounded出口即保守传播目标，动态flag true/false、
  字面true/false混合均拒LocalShared，纯unbound字面控制过，5条evidence。lambda缓存目标跨可变全局失效：
  mut
  getter初始other后改id，f=()=>getter()旧缓存other漏检；VarInfo新增return_target_dependencies扫描
  lambda读取并在赋值路径登记，调用时合并缓存与依赖当前目标，任一TaskSafe bounded保守传播；改id/other
  两向与局部mut对照绿，暴露的临时DBG已清理。复审续证一层依赖不传递：mut getter other后改id，
  f=()=>getter(); g=()=>f(); main调g()(LocalShared)旧g缓存other漏检（一层f已拒）。dependency扫描
  记录Var source自身及已有依赖，resolve改为递归collect_binding_target_candidates+HST visited沿边
  合并每节点缓存与当前目标，有界TaskSafe候选优先，环/重复终止；一层/两层/三层wrapper、两层alias链、
  id→unbound反向残留与全unbound都按保守/不误套实测，新增6条evidence，task_safe_generic_evidence
  54→60、cross32/task39/boundary27绿。数组元素目标又接通：VarInfo新增element_function_targets
  Vec<Option<String>>，静态List字面量逐元素resolve_function_target入快照，Var别名拷贝既有元素目标，
  四条赋值路径写入；Expr::Index静态非负Int选择对应元素，动态索引存在任一TaskSafe bounded时保守传播
  否则取首个已知，纯unbound仍None。旧红arr=[id];g=arr[0];g(LocalShared)漏E4001、arr=[id,any_id];
  idx=1动态g漏检；修后均E4001/E4023保守拒，arr=[any_id]无TaskSafe过。新增3测试，evidence60→63、
  cross32/method34/task39/boundary27绿。残余：嵌套lambda工厂make=()=>()=>id、结构体callable字段、
  可变/分支合流数组跨分支及动态参数/运行时计算依赖尚未追踪。
  跨模块不可变getter接通：ModuleInfo新增中性ReturnedFunctionTarget{target全路径,bounds}，
  orchestrator复用同一共享ReturnTargetResolver(删除旧单尾/单return复制逻辑)，仅为静态同target生成
  canonical
  DefPath（无裸名回退）；证据载体为共享ReturnTargetEvidence{target,conservative}，静态同target导出
  普通证据，混合出口若可能含TaskSafe bounded则导出conservative=true+bounds绝不静默丢约束，纯unbound
  仍无TaskSafe。ReturnedFunctionTarget新增conservative字段，imports登记bounds后调用走既有校验保守拒；
  直接/重命名/模块别名/限定导入及本地Var/FieldAccess/别名链透传。原/新跨模块回归含lib.get_id/
  alias_get/use lib as l/重命名maker/本地alias/条件同target/早退→LocalShared E4001、Int过、plain/any
  不误套；mixed导出旧两测按保守拒更新，新4动态mixed正反（true/false
  LocalShared拒、全unbound过、mixed
  Int满足TaskSafe过）；task_safe_cross_module28→32、evidence46→54、method34/task39/boundary27绿。
  导出未注解getter类型可能仍Fn→TypeVar，call/mod仅在绑定已证target且func_ty非Fn时补复用
  RecordedTaskSafeCall。残余：带rank-2注解返回仍受既有E1010/E4023限制；经参数返回/无法追踪动态依赖或
  混合目标/跨模块返回跨模块函数/更深inline链保守不传播。
  泛型函数值重赋值经目标声明的 α 等价判定只把两侧声明参数 TypeVar 换共同 fresh 变量，普通类型不匹配
  仍 E1002，因此 mut g=any_id; g=id 可用且随后保留 TaskSafe bounds。Export 新增与 type_params 对齐的
  type_param_bounds（普通/
  无约束兼容 None/空表），orchestrator/std yx_sources 填充，registry 保留；imports 按实际本地
  binding_name（含 use lib.{id as
  h} 重命名）与限定 full_path 登记来源函数 bounds，模块别名导入不再把
  成员裸名写入全局表，修复本地无约束同名 id 误套 E4001。任务边界将同一 check_task_safe 接到真实
  Expr::Spawn 与 SpawnFor：ScopeManager 按绑定身份
  记录 reference/write 事件，边界仅收集任务体真实引用的外部捕获（处理局部自建、遮蔽、嵌套、SpawnFor
  iterable/循环变量）；按声明种类排除真正模块函数而纳入顶层 lambda/闭包值；任意嵌套字段/下标赋值推断
  并记录根绑定写；Spawn/SpawnFor 结果同样交给 check_task_safe，并在全部约束求解后解析记录类型避免
  中间 TypeVar 假拒。Unsafe 报带位置 E4001（含捕获名/类型/递归路径），Unproven 报 E4023；27 条边界
  回归覆盖 LocalShared/local
  Weak/嵌套 Tuple/Struct/List、全局闭包、嵌套写入、同绑定嵌套去重、结果侧、
  AtomicShared(Int) 正例与任务局部不误报。TaskSafe 对未被用户声明遮蔽的原生 Vec/List/Dict/Set/Range/
  Arc/Array 容器按载荷递归证明，Rc 不列入跨任务安全（只读仍独立保守）；修复既有并发语料捕获
  Vec/Dict/Arc 的假拒。SpawnFor 元素类型补齐 Vec/Array/Set，一处既有快照从未知 TypeRef(?) 修正为
  Int(64) 已人工审阅并同步基线。残余：参数传递/返回值及解构赋值会保守丢失目标，不继续套 bounds；
  部分显式缺位只验证TaskSafe诊断且中/前部缺失泛型若未提供逐参数ordinal元数据，按候选原TypeVar索引
  可能保守错位为Unproven，构造器/具名组合未单测；receiverless关联仅接入TaskSafe观测校验，不改变既有
  overload_resolutions IR命名或arity语义，完整无self重载/IR支持另议；限定显式类型名未覆盖；尚不存在
  库式 TaskScope/Future 边界，D1 生产任务隔离/同步契约、Fn 捕获环境事实与用户库公开实现仍缺，C1
  TaskSafe 完整收口未完成；
- C1 内部 `SpawnError` 创建 ABI：`backends::runtime` 定义独立封闭 `SpawnError`，
  `LocalRuntime::spawn`/`Runtime::spawn`/`spawn_coop`/`SpawnHandle::spawn`
  返回该错误；**缺失**依赖与
  Embedded 不支持的 deps/resources/cooperative 在分配 ID、写 outcome、改统计前拒绝，不留幽灵任务，
  嵌套提交失败回传父任务并继续驱动。13 条测试守护：Embedded deps/resources 的旧行为
  `Ok(TaskId)`+failed_count/ID 消耗转 Err(SpawnError)，Local 缺失依赖旧 RuntimeError 已独立类型化，
  `spawn_coop`/嵌套/关闭通道分别核对错误映射；Standard Runtime::spawn/spawn_coop 缺失依赖直接测试
  错误变体/零统计/不耗 ID/后续合法任务，Embedded 任务体失败仍为 Ok(id)+TaskOutcome::Err，嵌套失败
  后子任务 ID 连续且统计无幽灵；任务体 TaskFailure 保真、业务 Result.err 仍为 Ok 载荷。VM
  schedule_task
  创建错误也已类型化：ExecutorError新增内部 Spawn(SpawnError,
  Option<Vec<StackFrame>>)，schedule_task
  直接携带独立SpawnError与capture_stack不再字符串化；stack_trace/with_stack/Display保栈，诊断层显式
  arm继续映射既有E6007/原消息且只渲染一次栈。真实VM Standard Spawn捕获伪造Pending TaskId(99)旧得
  ExecutorError::Runtime("Dependency not found...")红，修后typed
  DependencyNotFound且total_spawned=0。第二处VM字符串化也修：伪造AsyncState::Pending(TaskId(999))
  执行BinaryOp Add强制等待，旧drive_dag_until把typed RuntimeError::DeadlockOrCycle字符串成Runtime
  ("No ready tasks but target is not finished...")；RuntimeError加Clone/PartialEq/Eq，ExecutorError
  新增内部Scheduler(RuntimeError,Option<Vec<StackFrame>>)，drive_dag_until匹配RuntimeFacadeError::Engine
  保留typed错误/任务ID，with_stack/Display/diagnostic同走E6007原消息与单次栈。TaskOutcome::Cancelled
  也类型化：ExecutorError新增内部Cancelled{task_id,reason:TaskCancelReason,message,stack}，复用既有
  TaskId/取消原因；message保留format_cancel_reason正文（依赖cause摘要来自运行时现场不可只由reason重建），
  force_value_in_place不再拼Runtime(format_cancel_reason)。红：显式cancel旧Runtime("Task TaskId(0)
  cancelled")、依赖失败旧Runtime("...cancelled: dependency failed; causes:...")；修后保Explicit/
  DependencyFailed{primary,others}/taskid/正文/main栈，with_stack/Display/diagnostic仍E6007单栈。新增
  3测试（显式/依赖失败/with_stack渲染），spawn_error_vm5→8。残余：字节码暂无cancel/close指令，测试用
  runtime API预置取消态再VM强制读取；嵌套依赖完整结构化错误链仅保留在message文本，若D1需程序化cause
  链另设计。运行时用户任务panic均已隔离：
  Standard worker与Embedded/spawn_coop任务体统一包catch_unwind(AssertUnwindSafe)，panic转
  TaskOutcome::Err(TaskFailure::message("task worker panicked: ..."))不伪造Ok/不吞业务Err；
  panic_payload_text仅读&'static str/String否则generic未知文案。Standard经Completed通道回主线程，
  in_flight递减并唤醒await/drive；Embedded保持Ok(TaskId)并落TaskOutcome::Err、stats total_spawned1/
  failed1/pending0，失败后下一任务TaskId1正常Ok(78)；spawn_coop poll panic经graph.complete写终态、
  清除失效协作任务并唤醒，失败后下一任务TaskId1正常Ok(79)。旧红三条实拿：worker panic造成await永久
  阻塞由3s recv_timeout证；Embedded panic从Runtime::spawn外泄；spawn_coop panic从await_task外泄。
  修后worker_panic3条、runtime47→49、spawn_error_vm8/task_error_fidelity3/spawn_concurrent1/
  diagnostic25绿。残余：仅包运行时用户任务体，Runtime::new/调度器内部/通道操作等宿主panic仍传播；
  panic=abort不可捕获；非Engine facade错、TaskFailure/无outcome与AsyncState::Error诊断仍保留
  文本；worker循环自身通道不变量异常未覆盖。正式 YX 可见 std.* 模块/形状/诊断码仍由D1裁决；当前VM
  可达创建失败主要是DependencyNotFound，其余SpawnError变体由facade/嵌套路径测试；生产任务隔离接线、
  完整TaskScope/Future与其余spawn批量失败路径仍归D1；
- C1 跨后端边界证据（部分）：AOT/O0/O2 对普通 direct Call（Int 加法与 owned String 返回）与 VM 输出/
  分配回收一致；std.ownership.LocalShared/AtomicShared 构造与 spawn 在 VM 可执行、AOT 在 O0/O2 均带
  源码位置拒绝且不产生产物。用户 Drop 普通 Call 的临时值与具名局部绑定已在 O0/O2 与 VM 输出一致
  （新增2条红绿回归）：LLVM 分析与发射对 dst 和唯一实参为同一 Local 的原地 Void typed-drop 调用跳过
  返回值写回，修复具名绑定 slot 类型 Struct→Void 拒绝；含资源字段/条件 Drop/守卫 helper 未全面覆盖。
  尾语句显式 return 的 lower 死后继 Ret 缺陷已修：方法/函数/lambda/curry 四个收尾点共用 finish_tail_value，
  显式 return 不再补发未赋值 Ret Some(result_reg)，仅保留释放计划并在需要时以 Ret(None) 关闭死块；
  新增尾 return、用户 Drop 尾 return、lambda 显式 return
  3 条 AOT 红绿回归，另外3条返回所有权VM/O0/O2
  一致回归及既有控制流正例通过。56个IR快照仅移除重复死 Ret、将释放后的占位改为无返回值或减少死局部槽，
  人工审阅后同步。while 值尾共享 tail_stmt_writes_value：尾 Return/Break/Continue 不写值，loops 不再为
  其分配/读取未赋值 body_value 或发死 Move；既有 break_continue
  AOT 红转绿，16条循环/汇合/尾返回/用户
  Drop定向VM/O0/O2通过，无快照漂移。资源字段/条件/循环用户 Drop 证据扩面（4条新AOT）：Ticket含
  owned String字段 Drop输出且 O0/O2 原生 YX_RC_TRACE alloc=1/free=1/live=0；flag true/false 的条件
  Move路径在分支/join分别正确Drop；while每轮新建Box(i)逐轮Drop；while值绑定+守卫helper的LLVM分析
  新增 preinit_local_hints，从唯一具体非Void Load/Move/Store来源预置match槽类型，修复首真实写入前
  守卫Drop读槽报 local slot has no established type，VM/O0/O2输出drop1/after2/drop2；新4+局部Drop
  定向5绿，既有16绿。丢弃临时 Ticket（String字段用户Drop）泄漏已修：typed_drop_with_kind 区分
  ExplicitUser/AggregateHelper/Generic，lower_value_drops 仅对显式用户Drop的owned SSA临时值在
  Call(Void fresh dst) 后紧跟通用 Drop(Value) 补R4复合句柄；聚合helper已递归结算不得再追加，否则VM
  二次释放/hang，原生Drop不重复。展开新增指令后重算SSA指令下标并用old_to_new映射重编绝对
  Jmp/JmpIf/JmpIfNot目标，防分支错跳漏Drop/死循环；return别名补偿对Call+尾部通用Drop成对中和
  （移除尾Drop并重编跳转，不新增未分配value_slots的SSA），generic消费补偿跳过已前置typed用户Drop
  的占位。新Ticket红例旧O0/O2 RC alloc=1/free=0/live=1，修后与具名同alloc=1/free=1/live=0；完整
  lifecycle 146串行绿（11.62s）、隔离for/if/match/while discarded tuple及generic dup/drop不再hang。
  嵌套自定义Drop字段也接通：aggregate_drop_helper新增可选explicit_drop前置，同一helper先调用显式
  用户Drop（返回写独立Void临时槽，保留Local0字段供后续读取），再按owned字段递归typed_drop；
  typed_drop_with_kind对显式Drop且需递归字段走该helper并保留ExplicitUser的SSA临时R4通用Drop，
  无字段/无显式/和类型保持原分支。新AOT Outer{Inner(Drop),String,Drop(Outer)}修前VM仅outer-drop，
  修后VM/O0/O2一致输出main/outer-drop/tag/inner-drop/9，owned String RC均(1,1,0)；最终AOT定向9绿。
  按值Move形参释放也接通：build_release_plan先将Move形参typed_drops登记入计划，但原先统一从drops
  消费列表剔除param_names导致lower遍历不到；现仅保留「param_names且typed_drops含同名条目」进drops，
  借用/只读/无Drop契约仍剔除。新增ownership计划单测、block-body/fallthrough与lambda
  VM回归（ownership
  69、lifecycle148）；修复初版给Drop/Dup钩子自身self排Drop造成递归的回归：新增is_lifecycle_hook_function
  从env.trait_table实现枚举Drop/Dup methods.target匹配当前函数名，钩子参数不进入drops消费列表（typed
  元数据不删），普通take仍释放一次；最终nested/ticket AOT9绿30.07s无hang。同名非标量形参跨函数
  串型也已修：query标量继续#609 symbol声明优先，非标量不再一律覆盖sema，仅当当前帧声明与sema类型
  都可解析为不同的已注册普通struct/和类型身份（TypeRef/Struct/Enum）时用当前帧纠正。之后扩展到
  已注册Generic应用且全部实参为确定值类型（标量/Void/Never/String/已注册名义/递归确定Generic）；
  裸泛型参数/TypeVar/Ref/refinement/未注册或未知实参仍以sema为准，sema缺失/未收敛保留#600回退。
  canonical_surface旧快照sum_x参数p:Point的v1确被main同名局部p:Pair(Int)串成Generic Pair；扩展后
  实测仅1/247漂移，人工审阅更新该1行v1 Pair→TypeRef("Point")，其余246零diff。后续同Generic头的不同
  确定实参实例化也判冲突：constrained_type_params旧snapshot的sum_vecs(p:Pair(Vec3))6处值被main同名
  Pair(Int)串型，generic_record_pattern旧snapshot的unbox_nested(p:Box(Box(Int)))1处值被Box(Int)串型；
  窄修时2/247漂移，逐处审阅更新为Pair(Vec3)/Box(Box(Int))，其余245零diff，中间二进制stable247/247。
  最终整合全树另发现try_methods.snap一处Drop顺序%3,%1,%0→%1,%3,%0（Drop集合与数量不变，重复新进程
  仍稳定），审阅同步；最终全树3/247差分为上述真实类型纠正加顺序重排，snapshot stable247/247绿。
  含TypeVar的Pair(T)旧值也曾误Pair(Int)（constrained_type_params v3/v4）；后续为AstToIrGenerator
  保存current_generic_params，经NestedBodyGuard
  enter/enter_decl保存恢复并沿函数/method/curry/lambda/
  anon继承词法作用域，入口note_current_generic_params记录本函数own参数。query允许TypeRef Generic实参
  仅在名字命中当前函数own generic_params且sema实参全确定时判冲突；未命中未注册名/外部TypeVar/Ref/
  精化仍以sema为准。v3/v4由Pair(Int)纠正为Generic{name:"Pair",args:[TypeRef("T")]}，实测仅
  constrained_type_params.snap两行漂移（本轮1/247，其余246零diff），snapshot stable247/247绿。
  两个Drop钩子都用合法参数名
  self的Outer/Inner夹具修前O0报ValueId type Outer disagrees with
  Inner，修后VM/O0/O2输出与RC正确；上一轮AOT定向11绿（ordinary direct Call+10条用户Drop，50.14s）、
  VM lifecycle152串行13.46s。泛型record释放补AOT证据3条：generic wrap Box(LinearHandle) VM/O0/O2输出
  main/drop/7且一次Drop；generic wrap Box(owned String) O0/O2 RC均alloc1/free1/live0；普通BoxLocal
  局部LinearHandle一次Drop；最终合跑14条AOT定向全绿（30.59s）。首次AOT红因LLVM
  generic_struct_instance_scalar/constructor call的
  ContainerScalar拒绝已具体化的Struct(LinearHandle)/Struct(Inner)嵌套layout；analysis对已知嵌套Struct
  复用intern_struct_field_layout解析为ContainerScalar::Struct，targeted全绿。跨模块泛型消费
  聚合helper也接通：linked replacement对每条候选调用临时AstToIrGenerator.typed_drop，复用per-unit
  显式Drop/aggregate helper降级，优先聚合helper，将生成nested_functions按签名名去重并入merged，
  driver缓存TypeLevelNamespace和交叉AST类型表；库本地Payload{String,LinearHandle}与嵌套Outer的
  crossmodule generic consume/discard修前漏counter/字段释放现精确一次，显式Drop聚合钩子+字段控制
  hook1/field1；幂等且只替换原Drop占位，test_yx_crossmodule6→10、test_yx_generic24、lifecycle152、
  driver143/1ignored、ownership69绿。共享句柄/任务支持集仍待裁决，拒绝负例不等于完整支持正例；
  含TypeVar/未注册/refinement/借用或未知实参的泛型形参仍以sema结果为准，未纳入跨函数纠正范围；
- 来源/访问路径证明：layers/borrow_provenance.rs 共享 ReturnFlow 处理 Expr::If/StmtKind::If、Expr::Match、
  Return与裸尾表达式，对同模块顶层lambda自由函数/直接Ref声明返回收集所有可执行返回出口的
  (Param,AccessPath)来源（不存BrandId）。FunctionBorrowSummary::SharedParams保存有限多来源Vec，按
  param_index+param_name+path稳定排序去重；If/Match多owner或同owner多path均保留，任一未知/不支持/
  may_continue/映射失败整条Unproven不丢未知。静态Bool条件/ scrutinee可确定死分支不贡献来源；短路
  And/Or按static_bool仅跳过确定死RHS，动态/活RHS并入。Match死guard/可反驳guard/wildcard恒退guard
  区分已修：静态false guard整臂跳过；非wildcard恒退出不截断后续/尾语句；只有覆盖全部剩余值的
  wildcard恒退出且此前无可正常完成arm才置全局不继续，否则仍break后续死arm但保留尾语句继续分析。
  动态guard继续并入，绑定模式/复杂控制流保守unknown。异源混合返回不再简单判disagree，而按多来源处理。
  BorrowOrigin携带param_name，ownership按名匹配named_args/位置统一，乱序正确/重复歧义E4023；
  引用变量实参经ref_bindings/持久读令牌还原实际底层owner+path，未知引用形参E4023。
- ownership调用点绑定多来源：每个callee origin按同一select_borrow_actual_argument映射实际实参并拼
  返回AccessPath，全部映射成功后才为每个最终(owner,path)创建持久returned_borrow读令牌（失败不建
  部分token）；结果及复制别名共用令牌组并登记全部消费者。live期间Move任一可能owner或写任一重叠
  路径均E2018（例如条件返回p.x/q.x时Move pa或pb均拒），无关owner/无关字段允许；最后使用后反向BFS
  NLL令整组令牌过期，两owner随后Move均允许。同模块摘要固定点最多候选数+1轮，支持逆序定义/多级链/
  交换/具名/多来源转发逐origin换实参，已证明摘要内转发跳过本帧具体owner防符号误E2018；递归/互递归/
  动态高阶callee/非直接Var/多候选/被调Unproven保守Unproven。旧符号期望E4023的多来源回归已按更强
  E2018语义更新（非删除/放宽），未知来源仍E4023。
- 跨模块摘要通过中性DAG-safe
  module::borrow_summary唯一模型（AccessPath/BorrowOrigin/FunctionBorrowSummary），
  borrow_provenance re-export供ownership复用避免L2→L3；Export新增borrow_summary
  Option，orchestrator/
  std生成/registry/既有构造点同步。summarize_module_borrows固定点供extract_module_info嵌入库与
  ownership共用；无法闭合候选导出Some(Unproven)，非借出None。ImportFace按显式短名/inline别名/
  模块命名空间/限定prefix.export登记，重复同写名Unproven不last-wins，缺失但导出直接返Ref保守。
  ownership先本地后导入，导入SharedParams逐来源映射真实owner/path；Unproven/LocalEscape在调用span
  报E4023，本地面声明不重复。真实两文件17条原始跨模块回归保持绿，新增多来源导出后Move pa/pb均
  E2018/Move无关pc过；既有跨模块单来源/alias/qualified/named/ref alias/forward/递归Unproven继续。
- 多来源单测77→97（新增20：If/Match多owner/多path、静态死分支、多来源转发、跨模块多来源、复制
  别名live/NLL、保护前arm完成后wildcard guard+尾返P1等），layers189→209；同模块用户方法receiver
  也接通：共享固定点收集Type.method（FieldAccess(Var Type,method) lambda），方法self为第0形参，
  返回&self.x闭合BorrowOrigin；ownership以解析receiver类型查env.get_method_binding得到规范键，
  MethodReceiverInfo携带receiver/显式实参ownership与摘要，不按调用变量名猜；实例调用将隐式receiver
  作为虚拟self实参，静态&T/&mut T别名剥引用后仍映射真实owner/path，继续用原SharedParams多token/
  复制别名/NLL。真实语法Owned.get:(self:&Owned)->&Int=(self)=>&self.x 的 pb.get()：live Move pb/
  写pb.x(E2018定位)/多来源self+other/同owner多path/静态引用别名/view别名均正确，兄弟字段/无关owner/
  NLL后允许；递归方法调用点保守E4023，缺失已知返回Ref方法摘要也E4023。新增14方法回归，provenance
  97→111/layers209→223/clippy lib绿；显式Owned.get(&pb)由既有typechecker按实例self+零显式参数报
  E1010，新增测试固定该契约未绕过。复审再修P1/P2：方法receiver纳入MonoType::Generic身份（Box(T)），
  泛型方法返回&self.x不再漏E2018；查询优先canonical DefPath.method再回退写名；无receiver形参的不支持
  shape用params.first()? guard，不再params[0]越界panic且不伪造诊断。跨模块方法摘要已接通并沿用唯一
  FunctionBorrowSummary模型：ModuleInfo.method_borrow_summaries由共享固定点按DefPath.method(module,
  Type,method)导出，ImportFace仅在显式导入Type(inline
  alias同样)或namespace可见时登记其规范投影，重复
  同键幂等/冲突降Unproven不last-wins；ownership按receiver Nominal.module+type+method
  canonical键查本地/
  导入摘要，缺摘要但签名返回Ref仍E4023。新增13跨模块方法回归：lib单来源live
  Move/写pb.x定位E2018、兄弟/
  无关/NLL过；多来源self/self.y/self+other多token；递归Unproven E4023；Type内联alias
  Alias.get映射真实
  pb；plain namespace
  lib.make_method_owned推断实例后pb.get；alpha/beta同名MethodOwned.get分别返回.x/.y
  由模块键隔离，各自写行E2018且无E4023。加P1/P2共15新回归，provenance111→126/layers223→238绿
  （lead统一修复杂类型别名后全clippy通过）。跨模块泛型方法Box(T).borrow_x又补5条真实两文件黑盒，在不
  改生产代码的既有canonical DefPath/Generic receiver路径上首跑即绿：live Move pb E2018、写pb.x定位、
  兄弟pb.v写过、NLL后Move过、无关pa过；provenance126→131/layers238→243。嵌入std yx_sources只读调查：
  5个文件内17个Type.method（Result9/Option8）均返回Bool/T/E/Void等值，无Ref返回，list/json/test无
  Type.method，所有-> &/=> &/return &计数0；因此无可安全填method_borrow_summaries的候选，未强填避免
  误把值返回当借出。同模块本地闭包/函数值callee也接通窄切片：ownership加函数级词法
  local_function_bindings（块/arm
  push-pop，lambda参数隔离Unresolved，reset/基座清空），新声明且非mut
  的纯形参lambda若推断返回Ref，复用summarize_shared_return及模块/外层局部ambient得到既有
  SharedParams；不可变别名f=get只复制实际源已解析摘要，mut/重赋值立即降Unresolved且遮蔽外层同名，
  调用优先本地绑定，动态/捕获不静默。旧7测试中5个负例实得[]漏E2018（direct/path/alias/multi两向），
  修后11条全绿；覆盖live Move/写路径E2018、NLL/无关正例、别名、多来源两owner；另4保守边界动态形参
  高阶、mut重赋值、工厂返回闭包、捕获环境取得合法f(p)后E4023不误套。provenance131→142/layers243→254、
  clippy lib无警告；只改ownership.rs未复制摘要模型。复审再修P1解构遮蔽：DestructureAssign每个新绑定
  登记当前scope Unresolved并遮顶层/导入；记录绑定前失效既有名旧摘要；简单tuple RHS元素为直接typed
  lambda且返回Ref时按同位name复用唯一summarize_shared_return写Summary。旧模块get借b.x，而局部
  (get,unused)=((typed a,b)=>&a.x,0)误复用模块摘要：Move pa漏E2018、Move pb误E2018；修后3定向绿
  （Move pa真E2018/Move pb安全/普通非callable tuple无provenance噪声）。容器/字段函数值先改
  保守拒绝：Holder.f及Vec/Array/List的fs[0]/fs[i]旧实际均[]，识别stored callable字段或元素返回Ref
  但身份未证时调用点E4023，4条真红转绿（Holder.f live/路径写控制、静态/动态索引），
  provenance142→149/layers254→261。安全静态容器再精确：既有local_function_bindings扩
  StructFields/Sequence，仅is_new且非mut直接Holder(get)字面量按声明字段映射可借出字段到已知
  Summary、直接[get]字面量逐元素解析Summary；h.f(&pb)或非负Int静态fs[0](&pb)解析Summary后交给既有
  bind_call_returned_borrow/SharedParams，无第二模型不按名猜；mut容器/字段元素重赋/容器Move/
  Unknown/动态负索引仍保守E4023。HEAD旧精确断言3红实为调用点E4023非E2018；修后Holder字段与静态数组
  live Move/写pb.x定位E2018，NLL/兄弟/无关/Pick多来源正确；mut/重赋/移动/动态负例不误E2018。
  P2 Dict/Map/HashMap索引stored callable曾静默，现sequence_element_type取第二value类型返回Ref
  callable
  保守E4023（纯值/非Ref函数负控不误）；尚无Dict精确key映射。合计+12验证，provenance149→161/
  layers261→273/clippy lib绿。残余精确只限直接不可变单变量字面量与非负静态索引，不覆盖嵌套字段链/
  容器别名拷贝/Dict精确key；捕获环境借用仍未建模生命周期，条件选择闭包等未证稳定身份保守E4023。残余：method_borrow_summaries仅用户模块orchestrator填充，
  嵌入std/native无摘要Ref方法调用保守E4023；跨模块泛型仅证单来源borrow_x，多来源/泛型别名未承诺；
  完全无法解析receiver的动态方法分发/复杂链式/接口/泛型TypeVar仍可能走旧未知路径；高阶闭包返回/
  循环调用链/复杂模式与guard别名/聚合/多来源非直接参数字段路径/&mut/非直接来源仍保守或未析取；局部
  use/重复导入冲突/缺摘要外部Ref callee有fallback但未专门黑盒覆盖；整体来源证明仍未完整；
- 完整来源/访问路径证明、D1 生产 TaskSafe 隔离/同步与用户库实现、参数传递/解构返回值/不可追踪可变或
  混合目标/rank-2注解返回与多候选歧义泛型方法 bounds、正式 SpawnError 语言面、共享句柄/任务与
  更广用户 Drop 形态的 AOT 支持集及外部/未注册TypeVar、refinement、借用形参的同名跨函数类型边界仍是 C1 完成前
  未收口项；VM schedule_task/drive_dag_until内部已携带typed
  SpawnError/ExecutorError::Scheduler(RuntimeError)/Cancelled(TaskCancelReason+TaskId+message)，
  但正式YX模块/形状/诊断码、取消/关闭生产指令与任务隔离仍归D1；
  泛型消费补偿仅覆盖可安全证明的安全形态，返回补偿非完整泛型体所有权重跑；
- C1B 已交付 `std.ownership.LocalShared` 的真正非原子 Rc/Weak 底座及任务值隔离，并通过独立复审；root
  live
  Weak 没有图内强所有者、构造期强 Arc 回边继续显式拒绝，Heap 为逐节点快照，生产任务接线仍由 D1 完成；其 TypeVar 快照与测试普查随集成统一再生；
- C1C 的 AtomicShared/Atomic Weak
  VM 原生底座已交付并通过独立复审；C1 范围内承接最小任务原语 ABI 与共享底座的跨后端消费边界接合，同步可变载荷、root
  live Weak 没有图内强所有者、构造期强 Arc 回边继续显式拒绝；
- B0 独占旧调用族的返回接管与死结果释放，C1 只增加参数消费和新类型调用事实，避免同一函数形成两套结果释放；
- C1 完成需要通用类型契约、`Call`/`CallDyn`
  的 Dup/Drop 降级、来源与访问路径证明、`LocalShared`/`AtomicShared`/`Weak`
  普通库类型接入、`TaskSafe`
  类型约束、失败关闭、最小 ABI 与跨后端边界证据全部到位；首个测试句柄通过只代表切片完成；
- C1 的“任务 ABI”范围是任务边界值的能力与隔离契约，以及任务创建、等待、结果和错误传递原语的 ABI 形状与正负例。完整
  `TaskScope`/`Future` 库协议、`spawn` 糖与生产任务接线归 D1；
- C1 的“跨后端证据”范围是通用类型契约驱动的普通 `Call` 与用户 `Drop`
  调用、以及共享句柄底座在声明支持集内的 VM 与 AOT 消费边界，支持形态通过且未支持形态带位置拒绝。完整 Shared/Weak 源级纵向切片的 AOT 最终 destroy 判据归 C2，原生结构化任务支持归 F2。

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
- 复制、释放和析构次数不匹配。

VM 的 Drop 空操作不能作为回收证据。至少一条判据必须穿透 AOT 的分配、释放和最终销毁。

## 9. D1：结构化任务与捕获证明

### 保留的语法职责

- `spawn {}` 覆盖结构化作用域，并按直接子表达式源码顺序组合子表达式结果；
- `spawn for` 表达并行迭代，按迭代输入顺序收集结果；
- `spawn while` 在父作用域顺序求值条件，并按迭代顺序结算结果（含零轮）；
- `spawn if` 在父作用域求值条件，提交选中分支并产生该分支结果；
- `spawn expr`（含 `spawn call(x)`）提交单个表达式任务并产生表达式结果；
- 语法糖生成显式任务环境，作用域关闭时执行 join，常用等待与结果样板可以由糖消除。

普通 Lambda 继续禁止隐式捕获。spawn 糖与库任务 API 必须共用同一份环境和任务能力证明。上述形态的精确定义由 RFC-024
§1.1 与修订后 RFC-032 承担，本节规定 D1 的验收覆盖形状；各形状的非 Void 结果与部分失败用例均为必选项。

### 捕获矩阵

| 形态           | 验收要求                                           |
| -------------- | -------------------------------------------------- |
| Move 值        | 所有权移入任务，源路径随后不可读                   |
| 库共享值       | 类型具备所需 Dup 与跨任务能力；每个持有者分别 Drop |
| 只读作用域借用 | 不超过任务作用域，父任务恢复写入前已经结束         |
| 可变作用域借用 | 访问路径不重叠；证明能力未落地前保持拒绝           |
| 任务结果       | 就绪、读取、错误和逃逸由结果类型表达               |
| 不可证明形态   | 带位置拒绝，不自动改共享类型或串行                 |

普通 Struct/List/Dict 不得经 spawn 形成语言核心的隐式共享写回。需要共享写回时，必须使用具有公开契约的库类型。

### join 与错误

- 关闭任务作用域前必须等待全部子任务；
- 错误优先级按 RFC-024「错误传播」执行：close 等待全部已提交任务后按提交序传播首个错误，或组合全部成功结果；
- 失败、提前 `return` 与 `?`
  路径同样完成剩余任务的 join，并结算其余结果、Future、捕获环境 Drop 与父路径能力恢复；
- 嵌套作用域继承捕获事实，不建立彼此不可见的独立资源盲区。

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

迁移 `spawn_ref`
时必须让任务实际捕获共享值。只构造共享值而不捕获不构成新路径证据。`compare_concurrency` 需要把
`assert(true)` 强化为结果值断言。E1 对账 `Obligation::ALL`
从 17 项变为 16 项，LSP 关键字从 17 项变为 16 项，补全总数从 24 项变为 23 项。

### 再删除

- `KwRef` 与 `Expr::Ref`；
- ref 的 parser、formatter、语义遍历和补全分支；
- `ref_vars`、`escaped_refs`、`spawn_ref_graph` 及对应跨阶段义务；
- `RcNew`、`ArcNew`、`ArcClone`、`ArcDrop` 的 IR 与执行通道；
- 不再具有生产者的 Weak 专用字节码路径。

`Type::Ref`、`MonoType::Ref`、`PtrFromRef` 和普通借用/Release 保留。

旧 RC 指令已有真实生产者。E2 回收 `RcNew`、`ArcNew`、`ArcClone`、`ArcDrop`、`WeakNew`、`WeakUpgrade`
六个 opcode，`check-boundary.py` 库存从 79 项变为 73 项，`.42` 的 `file::VERSION`
从 5 升为 6。同步删除 `EXPECTED_UNENCODED`
中两个 Weak 条目，版本测试由 4/5 更新为 5/6，读取端对旧版本给出重新构建诊断；不得静默解释旧 opcode。这里的 79→73 与 VERSION
6 是 E2 完成后的阶段对账值；F1 删除 `Spawn`/`SpawnFromList`
时继续按删除的 opcode 数下调库存、按指令组递增 VERSION 并更新版本测试，G0 以 F1 完成后的终态值收口。`std.weak`
native 与对应运行时测试按新库路径保留。

## 11. F1/F2：并行与 AOT 终清理

### 并行

- 删除按变量名集合生成 RAW/WAW 边的静态调度 DAG；
- 删除 ExecutionPlan 在共享 IR 中的调度权威地位；
- 统一任务结果的动态依赖来源；
- TaskScope/Future 落地后删除旧 `Instruction::Spawn`/`BytecodeInstr::Spawn` 与
  `SpawnFromList`，普通 Call/CallDyn 和最小任务 ABI 接管；
- 每组 Spawn 指令变更分别进行 `.42` 升版、opcode 库存、编解码、旧产物诊断与执行测试对账；
- 删除 ResourceKey 按变量名生成控制依赖的路径；
- 调度器 worker 数、共享就绪队列和协作时间片不进入语言语义。

### AOT

- 共享库调用走普通 Call/CallDyn；
- 所有调用族共用结果接管；
- 通用 Drop 和类型化析构替代 ref 专用指令；
- spawn 糖与库任务 API 共用最小任务 ABI；
- 未支持的动态形态在构建期带位置拒绝，不回退 VM。

String/Bytes、闭包环境、Vec/Dict 的 RC 退役或保留分别由后续工作项证明，不计入“删除 ref”的虚假代码收益。

## 12. 文档改造清单

| 类别                  | 路径与当前证据                                                                                                                                                                                                                                | 工作项与目标                                                                                                                                                               |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 所有权与类型 RFC      | `accepted/009a` 已写入 TaskScope 来源与 close 条款（其头部实施状态注明代码接线未启动）；`accepted/011` 已写入通用 Dup/Drop、跨模块签名与 `TaskSafe` 条款（缺代码落地）；`accepted/027` 已接入三值与证明契约                                   | C1/D1 把 RFC-009a/011 已写条款接入代码（TaskScope 来源、路径互斥、close、`TaskSafe`、通用 Dup/Drop）并核对 RFC-027 义务与证书接线；借用活性 DAG 进入 K                     |
| 并行 RFC              | `accepted/008` 的 spawn 内 DAG/拓扑排序、`ref → Rc/Arc` 逃逸分析与自动降级 Weak 环检测；`accepted/010` 的「`spawn {}` 利用 `{}` 依赖驱动语义」与旧 `008` 引用；`review/032` 的 ExecutionPlan、reads/writes/resource_vars 和保留 SpawnFromList | D1/F1 改普通求值、统一 spawn 形状和 TaskScope/Future；`accepted/008` 收缩为调度器与最小运行时 ABI，按当前固定 worker/ready queue/coop yield 核运行时，不沿用未实现调度承诺 |
| 执行与 FFI RFC        | `accepted/018` 的 ref 胖指针、RC 指令、静态 spawn 与资源串行；`accepted/026` 以 `.drop` 识别资源并自动串行                                                                                                                                    | E1/E2/F1/F2 改普通 Call/CallDyn、通用 Dup/Drop、类型化访问和最小 ABI；借用 Ref 与内部 RC 保留                                                                              |
| 诊断 RFC 与文案       | `accepted/013` 的 E2029；`proof/verdict.rs`、`util/diagnostic/codes/e2xxx.rs` 与六个 locales 的 spawn ref 环条目                                                                                                                              | 撤销生产者后保留码号且永不复用；同提交核对码表、六个 locale、测试和 RFC 生命周期，错误码页构建期生成                                                                       |
| 条件 RFC              | `010a` 的 `spawn {}` 尾表达式值出口与 `return` 归块表述；draft `002` 的 FilePath/HttpUrl/Console 同路径自动串行、`034` 的 `ref 共享` 展示；`011c`/`027b`/`027c` 的 q/证书/关系规格；`039` 与 `architecture/02` 的阶段模型                     | 只在对应工作推进时改接线；`impl ≡ ref`、`total_ref`、参考实现和借用 Ref 保持原义                                                                                           |
| SPEC concurrency      | `reference/language-spec/concurrency.md` 整篇仍有普通块依赖排序、借用不可跨任务、自动 Rc/Arc、否定 spawn while、资源名串行与旧运行时文法                                                                                                      | D1/F1/E1/G0 整篇改写为统一 spawn 形状、捕获矩阵、作用域借用、TaskScope/Future、提交序结果/首错和 close                                                                     |
| SPEC 类型、语法与 FFI | `syntax.md` 的 RefExpr/关键字与共享写回；`type-system.md` 的 ref Dup、环策略和借用限制；`ffi.md` 的资源自动串行                                                                                                                               | C1/D1/E1/F1 按 ValueCopy/Move/Dup/作用域借用与类型化访问重写；顶层初始化依赖序和 `ref_data = &value` 借用保留                                                              |
| 标准库参考            | `reference/stdlib/weak.md` 的 ref/Arc 与 upgrade 缺口；`stdlib/index.md`、`language-spec/stdlib.md` 的模块全景；`concurrent.md`/`net.md` 的任务链接                                                                                           | C2 写正式强弱句柄、Some/None、控制块和原子升级；D1 后按实际 exports 更新任务 API。生成区与手写区分别处理                                                                   |
| 开发契约              | `architecture/01` 的 17 项义务；`architecture/03` 的版本与等价判据；`llvm-aot-execution.md` 的旧布局/RC/ExecutionPlan；`verification.md` 的 ref/spawn 资源；formatter `types.md` 的 ref 规则                                                  | C1/D1/E2/F2/G0 同步义务字段、版本、布局、普通调用、任务 ABI、结果/错误顺序、Drop 次数和父路径恢复；Γ 隔离负例保留                                                          |
| 教程与指南            | `tutorial/advanced/ownership`、`getting-started`、`tutorial/index.md`；`guide/language-overview.md` 的 ref/spawn；`reference/index.md` 的关键字表                                                                                             | C2/D1/G0 使用正式库 API、真实捕获和结果/close 示例；区分无全局 GC 暂停与具体回收成本                                                                                       |
| 现行叙事              | `explanation/manifesto.md`、`manifesto-wtf.md`、`2006-born-language-design.md`；`docs/src/index.md` 的 DAG/编译期安全承诺；`tests/yaoxiang/99-demos/COMPARISON.md` 的 ref 替代同步概念                                                        | G0 更新库共享、通用跨任务能力、Future 与显式同步；保留文体和历史代际叙事，删除不可证的成本与认知承诺                                                                       |
| README                | 根 `README.md` 的 ref/自动 Rc-Arc；`docs/gh/README.en.md` 的对应英文内容                                                                                                                                                                      | C2/G0 分别同步库共享与准确成本口径；`docs/gh` 不在 docs auto-translate 覆盖内                                                                                              |
| 语料与直驱测试        | 七个 ref 语料、`spawn_capture_standard.yx` 隐式写回、spawn env/VM/runtime/bytecode/driver/ownership/unsafe/W1003 测试                                                                                                                         | 按测试意图迁移；拆成 Move/库共享正例和普通容器冲突负例；保留 unsafe、W1003、hard dependency、Γ 隔离与通用 opcode 判据                                                      |
| 工具与生成链          | `src/std/gen_docs.rs`/`gen_interfaces.rs`、code-tables、`check-obligations.py`、`test-gate-census.py`、`check-docs-truth.py` 的 ref 词表、LSP、bindgen、VSCode tmLanguage                                                                     | C1/C2/E1/E2 先改权威源再生成；检查器词表随 lexer 更新；生成区、普查表、TRACKING、英文镜像与错误码页走各自工作流                                                            |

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

基线直接受影响快照共 18 个：`src/middle/ir/tests/snapshots/` 下 `tests/yaoxiang/04-concurrency/`
的 12 个 spawn 用例，`99-demos/` 下
`closure_concurrency`、`compare_concurrency`、`spawn_pipeline`，以及
`05-ownership/ref_shared`、`02-type-system/sum-types/option` 与
`src/std/tests/weak_ops.snap`。其中 5 个含 RcNew。其余借用 Ref 快照继续保留。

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
结算行数。每个旧 hunk 只归一个主账，跨项引用仅表示依赖；新增行只在 R 计一次，R 各项与 D 不直接相加。

| 账  | 项目                         | 当前证据与载体                                                                                                                                                                                                                                                                                            | 结算条件或保留理由                                                                                                                                   | 工作项     |
| --- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| D   | 语言级 `ref` 语法与 AST 形状 | `KwRef`、`Expr::Ref`、parser/formatter/sema 专用分支，以及 bindgen `sanitize_ident`、LSP `KEYWORDS`、VSCode tmLanguage 的 ref 项                                                                                                                                                                          | 条款撤销后旧语法没有继任者；`ref` 的普通标识符用例另行覆盖                                                                                           | E1         |
| D   | 零生产 RC/Weak 通道          | `ArcClone`/`ArcDrop` 没有 IR 生产者；`WeakNew`/`WeakUpgrade` 没有 IR 或 translator 编码器                                                                                                                                                                                                                 | 以零生产证据删除对应 IR/opcode/编解码/VM 片段；活跃 RcNew/ArcNew 与 native Weak 分别进入 R                                                           | E2         |
| D   | 无执行消费者的调度分组       | `ExecutionPlan.groups`、`TaskGroup` 与静态拓扑分组                                                                                                                                                                                                                                                        | groups 仅在 normalize 与分析测试中出现，Future 协议没有该数据结构的继任者                                                                            | F1         |
| D   | 旧环承诺与诊断               | type-system 的任务内静默、跨任务 lint、RFC-008 环策略、manifesto-wtf 的“不会泄漏”旧叙述与 E2029 生命周期                                                                                                                                                                                                  | 撤销旧承诺，退役生产者、文案与 locales；码号保留且永不复用，图代码在 R 的捕获与环策略迁移中结算                                                      | E1、G0     |
| R   | ref 构造与活跃 RC 通道       | `generate_ref_expr_ir`、`RcNew`/`ArcNew` 的 IR/opcode/编解码/VM、`Arc(T)`、`MonoType::is_arc`/`classify_mono`，以及 `RuntimeValue::Arc`、`ValueType::Arc`、`into_arc` 和 Arc 的 value_type、explicit_clone、Display、PartialEq、Hash、std.io、TypeOf 消费臂                                               | 标准库共享句柄、普通 Dup/Drop 与可信 ABI 同时计入旧新两端                                                                                            | C1、C2、E2 |
| R   | ref 逃逸与环图               | `ref_vars`、`inside_spawn`、`current_spawn_refs`、`field_assignments`、`escaped_refs`、`spawn_ref_graph`、`ref_holds_ref`、`detect_spawn_cycle`、`detect_cycle_dfs`，以及 `check_function`/`check_module`/`check_ownership`/`check_ownership_with_smt` 的返回位和 orchestration 到 TypeCheckResult 的接线 | 通用捕获事实、Weak/区域环策略与新义务表同时入账                                                                                                      | C2、D1、E1 |
| R   | 活跃 Weak 库路径             | `std.weak` native、`RuntimeValue::Weak`、`ValueType::Weak`、`from_arc_into_weak`、`upgrade`、Option(Arc(T))，以及 Weak 的 value_type、explicit_clone、Display、PartialEq、Hash、std.io、TypeOf 消费臂；Arc 仅作为依赖引用                                                                                 | 新库 Weak、Some/None、控制块生命周期和原子升级协议同时入账；未编码 opcode 只在 D 结算                                                                | C2、E2     |
| R   | 变量名依赖边                 | `build_execution_plan`、`ExecutionPlan.task_deps` 与 bytecode 依赖表                                                                                                                                                                                                                                      | Future 读取、普通求值和显式同步同时计入旧新两端；groups 只在 D 结算                                                                                  | D1、F1     |
| R   | Resource 标记与资源控制边    | Resource trait、`ResourceKey`、`TaskMeta.resources`、`resource_last`、`control_deps`、`dependents_control`、`remaining_control`、`CallNative::ffi` 及 `TaskStatus::Cancelling` 与取消/ready/reachability 分支                                                                                             | 库访问、互斥、同步和显式结果依赖同时入账；覆盖 Embedded 拒绝、ready/reachability 与资源测试                                                          | D1、F1     |
| R   | `SpawnFromList` 专用通道     | lower、IR、bytecode、VM 的列表闭包路径                                                                                                                                                                                                                                                                    | TaskScope/Future 的有序结果替代旧实现；F1 单独结算 opcode、版本、旧产物和测试                                                                        | F1         |
| R   | Async 表示与依赖来源         | `RuntimeValue::Async`、`AsyncState`、`make_async_pending`、`force_value_in_place/clone`、`deps_from_args`                                                                                                                                                                                                 | 统一迁移为 Future 的状态、读取和结果协议，证明依赖只从 Future read 产生                                                                              | D1、F1     |
| R   | spawn 语法与执行             | `Expr::Spawn`、`Expr::SpawnFor`、lower 与 VM 任务闭包                                                                                                                                                                                                                                                     | RFC-032 统一语法、显式环境、TaskScope/Future 与 close 同时入账；旧 `Instruction::Spawn`/`SPAWN` 在 TaskScope/Future 落地后删除，并由 F1 单独结算格式 | D1、F1     |
| R   | AOT 所有权事实来源           | `OwnedValueRule`、分散的调用结果接管、按 ScalarType 特判                                                                                                                                                                                                                                                  | 类型驱动 Dup/Drop 与所有调用族统一结果接管；B0 独立结算                                                                                              | B0、C1、F2 |
| R   | 原生结构化任务               | LLVM 当前对 Spawn 使用带位置拒绝                                                                                                                                                                                                                                                                          | Task ABI、环境所有权、返回与错误编码属于新增替换面                                                                                                   | F2         |
| R   | 文档、语料与生成物           | RFC/SPEC、七个 `ref` 关键字语料、spawn 快照、义务与 opcode 表                                                                                                                                                                                                                                             | 迁移与再生同时记录，英文镜像和生成表走工作流                                                                                                         | E1、G0     |
| K   | 借用与活性证明               | `&T`、`&mut T`、`Type::Ref`、`MonoType::Ref`、`PtrFromRef`、`ref_bindings`、`last_created_token`、`classify_var` 的普通借用分支、RFC-009a DAG                                                                                                                                                             | 补来源、TaskScope 与 close 接线，保留借用证明能力                                                                                                    | C1、D1     |
| K   | 证明内核与精化证据           | `evidence_ref`、`refined_*`、Kernel/证书管线                                                                                                                                                                                                                                                              | 继续承担失败关闭的可核证明，不参与词面删除                                                                                                           | C1         |
| K   | 通用析构与 RAII              | Drop、Release、活性分析、作用域出口与递归字段析构                                                                                                                                                                                                                                                         | 作为库类型资源结算的共同基础                                                                                                                         | C1、C2     |
| K   | AOT 本地回收表示             | 32B 对象头、非原子 RC、destroy 槽、`YX_RC_TRACE`                                                                                                                                                                                                                                                          | 服务 String、闭包环境、Vec/Dict 与堆 Struct；跨任务原子能力另建                                                                                      | C1、F2     |
| K   | VM 本地表示                  | String=`Arc<str>`、Bytes=`Arc<[u8]>`、`Handle=Arc<Mutex<HeapValue>>`                                                                                                                                                                                                                                      | 与 AOT 布局分别计量，继续服务 VM 的 String、Bytes、List/Dict 等运行时值                                                                              | C1、C2     |
| K   | 布局与优化                   | 当前 AOT 支持集内 Tuple/Enum 扁平值、Struct `layout.flat`、Perceus/FBIP、reuse/CoW                                                                                                                                                                                                                        | 保留现有布局与优化目标，文档按当前 ScalarType/llvm_type 修正                                                                                         | F2、G0     |
| K   | 通用闭包环境                 | `SynthEnv`、`capture_operand`、MakeClosure/LoadUpvalue、创建点 upvalue 类型                                                                                                                                                                                                                               | 扩成类型化捕获事实，普通 Lambda、spawn 糖与库任务 API 共用                                                                                           | C1、D1     |
| K   | 调度器实现                   | TaskId/TaskOutcome、显式 hard dependency、固定 worker、共享就绪队列、协作时间片、环与公平性检查                                                                                                                                                                                                           | 仅收缩语言语义，通用运行时能力继续服务 TaskScope                                                                                                     | D1、F1     |
| K   | 格式安全检查                 | `.42` 的同版校验与旧版本拒绝机制                                                                                                                                                                                                                                                                          | 保留版本边界检查；每组 opcode 变更分别升版并给出旧产物重建诊断                                                                                       | E2、F1     |
| K   | 通用诊断与序列化             | 其它关键字的 E0018、E2029 码号不可复用记录、借用 `MonoType::Ref=49`、Borrow/Release 类型往返、opcode 单源与解码门禁                                                                                                                                                                                       | 只退役 ref 专属期望，通用诊断和格式检查继续生效                                                                                                      | E1、E2     |
| K   | 安全判据                     | 借用、Drop、字典/列表回收、VM/AOT 等价与负向测试                                                                                                                                                                                                                                                          | 按条款迁移或增加守护，不以缩减为由删除                                                                                                               | 全部       |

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
- [ ] C1 通用类型、证明与资源 ABI 通过评审（实现 Issue #645）；
- [ ] C2 本地 Shared/Weak 纵向切片通过（实现 Issue #646）；
- [ ] D1 任务作用域与捕获矩阵通过（实现 Issue #647）；
- [ ] E1 完成语料迁移与语言级 ref 删除（实现 Issue #648）；
- [ ] E2 完成旧 RC/Weak IR、字节码与 VM 面删除（实现 Issue #649）；
- [ ] F1 完成隐式调度 DAG 与资源名串行退役（实现 Issue #650）；
- [ ] F2 完成 AOT 通用库调用与结构化任务支持（实现 Issue #651）；
- [ ] G0 完成文档、兼容性与净缩减收口（实现 Issue #652）。

## 16. 后续库设计工作项

以下事项在对应实现 Issue 中裁决，不阻塞本计划启动：

- Future 读取与等待糖的直觉写法（D1，#647）；
- 作用域可变借用的路径拆分与 join 恢复（C1 来源/路径证明 #645 与 D1 #647 衔接）；
- 可选作用域区域的归属、逃逸提升和集中析构（C2 #646 扩面与 D1 #647 衔接）；
- 字节码版本迁移和旧产物诊断（E2 #649 与 F1 #650 按各自升版批次结算）；
- wasm、无 OS 线程和无 AOT 目标的库导出边界（C1 #645、C2 #646 与 D1 #647 按导出模块归属裁决）。

## 参考

- [Issue #640：总裁决、证据与替代方案](https://github.com/ChenXu233/YaoXiang/issues/640)
- [RFC-009：所有权模型](../../rfc/accepted/009-ownership-model.md)
- [RFC-009a：借用证明管道](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-024：并行模型](../../rfc/accepted/024-concurrency-model.md)
- [RFC-027：编译期谓词与统一静态验证](../../rfc/accepted/027-compile-time-evaluation-types.md)
- [RFC-018：LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md)
- [LLVM AOT 执行计划](./llvm-aot-execution.md)
- [验证核心设计](./verification.md)
