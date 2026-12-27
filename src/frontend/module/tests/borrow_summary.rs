//! 返回借用来源摘要测试 — RFC-009a §所有者、返回来源与字段访问路径。
//!
//! 覆盖直接参数、直接字段投影与复杂形态的保守 Unproven 收口。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::module::orchestrator::extract_module_info;
use crate::frontend::module::{AccessPath, FunctionBorrowSummary};

fn module_from_source(source: &str) -> crate::frontend::module::ModuleInfo {
    let tokens = tokenize(source).expect("borrow summary source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "borrow summary source must parse: {:?}",
        parsed.errors
    );
    extract_module_info(
        "borrow_summary",
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

#[test]
fn test_borrow_summary_direct_field_projection_records_index() {
    // Arrange
    let info = module_from_source(
        r#"Point: Type = { x: Int, y: Int }
get_x: (p: &Point) -> &Int = (p) => &p.x"#,
    );

    // Act
    let summary = info
        .exports
        .get("get_x")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(
            summary,
            Some(FunctionBorrowSummary::SharedParam(origin))
                if origin.param == 0 && origin.path == AccessPath(vec![0])
        ),
        "direct field projection must record parameter 0 and field index 0: {summary:?}"
    );
}

#[test]
fn test_borrow_summary_direct_parameter_survives_registry_export() {
    // Arrange
    let info = module_from_source(r#"identity: (p: &Int) -> &Int = (p) => p"#);
    let mut registry = crate::frontend::module::registry::ModuleRegistry::new();
    registry.register(info);

    // Act
    let summary = registry
        .get_exports("borrow_summary")
        .and_then(|exports| exports.get("identity"))
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::SharedParam(origin)) if origin.param == 0 && origin.path == AccessPath(Vec::new())),
        "direct parameter summary must survive registry export: {summary:?}"
    );
}

#[test]
fn test_borrow_summary_call_forwarding_is_unproven() {
    // Arrange
    let info = module_from_source(
        r#"Point: Type = { x: Int }
identity: (p: &Int) -> &Int = (p) => p
forward: (p: &Point) -> &Int = (p) => identity(&p.x)"#,
    );

    // Act
    let summary = info
        .exports
        .get("forward")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Unproven { .. })),
        "call forwarding must remain Unproven in the first slice: {summary:?}"
    );
}
