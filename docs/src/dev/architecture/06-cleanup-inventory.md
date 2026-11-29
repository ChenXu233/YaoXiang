# 死代码与空头设计清理

> **附属设计文档**。本文是 [RFC-039 编译器架构重构](../../rfc/accepted/039-compiler-architecture.md) 的附属文档。四层模型、验收判据分级与执行阶段顺序见 RFC-039 正文;各附属文档的定位见 [本目录索引](index.md)。

## 定位与范围

本文给出 YaoXiang 仓库的死代码与空头设计清单、判定方法、逐项处置决定与执行顺序。清理对象四类：

| 类别 | 规模 |
| --- | --- |
| 从未参与编译的文件 | 24 个文件 / 2628 行（其中真实孤儿 23 文件 / 1081 行） |
| 已编译但零调用的死代码 | 1500+ 行 |
| 描述了从未存在架构的设计文档 | `docs/src/dev/design/check/` 三篇 |
| 挂在默认入口、零测试、零输出的功能 | `src/repl/` 1152 行 |

**授权范围是"允许彻底删除"**（2026-10-03 决策）。但本文对其中若干项给出**与"直接删除"相反的处置建议**——理由见 [关键决策与理由](#关键决策与理由)。

本文**不覆盖**：模块边界与依赖方向（见 `01-routing.md`）、阶段契约（见 `02-stage-contract.md`）、判据设计（见 `07-equivalence-oracle.md`）。B3 记录的 `layers/dispatch.rs` 整链未接线，其删除动作归入 S2。

## 现状

### 死代码的三种负债形态

**形态 1：占位。** 代码存在、看起来在做某件事、实际不做。

- `src/frontend/core/typecheck/layers/dispatch.rs` 整条链（`dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck`）在编译器里**零调用**。它是 `RFC-027 §4.1` 设计的"运行时检查插入"机制，**完全未接线**。
- `src/frontend/core/sema/layers/equivalence.rs:391` 的 `check_type_equivalence`（`ProofContext` 入口）仅被 crate 内三个测试模块调用；**已收窄到 `pub(crate)`（1d0b767，P10 S5）**。**注意**同文件的 `is_subtype` 被 `inference/assignment.rs:17` 生产使用，因此**不能整文件删除**。
- `src/backends/runtime/engine.rs`（1047 行）是纯 DAG 任务调度器，`pub` 面只有 `TaskPoll` / `ResourceKey` / `TaskMeta` / `TaskCancelReason` / `TaskOutcome` / `RuntimeStats` / `RuntimeError` / `LocalRuntime`。它**不是第二个执行后端**——`backends/mod.rs:356` 的 `Executor` trait 当前只有一个实现者（解释器）。这一点需要澄清，因为目录名容易误导。

**形态 2：残留。** 上游决策已作出，但删除做了一半。

- `src/middle/passes/mono/instance.rs:416-830`（**415 行**）残留 6 个类型：`FunctionInstance`（416）、`GenericClosureId`（562）、`ClosureId`（628）、`ClosureInstance`（724）、`ClosureSpecializationKey`（760）、`CaptureVariable`。
  **来源明确**：`RFC-023` 废弃"闭包捕获模型"时声明「**随闭包模型一并删除约 850 行代码**」。这 415 行就是那 850 行里活下来的残余——**删除只做了一半**。
  **核实**：对这 6 个类型做全仓词边界搜索，`instance.rs` 之外命中数**全为 0**（含测试）。`middle/mod.rs:40` 的 `pub use passes::mono::instance::*;` 只是 glob 转手，不构成消费。

**形态 3：假覆盖。** 这是最危险的一种——**它让仓库看起来比实际更可靠**。

`src/frontend/core/lexer/mod.rs` 只有 5 个 `pub mod`（`literals` / `state` / `symbols` / `tokenizer` / `tokens`）+ 一个 `#[cfg(test)] #[path = "tests/fstring.rs"] mod fstring_tests;`（`:104-106`）。**没有任何地方声明 `mod tests;`**，因此 `lexer/tests/` 整棵子树 13 个文件 686 行**从未参与编译**。

其中 7 个是空壳（`basic.rs` 3 / `comments.rs` 3 / `debug_lexer.rs` 1 / `delimiters.rs` 3 / `errors.rs` 3 / `keywords.rs` 3 / `operators.rs` 3，合计 19 行、0 个断言）。**629 行 / 55 个真实测试从未运行**：

| 文件 | 行 | `#[test]` |
| --- | --- | --- |
| `literals.rs` | 222 | 30 |
| `rfc010_lexer.rs` | 167 | 12 |
| `lexer_mod.rs` | 89 | 5 |
| `rfc004_lexer.rs` | 81 | 5 |
| `symbols.rs` | 70 | 3 |
| **合计** | **629** | **55** |

（`fstring.rs` 90 行 / 11 test 确实在编译，但走的是 `#[path]` 旁路而非 `mod tests;`；`mod.rs` 38 行是声明文件，无断言。）

**词法层实际在跑的只有一个文件、12 个测试，且全部只测 f-string 的花括号 raw 协议。**

这类问题的隐蔽性在于：`cargo test` 不会失败（没有跑过的测试不会失败），CI 也没有任何测试数量基线或接线检查。

### 空头设计

`docs/src/dev/design/check/` 下的三篇文档描述了一套**从未存在**的架构。这不是"设计好了没做"，而是**文档描述的是另一套从未存在的系统**，且把"未来可能的设计"写成了"已实现系统的缺陷"。

## 方法与可信度声明

### 可达性分析方法

从 `src/lib.rs` / `src/main.rs` 两个 crate root 出发，解析全部 509 个 `.rs` 文件的 `mod` / `pub mod` / `#[path]` 声明，构建模块图并做 BFS 可达性分析。`include!` 目标单独判定（不计入可达性）。

**该方法有已知的误判模式，写作过程中实际触发过两次：**

1. `Split-Path` 在 Windows 返回 `\`，与正斜杠键不匹配 → 一度误报 499 个孤儿
2. **非 `mod.rs` 文件的子模块目录是 `自身名/` 而非 `父目录/`** → `orchestrator.rs` 的 `mod tests` 被解析成 `src/frontend/module/tests/`，差点把 753 行活的测试判成死代码

因此**每一条结论都经过「实际读文件 + 实际搜引用」双重确认**，未通过二次确认的条目不进入本文。

### 行数口径

本文所有行数用 `(Get-Content).Count` 统计。**注意 `Measure-Object -Line` 会跳过空行、系统性少算约 5%**（例：`manifesto.md` 用 `-Line` 报 658，实际 893）。本仓库早前的一轮分析因该口径给出了偏低的总数，此处已更正。### 已知局限

- **可达性分析只能发现"不可达"，不能发现"可达但无意义"**。形如 2 之外的形态需要逐项人工判断。
- **`pub` 项在 Rust 中不触发 `dead_code` 警告**，因此零调用的 `pub` 类型需要靠搜索发现，本方法不覆盖。
- 本文 不涉及运行编译器，因此所有"从未运行"类结论均为静态判定。

## A. 从未参与编译的文件

**总计 24 个文件 / 2628 行。** 其中 `semantic_tokens.rs` 属形态 4（见 F 节），其余 **23 个文件 / 1081 行是真实孤儿**。

| 路径 | 规模 | 内容 | 判定依据 |
| --- | --- | --- | --- |
| `src/frontend/core/lexer/tests/` **整棵子树 13 文件** | 686 行 | 7 空壳（19 行）+ `mod.rs` 38 行 + **629 行 / 55 个真实测试** | `lexer/mod.rs:4-8` 只声明 5 个 `pub mod`；`:104-106` 唯一测试声明是 `#[path]` 到 `tests/fstring.rs`。全目录 `grep 'mod tests'` 只命中 `mod.rs:105` |
| `src/frontend/pipeline/tests/` 3 文件 | 14 行 | 全是占位文档注释，0 个断言 | `src/frontend/pipeline.rs`(740 行) 全文无 `mod` / `pub mod` / `#[cfg(test)]` / `#[path]` 声明（`Select-String` 零命中） |
| `src/package/template/tests/` 3 文件 | 65 行 | `gitignore.rs` 27/3 + `main_yx.rs` 34/4 = **7 个 `#[test]`** | `src/package/template/mod.rs`(7 行) 只声明 `mod gitignore; mod main_yx;`，无 `mod tests;` |
| `src/frontend/core/parser/pratt/tests/precedence_inline.rs` | 95 行 / **6 test** | 藏在**活的**目录中 | `pratt/tests/mod.rs` 只声明 `led` / `nud` / `precedence` |
| `src/frontend/core/typecheck/passes/tests/overload_inline.rs` | 170 行 / **7 test** | 同上 | `passes/tests/mod.rs` 只声明 `dead_code` / `overload` |
| `src/util/diagnostic/emitter/tests/json.rs` | 46 行 / **3 test** | 同上 | `emitter/tests/mod.rs` 只声明 `ansi` / `text` |

**最后 3 项合计 16 个测试 / 311 行代码从未运行。** 它们藏在活跃目录中，目录的 `mod.rs` 看起来是完整的，因此比整棵孤儿目录更具欺骗性。

其中 `lexer/tests/` 内另有两个文件同属"被声明但漏声明"形态，但已计入上表第一行的 629 行内，**不重复计数**：`lexer_mod.rs`（89 行 / 5 test，`lexer/tests/mod.rs` 声明 11 个 `mod` 但无 `mod lexer_mod;`）、`symbols.rs`（70 行 / 3 test，同上）。

**从未运行的真实测试合计 1005 行 / 78 个**：lexer 629/55 + pratt / passes / emitter 311/16 + package/template 65/7。

**特别注意 `precedence_inline.rs`**：它测的是 `precedence.rs` 里那套**生产零使用**的 `Precedence` 枚举 + `PrecedenceContext`（96 行死代码）。即使把它接上，它测的也是死路径。

另一个隐藏在第 23 个孤儿里的是 `src/frontend/core/typecheck/tests/semantic_db.rs`（5 行，0 test）：`typecheck/tests/mod.rs` 声明了 23 个测试模块，唯独漏了它——文件只剩一行 `use`，是纯残骸。S1 复活时随接线一并删除或补断言。

## B. 已编译但零调用的死代码

| # | 位置 | 规模 | 证据 |
| --- | --- | --- | --- |
| B1 | `src/middle/passes/mono/instance.rs:416-830` | 415 行 / 6 类型 | **已删除（8571889e0，P10 S2）**： 全仓词边界搜索，`instance.rs` 外命中全为 0（含测试）。来源：RFC-023 声明删除约 850 行，只删了一半 |
| B2 | `src/frontend/core/sema/inference/types.rs`（迁移前 `typecheck/inference/types.rs`） | 36 行 | `TypeSystem` + **3 个**关联函数（`infer_element_type` / `make_list_type` / `is_iterable`；原记「4 个纯函数」不确）。唯一引用链是 `inference/mod.rs` 的 `pub mod types;` 与 `pub use types::TypeSystem;`（都是转手），全仓零调用点。**已删除（1d0b767，P10 S5）**，两行声明一并移除 |
| B3 | `src/frontend/core/typecheck/layers/dispatch.rs` 整链 | — | **已删除（e4cc99045，早于 P10 S2）**： `dispatch` / `dispatch_pipeline` / `DispatchMode` / `RuntimeOutcome::InsertCheck` 零调用。RFC-027 §4.1 的运行时检查插入未接线。注意它被 `layers/mod.rs:6` 声明 |
| B4 | `src/frontend/core/sema/layers/equivalence.rs:391`（迁移前 `typecheck/layers/equivalence.rs:216`） | — | `check_type_equivalence` 仅测试调用。**已收窄到 `pub(crate)` 并以 `#[allow(dead_code)]` 标注「兼容入口、生产暂无调用者」（1d0b767，P10 S5）**；**同文件 `is_subtype` 必须保留**（`inference/assignment.rs:17` 生产使用） |
| B5 | `src/frontend/core/typecheck/layers/termination.rs:959` | 策略 2 | 自述为"框架占位" |
| B6 | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133` | 96 行 | **已消除（`3e216b443` 删枚举；`precedence_inline` 于 `0865d690d` 接线，`pratt/tests/mod.rs` 现已声明该模块）**： `Precedence` 枚举 + `PrecedenceContext`。**其唯一的外部引用者是 `pratt/tests/precedence_inline.rs`（95 行 / 6 test）——而该测试文件本身从未被编译**（`pratt/tests/mod.rs` 只声明 `led`/`nud`/`precedence`）。因此二者**必须同时删除**：单独删测试会留下 96 行死代码，单独删枚举会造成测试编译失败 |
| B7 | `src/frontend/core/parser/statements/declarations.rs:82`、`:120-122`、`:145-167` | 约 120 行 | `is_old_function_syntax` 在 `:719` 被调用、`skip_old_function_syntax` 在 `:725` 被调用——**它们是运行中的旧语法拒绝门禁，不是无引用死代码**。`skip_old_function_syntax`（`:120-122`）函数体只有一行注释 `// 旧语法已移除`，但**该函数被调用后不消费任何 token**——这是一个独立的行为问题（拒绝路径是否正确推进解析位置），不是死代码。**处置是随 05-frontend-paradigm.md 一并审查行为（决议 D27：随文法迁移自然删除），而非当作死代码直接删** |
| B8 | `Instruction::TailCall`（`src/middle/core/ir.rs`） | — | **已删除（6753bbe，P10 S6.1）**。全仓只有 match、无构造点。`bytecode.rs:2156` 的"无生成点（死路径）"注释**准确**（`translator.rs:530`/`1109` 的编码分支存在但不可达） |
| B9 | `Switch` opcode | — | **已完成（7e.1 `92b3229` 回收 opcode 值并删变体）**。`backends/common/opcode.rs` 已定义、有变体、有 `opcode()`/`size()` 臂、有解码臂，**但全仓零构造点**。解释器 `ops/control.rs:90` 有活跃实现。**已被测试显式登记为已知死路径**：`tests/bytecode.rs:1035-1040` 的 `WHITELIST: &[&str] = &["SWITCH"]`（差集非空即失败） |
| B10 | `UnaryOp::Not`（bytecode 一元逻辑非） | — | **已修（WBS 3.20.29，2026-11-14，issue #562 关闭）**。原缺陷 = `opcode()` 编码忽略 `op` 字段（Not 与 Neg 同发 `I64_NEG`），解码器也只构造 `Neg`——编码/解码往返把逻辑非改写为取负（`.42` 直跑时 `!x` 变 `-x`；解释器内存路径的 Neg-on-Bool 补偿臂反而兜对答案，故缺陷面 = 编码保真而非现行错答案）。修法 = 新增专用指令码 `I64_NOT`（0x2C）：`opcode()` 按 `op` 字段分码 + 解码新臂还原 `Not` + translator `Not` 臂换发 + `opcode_name` 登记；执行器既有 `Not` 执行臂自然接通；旧 `.42` 的 `I64_NEG` 解码行为不变。判据链见任务 3.20.29 的提交信息 |
| B11 | `#[allow(dead_code)]` 4 处 | — | `ownership.rs:36` `ParamOwnership` / `emitter/text.rs:237` `hint_prefix`（这两处是真实死代码）；`proof/smt/z3_ffi.rs:104` `Z3_solver_get_reason_unknown`（extern 绑定的保守豁免，**合理保留**）；`std/tests/stdlib_docs.rs:250` `docs_path_for`（测试辅助） |
| B12 | `src/frontend/core/parser/ast.rs:37-43` `Expr::FnDef` | — | **生产零构造**（唯一构造点是 `parser/tests/ast.rs:828` 测试手工造节点），但有 **12 处生产消费 + 2 处穷举臂**（完整清单见 03-type-unification.md §2.6）：`spawn/placement.rs:122`、`spawn/analysis.rs:912`、`formatter/handlers/expr.rs:43`、`frontend/module/orchestrator.rs:1492`、`ir_gen.rs:4325/5097`、`checker.rs:1642`、`semantic_tokens.rs:1416`、`inference/expressions.rs:3374`、`inference/existential.rs:55`、`passes/dead_code.rs:305`、`layers/ownership.rs:1207`、`layers/termination.rs:752`，另有 `ast.rs:1026` `Expr::span()`、`pratt/mod.rs:47` `expr_end_line`。函数定义实际走 `Expr::Lambda`(`nud.rs:425-429`) + `StmtKind::Assign`(`declarations.rs:462-479`)。删除归 P6（03 §5.5 的 16 项改动清单） |
| B13 | `Instruction::Cast` / `Instruction::TypeTest`（`src/middle/core/ir.rs`） | — | 全仓只有消费臂、**无构造点**（同型于 B8），且载荷还被下游丢弃——`translate_cast` 拿不到 `target_type`、`TypeTest` 臂发 `vec![0, 0, 0]` 空操作数占位。**WBS 6.6.11 已删除**（两个变体 + `normalize`/`verify`/`mono`/`translator` 全部消费臂 + 因此失去唯一调用者的 `substitute_block`/`substitute_instruction`/`substitute_type_ast`/`translate_cast`）；216 个 IR 快照对该形态 grep 0 命中。**删除不触及语法的 `as` 支持**，但让「`as` 语义未落地」这一既有缺口更显眼 ⇒ 缺口与证据链登记在任务 6.6.11 的提交信息，SPEC 侧注记见 `docs/src/reference/language-spec/syntax.md` §2.6 |

## C. 空头设计

| # | 对象 | 规模 | 事实 |
| --- | --- | --- | --- |
| C1 | `docs/src/dev/design/check/incremental-checking.md` | 53 行 | **已删除（caebf3f，P10 S3）**： 描述的 `CheckSession`（含 `:31-42` 的 Rust 代码草稿）、`ModuleDependencyGraph`、`affected_modules`、`ModuleCache`、`HotReloader` **全仓零命中**。`:46-47` 的"已知限制"自承 `check_incremental` 内部仍调 `check_files_with_diagnostics`（全量路径）；`:46` 还引用 `command.rs` 的 busy-wait 防抖——**`command.rs` 中既无 `Instant` 也无 `recv_timeout`**（全仓 `recv_timeout` 只出现在 `backends/runtime/tests/facade.rs`） |
| C2 | `docs/src/dev/design/check/cross-file-analysis.md` | 43 行 | **已删除（caebf3f）**： `:37` 声称 `traits/` 占位实现（coherence / impl_check / object_safety / resolution）未完成——**`traits/` 目录不存在**（`Test-Path` = False），且这些标识符全仓零命中。`:38` 声称 `check_single_module` 为每文件建独立 Compiler——**该函数不存在**，只在 `util/diagnostic/tests/mod_tests.rs:248` 的注释里出现 |
| C3 | `docs/src/dev/design/check/index.md` | 29 行 | **已重写（caebf3f）**：按 12 阶段表与实际入口重写，并更正「只做前两步」「watch 增量」两处硬错。原证据： `:14` 声称"watch 模式只重检查受影响的文件"、`:27` 声称"check 只做前两步"。实际：`check_project` 还做 vendor 一致性、项目角色判定、死代码分析、W1006；`main.rs` 的 `Check` 子命令**没有 `--watch` 标志**（已逐个核对全部 `#[arg]` 声明） |
| C4 | `RFC-018` LLVM AOT | 1037 行设计 / **0 行代码** | **已落地（444a9771a，P10 S4）**：按 D46 移回 `draft/`，`index.md` 与全仓链接同步。原证据： `backends/mod.rs:5,16,355` + `runtime/facade.rs:139` + `diagnostic/error.rs:8` 的 AOT 命中**全是注释**。`Cargo.toml` 无 cranelift / llvm / inkwell。`:861-876` 自己留了一份全 `- [ ]` 的实现清单，但状态标 `accepted` |
| C5 | `RFC-028` JIT | 419 行设计 / **0 行代码** | **已落地（444a9771a）**：补 `impl_status: 'not-started'`，`TRACKING.md` 显示「未开始」。原证据： `028-jit-compiler.md:99-126` 要求 `src/backends/jit/` 6 个文件 + `middle/passes/ir_normalize.rs`，**全部不存在**。状态是 `draft`（较诚实） |
| C6 | `src/frontend/pipeline/tests/compilation_cache.rs` + `incremental_scheduler.rs` | 各 3 行 | **已删除（22927b127，P10 S2）**： **物证级证据**：文件名精准对应 C1 设计中的 `ModuleCache` 与增量调度。**有人按设计建了测试骨架，发现管线里没有对应实现，就搁下了** |
| C7 | `docs/superpowers/specs/2026-05-29-yaoxiang-check-improvement-design.md` | — | `util/diagnostic/tests/mod.rs:4` 的 `//! §6.1: CheckSession 增量检查` 与 `mod_tests.rs:4` 的 `§4.4` / `§5.2` 引用的是这份**被 gitignore 的计划文档**（`.gitignore` 含 `superpowers/`）。这些 § 引用是**对已废弃 API 的考古层引用** |

### 跨文件分析的真实实现位置

C1-C3 描述的跨文件分析能力**是真的存在**的，只是路径完全不同：

| 组成 | 位置 | 行数 |
| --- | --- | --- |
| 模块注册表 | `src/frontend/module/registry.rs` | 439 |
| 解析器 | `src/frontend/module/resolver.rs` | 195 |
| 角色分类 | `src/frontend/module/roles.rs` | 388 |
| 一致性检查 | `src/frontend/module/consistency.rs` | 206 |
| 编排 | `src/frontend/module/orchestrator.rs` | 1528 |
| **合计** | | **约 2670** |

因此 C1-C3 的处置**不是删除能力，而是删除误导性文档**，并把 `check/index.md` 的边界表改写为指向 `src/frontend/module/` 的实际架构。

### RFC-019 的处置需要澄清

`docs/src/rfc/deprecated/019-typed-homoiconicity.md` **已在 `deprecated/` 目录**，且残留核查结果为**干净**（`homoicon` 全仓零命中，文档末尾有诚实的"若未来重启，从证明/原型实验入手，不要从 RFC 出发"结论）。**它不需要额外处置**——这一项在授权清单里，但核查后确认已是终态。

## D. 功能级死代码：REPL

`src/repl/` 4 文件 **1152 行**，**零 `#[cfg(test)]`、零 `#[test]`**。而 `src/main.rs:440` 是 `args.command.unwrap_or(Commands::Repl)`——**直接执行 `yaoxiang` 不带参数就进入 REPL**。

| # | 事实 | 证据 |
| --- | --- | --- |
| D1 | **`EvalResult::Value` 从未被构造** | 全 `src/repl/` 只出现 2 次：`eval.rs:23` 的定义、`mod.rs:180` 的 **match 臂**。因此 `Repl::format_value`（`mod.rs:493-502`）是死代码，**REPL 不回显任何求值结果** |
| D2 | **无跨轮状态** | `extract_definitions`（`eval.rs:345-377`）只调 `define_variable`（存**类型字符串**），从不调 `define_var`（存 `RuntimeValue`）；`wrap_code` 也不注入历史定义。`VariableInfo::Value`（`eval.rs:23`）的分支不可达。`REPLContext.variables` 纯粹服务补全，不参与求值 |
| D3 | **包装语法疑似过时** | `eval.rs:314`/`316` 产出 `main() -> () = () => { code }`（`name() -> Ret` 旧式函数声明头），而当前规范形态是 `main: () -> Void = { }`（`tests/yaoxiang/00-smoke/hello.yx:12`，RFC-007:94 的规范表全是 `name: (a: Type) -> Ret`）。**未运行编译器实测；若成立，REPL 每次求值都编译失败** |
| D4 | `:debug` 是桩 | `mod.rs:454-466` 只打印两行提示就返回；breakpoints 存了（`mod.rs:319`）但**解释器从不查询** |
| D5 | `:history` 是桩 | `mod.rs:387` 打印 "not yet implemented" |
| D6 | 与 `lib.rs` 重复 | `lib.rs:85` `eval_code` 与 `repl/eval.rs:wrap_code` 是**两套独立的"自动包装 main"逻辑**，包装形态还不一样 |

## E. 局部清理项

| # | 位置 | 处置 |
| --- | --- | --- |
| E1 | `undefined/temp/33-calib/` | **已不存在（现行树无此目录）**：根级空目录树。几乎确定是某处把字符串 `"undefined"` 当路径拼接写进去了。**直接删** |
| E2 | `src/lib.rs:568`、`:582`（现为 `:639` / `:654`） | **已改为降级输出（2a744c14e，P10 S2）**： `dump_type_detail` / `dump_const_detail` 各有一个 `_ => todo!()` panic 路径。`ConstValue::LibraryRef \| ExternRef` 是 FFI 相关，panic 路径可预知。应改为有意义的降级输出 |
| E3 | `src/frontend/module/consistency.rs:71-135` vs `:142-199` | `check_vendor_lock_consistency` 与 `check_workspace_consistency` **约 60 行近重复**，仅依赖来源与 path-dep 跳过两处不同。**合并** |
| E4 | `src/frontend/core/parser/statements/declarations.rs:82-117` / `:120-122` / `:145-167` | 旧函数语法探测与拒绝，约 120 行。其中 `skip_old_function_syntax`(`:120-122`) 函数体只有一行注释。**随 05-frontend-paradigm.md 一起删** |
| E5 | `src/frontend/core/parser/pratt/precedence.rs:35-94` + `:98-133` | 96 行死代码（见 B6）。**随 05-frontend-paradigm.md 一起删** |
| E6 | `docs/src/.vitepress/config.js:259-268` | "工具设计"侧边栏显式列出 `check/diagnostic-system`、`check/cross-file-analysis`、`check/incremental-checking`。**若执行 C1-C3 的文档删除，此处必须同步清理**，否则文档站出现 404 链接。**已清理（caebf3f）**：实际行为 `:413-414`，侧边栏现仅余 `check 命令` 与 `诊断系统` |
| E7 | 双 `ConstValue`：`src/frontend/core/types/const_data.rs:14-30` × `src/middle/core/ir.rs:738-755` | 5 个变体同名（`Int` / `Bool` / `Float` / `LibraryRef` / `ExternRef`），但 **`Float` 位宽不一致（f32 × f64）**；无 `From` / `TryFrom`，转换手写散落调用点（`const_eval.rs` / `ir_gen.rs`）。`const_data.rs:44` `kind()` 对 `LibraryRef` / `ExternRef` 是活 `todo!()`。**处置：合并为一份 + 显式转换 + `todo!()` 改降级输出，归 P10（E 类局部清理项）**。2026-10-06 P0 门禁登记（判据 A，J=0.56） |
| E8 | `Literal` 下游映射同义重复（禁令三 A） | `Literal → MonoType` 同款臂 ≥3 处（`inference/expressions.rs`、`checker.rs`、`inference/patterns.rs` 的 `Literal::Int(_) => MonoType::Int(64)` 等）；`Literal → ir::ConstValue`（`ir_gen.rs` 19 处手写）与 `Literal → const_data::ConstValue`（`const_eval.rs` 4 处手写），无共享转换点。**处置：typecheck 侧 3 处提到共享层，归 P6；`ir_gen` / `const_eval` 侧随 E7 的 `ConstValue` 合并于 P10 一并收口**。2026-10-06 P0 门禁登记 |

### 数据丢失：两处，不是三处

`impl From<BytecodeFile>`（今 `src/middle/bytecode/mod.rs`）原有三处硬编码丢弃；7e 复核后为两处真丢失 + 一处误报：

| 行（旧） | 丢弃内容 | 复核结论 |
| --- | --- | --- |
| `2312` | `upvalue_count: 0` | **真丢失**：已随 v5 落盘（7e.1） |
| `2315` | `exception_handlers: Vec::new()` | **误报**：字段无生产者、无消费者，语言层无 throw/try/catch（RFC-030/036）⇒ 死字段，不落盘；**已删除（6753bbe，P10 S6.1）** |
| `2341` | `globals: Vec::new()` | **真丢失**：已随 v5 落盘（7e.3），载体统一为 `MonoType`（7e.4） |

判据：没有生产者的空表不是丢失的数据，是死路径（与 D32 同一判据）。`.42` 的 `VERSION` 从 4 升到 5 一次覆盖两处真丢失（决议 D52）。此处列出仅为避免被误当作「死代码」清理掉。

## F. 不删、但要标记或决策的

| # | 对象 | 处置 |
| --- | --- | --- |
| F1 | `src/frontend/core/typecheck/checker/semantic_tokens.rs`（**已处置（P5 5.1）**：当时 1547 行、现 1553 行且为真 `mod`） | **不是死代码**，当时是 `checker.rs` 末尾经 `include!` 拼入的（全仓唯一一处 `include!`），该文件**没有被声明为任何模块**（`grep 'mod semantic_tokens'` 全仓零命中），第一行直接是 `impl TypeChecker {`，无自己的 `use` 头，`checker/` 目录下只有它一个文件。后果：没有模块身份、可见性隔离失效、rust-analyzer 跳转与符号搜索失效、工具链把它算作 `checker.rs` 的一部分。当时 `checker` 模块真实体量是 5618+1547 ≈ 7165 行（现 `checker.rs` 4167 行 + `checker/` 三个子模块 1553/1107/470 行）。**改法：改为真 `mod`**（已由 [09](09-execution-wbs.md) §P5 5.1 于 2026-10-26 完成，`check-boundary` 的 B1 库存清零），不是删除 |
| F2 | wasm 属性（同一行内的 `#[cfg(... wasm32 ...)]`，正反都计）：现树 `src/` **29** 个文件出现 `wasm32` 字面量、**22** 个带实际属性、**7** 个仅提及；`orchestrator.rs` **10** 条（4 正 + 6 反） | **不是死代码。** wasm 目标由**独立 shim crate** 承载：`wasm/Cargo.toml:10-11` `crate-type = ["cdylib"]`、`:18` `wasm-bindgen = "0.2"`、`:17` 依赖主 crate；根 `Cargo.toml:3` 的 `exclude = ["wasm", ...]` 正说明它是独立 crate。只看根 `Cargo.toml:31` 的 `crate-type = ["rlib"]` 会误判这些分支为防御性死代码——**该推断不成立**。CI 的 wasm 构建在 `.github/workflows/_build-wasm.yml:30`（`targets: wasm32-unknown-unknown`）+ `:77`（`cd wasm && wasm-pack build --target web`），调用方 `dist-release.yml:271` / `docs-deploy.yml:25` / `nightly.yml:112`。**这些分支是承重的**：它们决定 `wasm/src/lib.rs`（现 **152** 行）在 wasm 目标下能调用主 crate 的哪些 API（`src/lib.rs:151` / `:170` / `:187` 把 `run_file` / `run_project` / `build_bytecode` 整体门控掉）。**清理范围已判定**：4 条 wasm 臂在 playground 场景运行期不可达、但编译期承重（调用点未门控）；6 条 `not(wasm32)` 臂在 native 三条阶段表承重 ⇒ **没有可直接删除的低风险项**——逐条判定与证据见下节「F2 判定」（决议 D35：删不可达者、保留可达者，归 P10） |
| F3 | `docs/src/rfc/TRACKING.md` 的列结构 | **已落地（444a9771a）**：`TRACKING.md` 增「实现状态」列，由 `check_tracking.py` 从 frontmatter 的 `impl_status` 生成（词表 5 值，缺省 `--`，未知值原样显示并 WARNING）。原证据： 只有「状态」列（文档状态），**没有「实现状态」列**——它**无法表达**"RFC 标记为完成但代码没有"这个错误。全仓只有 5/52 份 RFC 有 `impl_status` 字段（`027` in-progress、`017`/`014`/`014b` complete、`review/027a` partial）。**26 份 accepted RFC 完全不记录实现状态**，包括 009、009a、013、018、038 |
| F4 | `src/frontend/core/typecheck/layers/README.md` | **已处置（4.4.1）**：README 现描述的是 `checker.rs::check_module_impl` 的实际调用序（精化走查 `predicate` → `termination` → `ownership` → 类型约束求解），括号内行号按现树取、定位以函数名/驱动点为锚；不再声明「下层失败上层不跑」（实际无 short-circuit）；`equivalence` 按其真实身份描述为「共享类型比较工具 + 仅测试使用的证明入口」。本行只作已处置登记，不再指向旧行范围 |
| F5 | `docs/src/rfc/index.md` | `:79` 把 RFC-026a 放在"已接受RFC"表格里但状态列写"审核中RFC"；`:48-49` 的"审核中RFC"小节只列 032 和 027a，漏 026a。与 `TRACKING.md` 的 3 条 review 不一致 |
| F6 | `tools/cargo-dist/`（`dist.exe` 21,108,736 字节）与 `benches/shootout/out/`（8 个二进制） | **均未被 git 追踪**（`git ls-files` 返回空），被 `.gitignore` 排除。**不是问题**，仅记录以免后续审计误判为"提交了二进制" |
| F7 | `tools/code-tables/src/lib.rs:66-78` | **已落地（a2e570c，P10 S6.2）**。`extract_code_from_entry_line` 是**行首前缀匹配器**（`trim_start().strip_prefix("(\"")` 取到下一个引号），依赖 `("E1001", ...)` 元组语法，**不是 parser**。它的架构（`parse` + `validate` + build.rs 门禁 + `--fix` 治愈）值得复用到 opcode 表，但**提取器需按 opcode 形态重写（约 30 行）**。归属 06-cleanup-inventory.md 的后续工作或独立 RFC |
| F8 | `src/backends/common/opcode.rs` 的门禁缺口 | **已落地（a2e570c，P10 S6.2）**。80 个常量、0 重复、范围 `0x00..0xE2`（span 227，**144 个空洞**）。同一份 opcode 事实曾被表达 **5 处**（2026-11-28 收敛为 `OPCODE_INFO` 单表）：`BytecodeInstr::opcode()`(`bytecode.rs:558-646`)/ `size()`(`649-803`)/ `opcode::opcode_name()`(`opcode.rs:120-206`)/ 解码 match(`bytecode.rs:978-2302`)/ 48 个 `translate_*`(`translator.rs:676-1577`)。**编译器只强制其中 2 处**（`backends/.../executor/debug.rs:194` 分派表 + 各 `ops/*.rs` 族函数的穷尽 match），`opcode()` / `size()` / 解码臂 / 编码器漏一处**只有跑 `.42` 产物才炸**。`size()` 表(649-803)的注释自述与实际编码不符（`bytecode.rs:2181-2182`），且**无系统性对拍测试**（现已补 80 项满覆盖对拍）。运算符语义在此也走第三套平行枚举（`BinaryOp`/`UnaryOp`/`CompareOp`，`bytecode.rs:70/97/106`，`Rem`/`Xor`/`Sar` 又一套命名），随 opcode 生成期门禁一并收口。词表目标位置为 `middle/bytecode/opcode.rs`（随字节码域合并迁移，消除 L3→L4 反向，见 01） |

### F2 判定：`orchestrator.rs` wasm 属性可达性（2026-10-18 判定，不含清理）

**判定面**＝wasm 生产构建（`wasm-pack` 打的 shim crate，见 F2 行）；**判定 revision** `b5e68b3c9`。
本节只登记判定结论，不产生任何清理承诺（清理归 P10 / D35）。

#### 一、计数口径（现树重取）

```console
$ grep -c '#\[cfg(target_arch = "wasm32")\]' src/frontend/module/orchestrator.rs
4
$ grep -c '#\[cfg(not(target_arch = "wasm32"))\]' src/frontend/module/orchestrator.rs
6
```

- 现树 `orchestrator.rs` 共 **10 条** wasm 属性 ＝ 4 正（`target_arch = "wasm32"`）+ 6 反（`not(...)`）。
- 口径 ＝ **同一行内的 `#[cfg(...)]` 属性文本**，正反都计（这也正是 02 的「12 个」所用口径）；运行期宏 `cfg!(...)` 不计——全仓 `git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs'` 零命中。
- 「12 个」不是误差，是**旧 revision 的事实**：`544695ea9`（RFC-039 设计文档首次落库）当时 5 正 + 7 反 ＝ 12：

```console
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]'
5
$ git show 544695ea9:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]'
7
```

- 差异来源是**一对属性整对迁出**：`6ec330d22`（WBS 4.2.2，`check_project` 瘦身为 `Program` 构造器，该提交对 `orchestrator.rs` 净删 252 行）把 `role_context` 连同它的 `not(wasm32)` 实现与 `wasm32` 桩**迁到** `src/driver/helpers.rs:360/394`——`orchestrator.rs` 因此从 12 降到 10，机制本身没消失。
- 逐 revision 复核（本次实际执行；下为摘录，`6ec330d22` 是新旧分界）：

```console
$ for rev in $(git log --format=%h -20 -- src/frontend/module/orchestrator.rs); do
    pos=$(git show $rev:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(target_arch = "wasm32")\]')
    neg=$(git show $rev:src/frontend/module/orchestrator.rs | grep -c '#\[cfg(not(target_arch = "wasm32"))\]')
    echo "$rev pos=$pos neg=$neg total=$((pos+neg))"
  done
… b8b3cc3f6 pos=4 neg=6 total=10   # 现 HEAD 侧
… 6ec330d22 pos=4 neg=6 total=10
… 5ba52eafb pos=5 neg=7 total=12   # 更早
```

#### 二、三问口径（不拆开就会把承重臂误判为死代码）

1. **编译期存在性**——该 target 下这个臂是否参与编译；
2. **运行期可达性**——该 target 下是否存在从 playground 入口出发的调用链；
3. **删除代价**——删掉它是否破坏该 target 的编译（调用点是否同样带门控）。

#### 三、判定起点（playground 入口与阶段表）

- 入口：`wasm/src/lib.rs`（现 152 行）`run_code:122` / `test_compile:71` → `compile_playground:84` → `Driver::run(Program { kind: WasmPlayground })`；
  `test_compiler:26` → `Compiler::new()`（`src/frontend/compiler.rs:45`，只构造 `Pipeline`，不触 orchestrator）；`test_smt:36` → `default_solver()`。
- **`WasmPlayground` 走 `SINGLE_FILE_STAGES`**（`src/driver/program.rs:51-58`；`:135` 处 `SingleFile | WasmPlayground` 同表）：Parsing / Typecheck / DeadCodeAnalysis /
  ProofExecution / IrGeneration / Monomorphization——**不含** VendorConsistency / Discovery / Registry / RoleClassification / GlobalSlotAlloc / Linking。

#### 四、逐条判定（现树 10 条）

| # | 位置（`orchestrator.rs`） | 门控对象 | wasm 构建中编译 | playground 运行期可达 | 删除代价（调用点是否门控） |
| --- | --- | --- | --- | --- | --- |
| 1 | `:271` 正 | `ensure_vendor_consistency`（`:267`）的 wasm 臂（`Ok(None)`） | 是 | **否**：唯一调用点 `src/driver/arms.rs:1195`（VendorConsistency 臂）不在 playground 阶段表 | 高：`arms.rs:1195` 无门控，单独删臂 ⇒ wasm 编译失败 |
| 2 | `:418` 正 | `discover_with_used`（`:400`）的 wasm 臂（`lock_versions` 置空） | 是 | **否**：调用点 `arms.rs:1221`（Discovery 臂）、`src/driver/helpers.rs:686`（Check 形态引用池 `collect_package_refs`，仅 `arms.rs:521` 的 Check 分支调用） | 高：同上 |
| 3 | `:655` 正 | `member_context` 的 wasm 桩（`:656-659`） | 是 | **否**：唯一调用点 `:404`（在 #2 的函数体内） | 高：`:404` 无门控 |
| 4 | `:753` 正 | `dep_import_surface` 的 wasm 桩（`:754-756`） | 是 | **否**：调用点 `:671`（`resolve_in_package_root`）与 `:813`（`resolve_in_vendor_with_lock`），根在 `:468` 的 `resolve_module_path`（`discover_with_used` 的 BFS 内） | 高：同上 |
| 5 | `:41` 反 | `use crate::package::manifest::PackageManifest;` | 否（不参与 wasm 构建） | 不适用 | native 承重：被 `:678` / `:747` 使用 |
| 6 | `:276` 反 | `ensure_vendor_consistency` 的 native 臂 | 否 | 不适用 | native 承重：VendorConsistency 在 `program.rs:61/98/113` 三条表内 |
| 7 | `:413` 反 | `discover_with_used` 的 native 臂（lock 读取） | 否 | 不适用 | native 承重：Discovery 在 `program.rs:62/99/114` |
| 8 | `:607` 反 | native `member_context`（工作空间解析） | 否 | 不适用 | native 承重：调用点 `:404` |
| 9 | `:677` 反 | `resolve_in_package_root` 的 manifest 名读取 | 否 | 不适用 | native 承重：`:544/:547` ← `:468` |
| 10 | `:745` 反 | native `dep_import_surface` | 否 | 不适用 | native 承重：`:671` / `:813` |

#### 五、结论

1. **4 条 wasm 臂在 playground 场景运行期不可达**（#1-#4，证据＝阶段表不含其唯一调用点所在阶段），但它们**编译期承重**。按 D35 字面「删不可达者」直接执行会编译不过——可行形态是「把整条 project-mode 子树（`orchestrator.rs` 的发现/解析函数 + driver 的 VendorConsistency/Discovery 两臂 + `helpers.rs` 的引用池集合）在 wasm32 上门控」；实得收益 0.09%、上限 0.42%，量测见「六」。
2. **6 条 `not(wasm32)` 臂在 playground 构建中不存在**（编译期排除），native 侧全部承重（MultiFile / Check / Lsp 三条阶段表）。「playground 不可达 ⇒ 删」对它**不适用**：按该口径删会直接破坏 CLI/LSP。
3. ⇒ 本目录**没有「可直接删除且低风险」的项**；F2 的清理收益只落在「wasm 产物是否因此变小」上，该项已量测为上限 0.42%（见「六」）。

#### 六、量测（2026-11-30；判定面 = 交付给文档站的 wasm 产物）

1. **门控收益上限 0.42%**：release 交付产物 `yaoxiang_wasm.wasm` 24,139,651 字节（`cargo build --manifest-path wasm/Cargo.toml --target wasm32-unknown-unknown --release`，含 Z3）。可门控面的全部字节 ≈ 100 KB：`frontend::module` 62,107（55 个函数）+ `driver::arms::Driver::linking` 33,388 + 其余 project 臂数 KB；只门控 `orchestrator.rs` 的发现/解析族实得 21,950（17 个函数，**0.09%**）。`registry` 22,273 / `symbol` 4,108 / `resolver` 1,573 / `roles` 504 由 typechecker 承重，不可门控。
2. **不可达者已被整程序优化删除**：交付产物里 `compile_project`、`check_project`、`analyze_source_in_project`、`compile_embedded_module`、`parse_file`、`extract_module_info`、`ensure_vendor_consistency`、`check_vendor_lock_consistency`、`member_context`、`dep_import_surface`、`resolve_module_path` 全部零命中；`lsp` / `package` / `repl` 整棵与 `std::fs` 均为 0 字节——`lto = true` + `codegen-units = 1` 已按可达性裁剪。
3. **方法**：同一 revision 以 `CARGO_PROFILE_RELEASE_STRIP=false` 重建（30,363,535 字节，多出的是 name 段），解析 name 段把每个函数体字节归到函数名；两版 code 段函数体合计 22,455,849 / 22,456,012 字节（差 163 字节、1 个函数），故归属对交付产物成立。
4. **规模画像**（供后续体积任务取用）：`yaoxiang` 3,365,487 字节（13.9%）、`core` 2,867,696、`alloc` 510,759、`std` 487,576、`wasm-bindgen` describe 桩 107,103；`wasm-opt` 未启用（`wasm/Cargo.toml` 的 `[package.metadata.wasm-pack.profile.release] wasm-opt = false`）。24 MB 里 project-mode 不足半个百分点，体积问题不在这条子树上。
5. **仍未核实（唯一残留项）**：仓库外消费者——根 crate 未设 `publish = false`，第三方把主 crate 编到 `wasm32-unknown-unknown` 并调用 project-mode API 时，拿到的是一批静默降级的桩（`ensure_vendor_consistency` 返回 `Ok(None)`、`discover_with_used` 的锁版本为空）。这是「静默降级 vs 编译错误」的唯一现实差异面，也是门控在体积之外仅剩的理由；该面没有已知消费者，故保留现状、不门控（2026-11-30 结案）。
6. **native 侧「承重」＝ 静态调用链 + 阶段表**：本判定不产生代码改动，因此没有门控后的端到端验证需求。

#### 七、附：仓库级计数复核（同一 revision）

```console
$ git grep -l wasm32 b5e68b3c9 -- '*.rs' | wc -l
30        # 含 wasm/ shim crate
$ git grep -l wasm32 b5e68b3c9 -- 'src/*.rs' | wc -l
29
$ git grep -lE '#\[cfg\([^]]*wasm32' b5e68b3c9 -- 'src/*.rs' | wc -l
22        # 带实际 cfg 属性
$ git grep -rn 'cfg!(target_arch' b5e68b3c9 -- '*.rs' | wc -l
0         # 无运行期 cfg! 口径
```

`02` 的「wasm 现状」与 F2 行同口径：现树 **29** 个文件出现 `wasm32` 字面量 / **22** 个带实际 `#[cfg(...)]` 属性 / **7** 个仅文档提及；`orchestrator.rs` **16** 处 = **10** 条属性（4 正 + 6 反）+ 6 处注释（仅提及的 7 个：`src/driver/arms.rs`、`src/frontend/core/typecheck/proof/smt/backend.rs`、`src/frontend/core/typecheck/proof/smt/mod.rs`、`src/frontend/core/typecheck/proof/smt/tests/feature_gate.rs`、`src/frontend/module/roles.rs`、`src/tests/mod.rs`、`src/util/wasm_z3_shims.rs`）。

## G. 门禁与判据发现登记（2026-10-06 起随各阶段施工续登）

`scripts/ci/check-concepts.py`（[09](09-execution-wbs.md) §P0 0.2.1，禁令一 A/B/C/D）于 2026-10-06 首跑。按"门禁只报疑似、由人裁决"的分工（[08](08-maintenance-mechanism.md) §已知局限），本节登记裁决结果与处置归属。未展开的命中（判据 A 违规层 25 对、判据 B 全部疑似项）随对应阶段施工时逐对复核。

| # | 对象 | 裁决 | 处置归属 |
| --- | --- | --- | --- |
| G1 | `ValueType` × `RuntimeValue`（`backends/common/value.rs:86` × `:236`，J=0.95） | **合法结构，不是平行表示**：值 / 类型标签对，由穷举 `value_type()`（`value.rs:326-369`）保持 1:1，漏改臂即编译失败。但 `ValueType` 的外部消费实质只剩 std/os/fs/net 报错路径的 `{:?}` 格式化与 `executor.rs:410` 恒置 `Void`，21 变体远超实际需求 | P10 S5 瘦身候选：降 `pub(crate)` 并评估裁剪；S5 施工时连同 `AsyncValue.value_type` 字段（`value.rs:217`）的必要性一并裁决 |
| G2 | 双 `ConstValue`（判据 A，J=0.56） | **真阳性**，含 f32/f64 位宽不一致与 `kind()` 活 `todo!()` | 已落 E7 |
| G3 | 类型名的字符串分派 11 处（判据 D 真阳性） | **真阳性，同一根因**：内置容器名无单一权威识别点。清单：`"List" \| "Vec" \| "Array"` ×4（`inference/existential.rs:120`、`inference/expressions.rs:2921`、`ir_gen.rs:4826`、`ir_gen.rs:4652`）、`"String" \| "Bytes"` ×4（`inference/expressions.rs:1738`、`eval/normalizer.rs:230`、`trait_data.rs:180`、`ir_gen.rs:62`）、`eval/const_eval.rs:498-511` 大小表（含 `"Uint"` 死臂）、`middle/passes/codegen/bytecode.rs:744-756` `to_type_id`（`"Set" => 25` 与 #300 决策 4 矛盾）、`trait_data.rs:187` 的 `"Clone" \| "Dup"` | **P6 扩展核实项**：这些点在 typecheck / eval / middle 侧，不在 03 §5.4 的 parser 数据流覆盖范围内；P6 施工时按 03 §5.3 的同一原则（`NameKind` 一次定死、match 臂不再做字符串比较）一并处置。副本表已同步更正为七处（03 §2.3） |
| G4 | 判据 D 误报 4 处 | **合法查找 / 分派表，非弥合**：`package/build/requirements.rs:17-25` 工具安装指引、`package/vendor/mod.rs:134-139` 构建结果显示名、`repl/mod.rs:241-396` REPL 命令别名（8 臂，用户界面别名属正当 UX）、`util/diagnostic/mod.rs:462-468` `parse_runtime_mode`（带注释的历史别名，单一边界点） | P9 转硬时逐处加 `// reason:` 豁免；豁免数量随门禁报告过目 |
| G5 | `ReleasePlan.drops` span 键失配（P2 2.4.4 判据实测，非 P0 命中） | **真阳性，契约缺陷——D20 预言实证**：ownership 按「最后使用**表达式** span」记键（`ownership.rs:2574 build_release_plan`），`ir_gen.rs:1956` 按「**语句** span」查表，表达式级键永不命中——全语料实测 **168 文件 / 373 键** 未被消费，Drop 静默丢失（逐案证据见 `src/middle/core/tests/release_plan_spans.rs` 文件头） | **P4/D20**（Span 键 → PlanId，行为面约 168 文件，须等 C2 判据与语料差分就位）；判据 `test_release_plan_spans_consumed` 红态常驻（`#[ignore]`），D20 落地移除即转绿 |
| G6 | IR 元数据三缺陷（P2 2.1.2 判据 `verify_loose` 语料跑绿过程实测，D38 预言兑现） | **真阳性×3，全部随 2.1 修复**（语料差分基线自比零差分证行为等价）：① 方法 IR 的 locals 表截断至参数数（`ir_gen.rs` 原 `take_cur_locals(param_types.len())`）——local_count 低估，运行时靠 `Frame::set_slot` 越界 resize（`frames.rs:103-105`）静默容错；② lambda / curry 中间层 / 函数路径的无注解参数被 `filter_map` 丢弃（三处），params 长度与帧布局错位——对齐 method 路径既有惯例填 `Int(64)` 占位；③ match 结果槽依赖帧隐式 Void 预初始化（末臂守卫失败的容错落点在 CFG 上有无定义路径）——`generate_match_expr_ir` 入口显式预置 Void | 已修复（2.1 同批）。**判定面收窄登记**（verify.rs 文件头为权威）：temp 槽支配性不查（Void 预初始化是帧语义，ir_gen 有意依赖）；类型一致的可信源收窄为参数槽签名 + 常量（ir_gen 从不写 `LocalSlot.ty`，全表占位 `Int(64)`——完整判定面归 P7 值表 04 §262）；`init_locals` 是 #368 调试视角表非分配上限，init 的 Local 越界不查 |

## H. 巨函数清单（发版前审计口径，2026-10-16 起）

> 口径（2026-10-16 `/pre-release-audit` 定）：函数跨度 > 150 行是**初筛阈值**，不是「逐个报告」
> 的命令——全列会把清单变成行数堆砌，把本次新增信号淹没在存量里。报告条目必须含三个数：
> **宿主行数 / 本次插入行数 / 插入前行数**。分两类：**A. 既有巨函数被插分支**（>150 行且本次
> 插入 >50 行）；**B. 本次新增的大函数**（几乎全新且 >100 行）。下表行号取自审计 revision
> `1935aab53`（`v0.8.4..1935aab53` 范围）。

### A. 既有巨函数被插分支

| 函数 | 位置 | 宿主行数 | 本次插入 | 插入前 |
| --- | --- | --- | --- | --- |
| `infer_call_expr` | `src/frontend/core/typecheck/inference/expressions.rs:4045` | 1594 | 358 | 1236 |
| `generate_call_expr_ir` | `src/middle/core/ir_gen.rs:7694` | 813 | 171 | 642 |

### B. 本次新增的大函数

| 函数 | 位置 | 行数 | 本次新增 |
| --- | --- | --- | --- |
| `push_joined`（局部 helper） | `src/frontend/core/types/mono.rs:603` | 180 | 177 |
| `consumer_stage_skipped` | `src/driver/obligations.rs:650` | 122 | 122 |
| `push_children` | `src/middle/passes/mono/instance.rs:191` | 159 | 130 |
| `local_count_of` | `src/backends/interpreter/executor/executor.rs:321` | 130 | 107 |

**不在清单内的既有巨函数**（本次插入 ≤ 4 行，只登记不处置）：`infer_expr`（`expressions.rs:2999`，
955 行）、`collect_function_signature`（`checker.rs:1738`，669 行）、`check_module_impl`
（`checker.rs:1153`，441 行）、`generate_local_stmt_ir`（`ir_gen.rs:3265`，368 行）等。

### 处置取向

- **A 类**：随 `infer_call_expr` / `generate_call_expr_ir` 的后续拆分任务一并消解——两者是仓库里
  最重的宿主，本次命名实参改造把 358 行插进了前者。
- **B 类**：`push_joined` 是 `Task` 工作列表式类型格式化的**局部** helper（其宿主才是那 180 行
  新增），与 `mono.rs:123 increment_level_string`（174 行，做层级名改写）**职责不同、不构成重复，
  不要合并**；`consumer_stage_skipped` 与 `local_count_of` 可独立拆分。

## 关键决策与理由

授权是"允许彻底删除"，但本文对若干项给出**不同建议**：

| 类别 | 处置 | 理由 |
| --- | --- | --- |
| **纯占位**（无断言、无实现的骨架） | **删** | B1（415 行）、B3（dispatch 链）、B6（96 行）、B7（空函数）、C6（14 行）、E1（空目录） |
| **空头设计文档** | **删或重写** | C1、C2 删除后重写为指向实际实现；C3 改写边界表；**必须同步清理 `config.js`**（E6）——**已落地（caebf3f）** |
| **状态与实现不符的 RFC** | **改状态** | C4（RFC-018）移回 `draft` 或补 `impl_status: 'not-started'`；C5（RFC-028）补 `impl_status: 'not-started'`。**不删**——设计本身可能有价值，问题是状态标记失真。**C4/C5 均已落地（444a9771a）** |
| **有真实断言的孤儿测试** | **复活，不是删除** | 合计 **1005 行 / 78 个测试**：lexer 629 行 / 55 个 + 藏在活目录里的 311 行 / 16 个（`precedence_inline` / `overload_inline` / `json`）+ `package/template/tests/` 65 行 / 7 个。**复活成本是一行 `mod` 声明，价值是让 CI 重新获得这些覆盖**。删除它们是净损失 |
| **零调用但语义重要的 `pub` 项** | **降可见性而非删除** | B2（`TypeSystem`）、B4（`check_type_equivalence`）——移到 `pub(crate)` 让编译器指认，或补实现。**B4 的 `is_subtype` 必须保留**。处置结果：B2 收窄后编译器指出 never used，无剩余语义价值 ⇒ 删除（1d0b767）；B4 收窄后同样被指认，按「语义重要」保留并显式标注（1d0b767） |
| **产不出值的 opcode / 指令** | **补构造点或删 opcode** | B8（`TailCall`）、B9（`Switch`，opcode 往返测试已以 `WHITELIST=["SWITCH"]` 显式登记）。B10 已按 D33 修复完成（2026-11-14：`opcode()` 区分 `op` 字段 + 专用码 `I64_NOT`，见任务 3.20.29 的提交信息），移出本待办。剩余项三选一，不能维持现状；D32/D33/D34 已裁决，随 `.42` 升版一并处理 |
| **数据丢失缺陷** | ~~独立 issue~~ **P7 批 e（D52）** | E 节两处真丢失 + 一处误报（`exception_handlers` 为死字段，**已删除（6753bbe，P10 S6.1）**） |
| **无模块身份但有效** | **改造不删除** | F1（`semantic_tokens.rs`）改 `include!` → 真 `mod`（见 `02`） |
| **需要决策的** | **列为开放问题** | F2 的 wasm32 清理登记为 [09](09-execution-wbs.md) §P10 **S7**（wasm32 门控 project-mode 子树，2026-10-18 用户裁决 B），2026-11-30 量测结案为**不实施**（收益上限 0.42%，不抵 31 处调用点加 cfg 的代价；三条未核实已补齐，见「F2 判定」§六）；层序修正会暴露新诊断 |

### 未采纳的方向

- **全部按"彻底删除"处理，孤儿测试也删**——1005 行有真实断言的测试是资产。删除成本是一行 `mod` 声明，收益是 CI 重新获得覆盖。授权是"可以删"，不是"应该删"。
- **只加门禁不动代码**——门禁能防退化，但 B1 的 415 行、dispatch 链、96 行死阶梯**已经存在**，门禁只会把它们冻结在基线上。
- **保留 RFC-018 / RFC-028 的 `accepted` 状态只补文档**——`rfc/index.md:131` 定义"已接受 = 进入实现阶段"，读者会合理假设已有实现。`TRACKING.md` 已有 `impl_status` 字段的先例（5 份 RFC 在用），补字段的成本远低于状态失真的代价。

## 实施要点

**本文不需要等价性判据**（属于 [C6 纯删除类别](07-equivalence-oracle.md)），但**仍需逐项确认无引用**。在 RFC-039 的全局阶段序列中，S1 对应 P1，S2-S6 对应 P10。

| 阶段 | 内容 | 验收 |
| --- | --- | --- |
| S1 | 复活有断言的孤儿测试（**1005 行 / 78 个测试**） | `cargo test` 中 lexer / pratt / passes / emitter / template 五个模块的测试数上升；**预期会暴露真实缺陷**（`literals.rs` 的溢出路径、`\x`/`\u` 非法转义此前从未被测过），需预留修复时间 |
| S2 | 删纯占位死代码（B1/B3/B6/B7 随 05 收口/C6/E1） | `cargo test` 通过；`cargo clippy -D warnings` 无新增警告 |
| S3 | 空头设计文档处置（C1-C3 + E6 同步清理 `config.js`） | 文档站构建无 404；`scripts/ci/check-docs-truth.py` 通过 |
| S4 | RFC 状态修正（C4/C5/F3——`TRACKING.md` 加「实现状态」列） | `python scripts/rfc/check_tracking.py` 通过（`TRACKING.md` 会自动重新生成，**不手改**） |
| S5 | `pub` 项降可见性（B2/B4） | 编译器能指出真正的死代码 |
| S6 | opcode 产不出值项决策落地（B8/B9/F8 待做，按 D32/D33/D34 执行；**B10 已完成**） | 删 `Switch` / `TailCall` 死路径；F8 门禁落地；B10 已完成（2026-11-14，WBS 3.20.29：`opcode()` 区分 `op` 字段 + 专用码 `I64_NOT`，见任务 3.20.29 的提交信息） |
| S7 | `include!` 改造（F1，施工步骤归 [09](09-execution-wbs.md) §P5 5.1）+ 层序修正（F4，归 P4 的 4.4.1） | 见 `02-stage-contract.md` |

**S1 必须最先做，且必须预留缺陷修复时间。** 它的价值不是"清理"，而是**让 CI 重新获得 1005 行 / 78 个从未运行过的测试**——在此之前，任何关于测试覆盖率的判断都建立在虚假数字上。

## 已知局限与风险

- **S1 会暴露真实缺陷**。`literals.rs` 的四个基数扫描器有 4 处同构的"溢出后继续消费但不报错"分支、`scan_leading_dot` 整个函数、`\x`/`\u` 非法转义路径，全部从未被测试。复活测试后大概率需要修复代码，这会推迟后续重构。
- **B9/B10 涉及语言行为决策**。`Switch` 与 `UnaryOp::Not` 是"补构造点"还是"删 opcode"，需要考虑是否属于已发布语料依赖的表面。
- **C1-C3 删除后，跨文件分析的能力文档会短暂缺位**，直到 `check/cross-file-analysis.md` 被重写为指向 `src/frontend/module/` 的实际架构。
- **可达性分析只能发现"不可达"，不能发现"可达但无意义"**。形态 2 之外的判断必须逐项人工进行，且**本清单不构成穷尽证明**。
- **`pub` 项在 Rust 中不触发 `dead_code` 警告**，因此零调用的 `pub` 类型（B2、B4）不会被编译器自动发现，只能靠搜索。
- **删除 RFC-023 的半截残留**（B1）能兑现"闭包已从语言中删除"这个决策；**修正状态失真**（C4/C5/F3）能让 `TRACKING.md` 恢复参考价值。

> **本节原列的开放问题已全部裁决。** 逐条决定见 [RFC-039 决议登记](../../rfc/accepted/039-compiler-architecture.md)（D1–D50）。**本文不留任何待定项。**
>
## 参见

- [RFC-023 闭包捕获模型（已废弃）](../../rfc/deprecated/023-closure-capture-model.md) — B1 残留的来源决策
- [RFC-027 编译期求值与类型](../../rfc/accepted/027-compile-time-evaluation-types.md) — B3 未接线的 `§4.1` 运行时检查插入
- [RFC-018 LLVM AOT](../../rfc/accepted/018-llvm-aot-compiler.md) — C4
- [RFC-028 JIT 编译器（草案）](../../rfc/draft/028-jit-compiler.md) — C5
- [RFC-029a 模块缓存与增量重编译（草案）](../../rfc/draft/029a-module-cache-incremental.md) — C1/C6 的正式载体
- [RFC-039 编译器功能路由目录设计](../../rfc/accepted/039-compiler-architecture.md) — 上位总纲
- [重构等价性判据](07-equivalence-oracle.md) — C6 类别的判据要求
- `src/frontend/core/typecheck/layers/README.md` — 证明层的实际调用序与 `equivalence` 的真实身份（F4 已处置）
- `build.rs:19-55` — 本仓库生成期门禁的范例
