# sema/proof/ — 管道基础设施

**职责**：定义证明管道的共享类型——ProofResult 和 ProofContext。所有 layers/ 和 checker.rs 都使用这些类型。

**文件**：
- `verdict.rs` — ProofResult (Proved / Disproved(Model) / Unproven)
- `context.rs` — ProofContext（路径条件栈 + 假设集合 + 类型依赖图 + 类型环境引用）

**依赖**：types/（MonoType）, sema/environment（TypeEnvironment）

**被依赖**：sema/layers/*, sema/checker.rs, sema/passes/*

**规则**：
- `proof/` 只定义共享裁决/上下文类型与 SMT 求解基础设施（含基于 `ContentHash` 的跨进程持久化缓存），不包含业务检查逻辑
- `ProofContext` 是唯一的状态传递载体；所有消费层（`predicate` / `termination` / `ownership`）统一经 `proof/smt/translate.rs` 的单源排序推断与命令翻译进入 `with_shared_solver`
- 不依赖任何 layer，不依赖 passes，也不依赖 `middle/dep_core`（与 `middle/dep_core` TCB-0 内核严格解耦；内核侧经 `middle/verification` 单向桥接到 `proof::verdict::ProofResult` 与 `ErrorCodeDefinition::refinement_violated_with_counterexample`）
