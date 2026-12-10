//! 中间表示层
//!
//! 编译器中间层，负责从AST到字节码的转换过程。
//!
//! ## 架构
//!
//! 采用三层清晰分层设计：
//!
//! 1. **bytecode/**: 字节码域（目录分层 6.7.1b）
//!    - opcode 词表、.42 容器格式与序列化、字节码 IR
//!
//! 2. **ir/**: IR 定义与规范化（目录分层 6.7.1c：`core/` 改名 `ir/`，目录名说明职责）
//!    - SSA IR 定义（指令 / 操作数 / 基本块 / 模块结构）
//!    - 规范化、verify
//!
//! 3. **lower/**: AST → IR lowering（迁入；`ir/ir_gen.rs` 已删除）
//!    - 生成器结构与构造、作用域/槽位、纯查询（`mod.rs` / `scope.rs` / `query.rs`）
//!    - 语句/循环、全局/模块装配/常量求值、柯里化与表达式（`stmt.rs` … `expr/`）
//!
//! 4. **passes/**: 编译器各个阶段
//!    - mono/: 泛型单态化
//!    - module/: 模块系统
//!    - codegen/: 代码生成
//!    - tests/: 统一测试套件
//!
//!    （生命周期检查不在 middle 层：RFC-009/009a 令牌生命期分析
//!    住 frontend/core/sema/layers/ownership.rs）
//!
//! 5. **对外接口**: 统一的API导出

#![allow(ambiguous_glob_reexports)]

// 字节码域（opcode 词表 + .42 容器/序列化 + 字节码 IR）
pub mod bytecode;

// 依赖类型核心（Π/Σ 核心，RFC-011c；位于前端语义与 IR 之间）
pub mod dep_core;

// 前端类型到依赖核心的迁移接口（A-05）
pub mod dep_bridge;

// 验证层原型（C-01/C-02/C-04；RFC-027b、设计纲要 §10.0 C 轨道）
pub mod verification;

// IR 定义与规范化（目录分层 6.7.1c：core/ → ir/）
pub mod ir;

// 编译器各个阶段
pub mod passes;

// AST → IR lowering（落成的家）
pub mod lower;

// 对外导出
pub use ir::ir::*;
pub use lower::{generate_ir, generate_ir_with_context, AstToIrGenerator};
pub use passes::codegen;
pub use passes::mono::*;

// 特别导出：monomorphize的实例化相关类型
pub use passes::mono::instance::*;
