---
title: 'check 命令设计文档'
description: 'yx check 的实际执行范围与实现位置'
---

# check 命令设计文档

`yx check` 是 YaoXiang 编译器的静态检查入口。它**不是**只做解析与类型检查的轻量路径：
一次 `check` 会跑完整前端与中端阶段表，只是不产出可执行产物。

## 入口

| 层     | 位置                                  | 关键符号                              |
| ------ | ------------------------------------- | ------------------------------------- |
| 编排   | `src/frontend/module/orchestrator.rs` | `check_project(entry, config)`        |
| 驱动   | `src/driver/program.rs`               | `ProgramKind::Check` → `CHECK_STAGES` |
| 驱动臂 | `src/driver/arms.rs`                  | 各阶段的 Check 形态                   |

`check_project` 构造 `Program { kind: Check }` 并跑一次 Driver；返回 `Vec<(文件, 诊断)>`，
发现文件即使无诊断也有条目。vendor / 发现 / 解析失败仍按 `OrchestratorError`
硬中止（4.10.1 的既有行为）。

## 实际阶段表

`CHECK_STAGES`（`src/driver/program.rs`）共 12 个阶段：

1. `VendorConsistency` — vendor 锁与工作空间一致性
2. `Discovery` — 沿 `use` 图重建单元集
3. `Parsing` — lex + parse
4. `Registry` — 模块注册
5. `RoleClassification` — 项目角色判定
6. `Typecheck` — 逐单元类型检查
7. `DeadCodeAnalysis` — 死代码分析（项目作用域）
8. `ProofExecution` — 编译期证明执行（RFC-027）
9. `GlobalSlotAlloc` — 全局槽位分配
10. `IrGeneration` — AST → ModuleIR（**仅驻内存**）
11. `Linking` — 纯合并
12. `Monomorphization` — 单态化（检查形态消费 IR）

**产物边界**：IR 在 `IrGeneration` 之后**不外发、不写盘、不产 `.42`、不生成快照**
（`DriverOutcome.module` 恒为 `None`）；`check` 成功即静默。

## 与其它命令的边界

| 命令                  | 做的事                                           | 与 check 的差别                             |
| --------------------- | ------------------------------------------------ | ------------------------------------------- |
| `yx check`            | 上面 12 个阶段                                   | 不产可执行产物；IR 只服务诊断与后续检查阶段 |
| `yx build` / `yx run` | 同一套阶段表 + 代码生成 + 后端                   | 产出 `.42` 并执行                           |
| `yx lsp`              | `ProgramKind::Lsp`：同一次编译产出诊断与语义数据 | 面向编辑器，诊断过滤到目标文件              |
| `yx format`           | 只做词法与格式                                   | 与 check 无共享阶段                         |

## 不存在的能力

下面这些**没有实现**，不要按旧文档假设它们存在：

- `--watch` 标志：`Check` 子命令只有 `paths` / `--exclude` 等参数，没有 watch。
- 增量检查：`CheckSession` / `ModuleDependencyGraph` / `ModuleCache` / `HotReloader` 全仓零命中；
  每次 `check` 都是全量一趟。
- 每个文件独立 `Compiler` 的跨文件分析：`check_single_module` 不存在；跨文件能力来自
  `src/frontend/module/` 的注册表与共享环境。

## 诊断与错误码

错误码体系、`Diagnostic` 数据结构与 Emitter 输出见[诊断系统](diagnostic-system.md)。
