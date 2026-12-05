# 功能路由与目录职责

> 本文回答「加一个特性要改哪些地方」。内容按仓库**当前**目录与门禁写；不含施工计划、历史映射或已废弃方案。
> 四层模型、阶段契约与判据分级见 [RFC-039](../../rfc/accepted/039-compiler-architecture.md)。

## 依赖方向

| 规则 | 检查 |
| --- | --- |
| 依赖只向下：L1 → L2/L3/L4，L2 → 数据域，L3 → 数据域，L4 独立 | `scripts/ci/check-boundary.py` |
| L2（lexer/parser）不得 `use` L3/L4 | `check-boundary.py` B2 |
| L3/L4 不得 `use` L2 的 lexer/parser | `check-boundary.py` B3 |
| 禁止 `include!` | `check-boundary.py` B1 |
| opcode 常量只在 `src/middle/bytecode/opcode.rs` 定义 | `check-boundary.py` B5 |
| 外围工具（formatter / lsp / repl / package / util）只消费 L1–L4 的 `pub` API | `check-boundary.py` |
| 跨层 `pub(crate)` 泄漏只减不增 | `check-boundary.py` 基线 |

L2 对 L3 的合法接口是**注入**：parser 只依赖 `parser/probe.rs` 的 `TypeEnvProbe` trait，实现由 L3 在入口处提供。

## 目录职责

| 目录 | 职责 | 不放什么 |
| --- | --- | --- |
| `src/ast/` | 唯一 AST 与语法类型载体；L2 构造、L3 消费 | 类型检查、求值、IR |
| `src/driver/` | L1：`Stage` / `Program` / `Driver` / 义务结算 / 诊断聚合 | 具体语言语义 |
| `src/frontend/core/lexer/` | 词法：token、字面量、span | 语法结构、类型 |
| `src/frontend/core/parser/` | 语法：Pratt 表达式、语句/声明、错误恢复、`Type` 语法 | 类型检查、名字解析 |
| `src/frontend/core/types/` | `MonoType` 工作表示、替换/求解、常量求值、类型表 | parser/AST 构造 |
| `src/frontend/core/sema/` | 类型检查、推断、检查器、精化/终止/所有权层、证明 | IR 构造 |
| `src/frontend/module/` | 模块发现、注册表、角色分类、导入导出解析 | 类型语义 |
| `src/middle/ir/` | SSA IR 定义、校验器、快照 | AST 语义 |
| `src/middle/lower/` | AST → ModuleIR 的唯一构造路径 | 类型检查 |
| `src/middle/passes/` | 单态化、DCE、codegen | IR 定义 |
| `src/middle/bytecode/` | 字节码格式、opcode 表、`.42` 序列化 | 执行策略 |
| `src/backends/` | 解释器、运行时、FFI | 编译期语义 |
| `src/std/` | 标准库源码与接口表 | 编译器内部表示 |
| `src/util/` | 诊断码表、诊断发射、日志等公共设施 | 编译阶段逻辑 |
| `src/lsp/`, `src/formatter/`, `src/repl/`, `src/package/` | 外围工具 | 编译阶段实现 |
| `tools/` | 独立门禁/生成工具（type-tables、code-tables 等） | 编译器运行时 |

## 功能路由表

| 要加/改的东西 | 主改点 | 连带改点 | 判据 |
| --- | --- | --- | --- |
| 一个运算符或优先级 | `parser/pratt/precedence.rs` 单表 | lexer token、`ast::BinOp`、SPEC、`parser/tests/associativity.rs` | C5（快照 + 诊断 + 行为） |
| 一种字面量 | `lexer/literals.rs` 与 token | parser 消费点、诊断码、语料 | C5 |
| 一个语法结构 | `parser/statements/` 或 `pratt/` | `ast` 节点、`sema` 消费、formatter、LSP 语法树 | C5 |
| 一个类型形式 | `ast::Type` + `parser` 类型语法 | `types/lower.rs`（→ `MonoType`）、`sema`、`03` | C3 或 C5 |
| 类型检查规则 | `sema/inference/` 或 `sema/checker/` | `MonoType`、诊断码、直驱测试 | C3/C4 |
| 一个诊断码 | `src/util/diagnostic/codes/` | `locales/*.json`、RFC-013、生成页、测试断言 | 按 RFC-013 |
| 一个编译阶段或阶段次序 | `driver/stage.rs` + `driver/arms.rs` | `Driver` 穷尽 match、义务账本、`02` | C2 |
| 一条跨阶段义务 | `TypeCheckResult` + `driver/obligations.rs` + `02` 义务字段表 | 交付点 `driver/arms.rs`、消费点、`check-obligations.py` | C2 |
| IR 指令/结构 | `middle/ir/ir.rs` | `lower`、`codegen`、`verify`、快照 | C4 |
| 字节码格式字段 | `middle/bytecode/file.rs` | `codegen`、解释器、`.42` 版本 | C4 |
| 标准库函数 | `src/std/` 源码 + `std/yx_sources.rs` | 接口表、文档、语料 | 行为测试 |
| LSP 能力 | `src/lsp/` | `DriverOutcome.semantic_db`、`02 §4.6` | 直驱测试 |
| 一个门禁/生成器 | `scripts/ci/` 或 `tools/` | CI、02/07 的判据文字 | 门禁自检 |

## 扩展检查清单

- 新概念先证明不能由既有概念 + 参数表达（coding-rules 禁令一）。
- 同一行为不得出现第二份实现或第二套同义表；已有平行表示时先收敛再加功能。
- 跨层新增数据流时，问「谁产出、谁消费、消费在哪一层」；产出而无消费者就是义务或死字段。
- 改表（错误码/opcode/类型/阶段）前先写权威源模块名；写不出就是没查。
- 新增测试按 [test-specification](../test-specification.md)；改 IR/语料行为同提交更新基线。
- 文档只写当前事实；设计理由与被否方案留在提交信息或讨论中。
