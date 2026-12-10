//! 记录模式 IR 生成测试 — RFC-010b §结构体模式（`..` 略名 / 泛型记录模式）
//!
//! 判据（条款门）：RFC-010b 定案结构体模式 `..` 省略的字段**不读取**（只对写出的
//! 字段发 `LoadField`），泛型结构体模式的字段类型按 scrutinee 实参**代入**后再递归
//! 编译嵌套模式。两条都只有在 `compile_pattern` 真的按声明序取字段、并在下钻前
//! 完成类型替换时才成立——换一个不代入字段类型（或对省略字段发 LoadField）的实现，
//! 本文件两个测试分别转红。
//!
//! 落位说明（test-specification 规则 1.1）：`compile_pattern`（`lower/expr/`
//! `control.rs`）私有于生成器，测试走完整管线 parse → typecheck →
//! `AstToIrGenerator::generate_module_ir`（与 `lower/tests/pattern_range.rs` 同一驱动面）。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::ir::ir::Instruction;
use crate::middle::lower::AstToIrGenerator;

/// 跑完整管线生成模块 IR（script 模式顶层绑定与顶层语句都编译进 `init` 序列）。
fn generate_ir(source: &str) -> Vec<Instruction> {
    let tokens = tokenize(source).expect("tokenize failed");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(!parsed.has_errors, "parse failed: {:?}", parsed.errors);
    let mut checker = TypeChecker::new("record_pattern_test");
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

/// `LoadField` 的字段下标序列（出现序）。
fn loaded_field_indices(instructions: &[Instruction]) -> Vec<usize> {
    instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::LoadField { field, .. } => Some(*field),
            _ => None,
        })
        .collect()
}

#[test]
fn test_record_pattern_rest_loads_only_written_fields() {
    // Arrange：`Point { x, .. }` —— 只写 x，y 被 `..` 省略
    let source = r#"
Point: Type = { x: Int, y: Int }

r = match Point(1, 2) {
    Point { x, .. } -> x,
}
"#;

    // Act
    let instructions = generate_ir(source);

    // Assert：x 的字段位（0）被读取，省略的 y（字段位 1）不发射 LoadField
    let fields = loaded_field_indices(&instructions);
    assert!(
        fields.contains(&0),
        "the written field x (index 0) must be loaded, got field indices {fields:?} in:\n{instructions:?}"
    );
    assert!(
        !fields.contains(&1),
        "the omitted field y (index 1) must not be loaded, got field indices {fields:?} in:\n{instructions:?}"
    );
}

#[test]
fn test_generic_record_pattern_substitutes_field_type_for_nested_pattern() {
    // Arrange：`Pair { v: (a, b) }` 于 `Pair((Int, Int))`——外层字段类型是模板 `T`，
    // 必须按实参代入成元组类型，嵌套元组模式才能解析出元素类型
    let source = r#"
Pair: (T: Type) -> Type = { v: T }

p: Pair((Int, Int)) = Pair((1, 2))
r = match p {
    Pair { v: (a, b) } -> a,
}
"#;

    // Act
    let instructions = generate_ir(source);

    // Assert：元组第 2 个元素（字段位 1）被读取——只有字段类型已代入成
    // `Tuple(Int, Int)` 时才可能发射这条 LoadField
    let fields = loaded_field_indices(&instructions);
    assert!(
        fields.contains(&1),
        "substituted tuple field type must allow loading tuple element 1, got field indices {fields:?} in:\n{instructions:?}"
    );
}
