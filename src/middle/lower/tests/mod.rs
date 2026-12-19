//! `middle/lower` 的单元测试 — 对应 `src/middle/lower/` 各单文件模块
//!
//! 按测试编写规范规则 1.1（单文件模块 → 父级 `tests/`）落位：
//! `query.rs`（纯查询族）的测试在 [`query`]。
//!
//! 文件 ↔ 被测源文件对应：
//! - `query.rs` — `super::super::query`（#403 类型域落点归一的 L3 第四门）
//! - `release.rs` — `super::super::release`（#591 值释放事实的 CFG 规划与插入）

mod budget;
mod constructor;
mod identity_keys;
mod lifecycle;
mod pattern_range;
mod query;
mod range_loop;
mod record_pattern;
mod regalloc;
mod release;
mod vec_append;
mod vec_loop;

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::ir::ir::{ConstValue, Instruction, Operand};
use crate::middle::lower::AstToIrGenerator;

/// 跑完整管线生成模块 IR，供 lowering 各文件的直驱测试共用。
pub(super) fn generate_ir(source: &str) -> Vec<Instruction> {
    let tokens = tokenize(source).expect("tokenize failed");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(!parsed.has_errors, "parse failed: {:?}", parsed.errors);
    let mut checker = TypeChecker::new("lower_loop_test");
    let type_result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    assert!(
        type_result.diagnostics.is_empty(),
        "typecheck failed: {:?}",
        type_result.diagnostics
    );
    let mut generator = AstToIrGenerator::new_with_type_result(
        &type_result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    );
    let module_ir = generator
        .generate_module_ir(&parsed.module)
        .expect("IR generation failed");
    module_ir.init
}

/// 判断指令流中是否包含指定的静态协议调用。
pub(super) fn contains_protocol_call(
    instructions: &[Instruction],
    name: &str,
) -> bool {
    instructions.iter().any(|instruction| {
        matches!(
            instruction,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(function)),
                ..
            } if function == name
        )
    })
}
