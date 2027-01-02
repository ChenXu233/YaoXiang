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

/// RFC-009a §返回来源：按值形参自身属于被调者，不得作为返回借用的根。
#[test]
fn test_borrow_summary_rejects_by_value_parameter_as_origin() {
    // Arrange
    let info =
        module_from_source("Point: Type = { x: Int }\nleak: (p: Point) -> &Int = (p) => &p.x");

    // Act
    let summary = info
        .exports
        .get("leak")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::LocalEscape { owner, .. }) if owner == "p"),
        "a by-value parameter dies at function exit, got {summary:?}"
    );
}

/// RFC-009a §返回来源：具名字段的每层投影使用所属声明的索引。
#[test]
fn test_borrow_summary_field_projection_respects_nested_indices() {
    // Arrange
    let info = module_from_source("Pair: Type = { first: Int, second: Int }\nOuter: Type = { tag: Int, pair: Pair }\nget: (p: &Outer) -> &Int = (p) => &p.pair.second");

    // Act
    let summary = info
        .exports
        .get("get")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Parameters(origins)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![1, 1]))),
        "nested fields must carry both indices, got {summary:?}"
    );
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
            Some(FunctionBorrowSummary::Parameters(origins))
                if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![0]))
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
        matches!(summary, Some(FunctionBorrowSummary::Parameters(origins)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(Vec::new()))),
        "direct parameter summary must survive registry export: {summary:?}"
    );
}

#[test]
fn test_borrow_summary_inline_anonymous_method_exports() {
    // Arrange
    let info = module_from_source(
        "Point: Type = { x: Int, get_x: ((self: &Point) -> &Int)[0] = (self) => &self.x, }",
    );

    // Act
    let summary = info
        .method_borrow_summaries
        .values()
        .next()
        .map(|(summary, _)| summary);

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Parameters(origins)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![0]))),
        "inline anonymous method summary must be exported: {summary:?}"
    );
}

#[test]
fn test_borrow_summary_external_bound_method_exports() {
    // Arrange
    let info = module_from_source(
        "Point: Type = { x: Int, get_x = get_impl[0], }\nget_impl: (p: &Point) -> &Int = (p) => &p.x",
    );

    // Act
    let summary = info
        .method_borrow_summaries
        .values()
        .next()
        .map(|(summary, _)| summary);

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Parameters(origins)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![0]))),
        "external-bound method summary must be exported: {summary:?}"
    );
}

#[test]
fn test_borrow_summary_external_binding_position_one_exports() {
    // Arrange
    let info = module_from_source(
        "Point: Type = { x: Int, get_x = get_impl[1], }\nget_impl: (tag: Int, p: &Point) -> &Int = (tag, p) => &p.x",
    );

    // Act
    let summary = info
        .method_borrow_summaries
        .values()
        .next()
        .map(|(summary, formals)| (summary, formals));

    // Assert
    assert!(
        matches!(summary, Some((FunctionBorrowSummary::Parameters(origins), formals)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![0])) && formals == &vec!["tag".to_string()]),
        "position-one external binding must remap origin and formals: {summary:?}"
    );
}

#[test]
fn test_borrow_summary_identical_overloads_export() {
    // Arrange
    let info = module_from_source(
        "Point: Type = { x: Int, y: Int }\nPoint.get_x: (self: &Point, scale: Int) -> &Int = (self, scale) => &self.x\nPoint.get_x: (self: &Point, scale: Float) -> &Int = (self, scale) => &self.x",
    );

    // Act
    let summary = info
        .method_borrow_summaries
        .values()
        .next()
        .map(|(summary, formals)| (summary, formals));

    // Assert
    assert!(
        matches!(summary, Some((FunctionBorrowSummary::Parameters(origins), formals)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![0])) && formals == &vec!["scale".to_string()]),
        "identical overload candidates must export the shared borrow summary: {summary:?}"
    );
}

#[test]
fn test_borrow_summary_identical_branch_paths() {
    // Arrange
    let info = module_from_source("Point: Type = { x: Int, y: Int }\nget: (p: &Point, side: Bool, q: Point) -> &Int = { if side { &p.y } else { &p.y } }");

    // Act
    let summary = info
        .exports
        .get("get")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Parameters(origins)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![1]))),
        "every reachable exit must contribute its origin, got {summary:?}"
    );
}

#[test]
fn test_borrow_summary_early_exit_matches_tail() {
    // Arrange
    let info = module_from_source("Point: Type = { x: Int, y: Int }\nget: (p: &Point, side: Bool, q: Point) -> &Int = { if side { return &p.y }; return &p.y }");

    // Act
    let summary = info
        .exports
        .get("get")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Parameters(origins)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![1]))),
        "every reachable exit must contribute its origin, got {summary:?}"
    );
}

#[test]
fn test_borrow_summary_loop_exit_matches_tail() {
    // Arrange
    let info = module_from_source("Point: Type = { x: Int, y: Int }\nget: (p: &Point, side: Bool, q: Point) -> &Int = { while side { return &p.y }; return &p.y }");

    // Act
    let summary = info
        .exports
        .get("get")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Parameters(origins)) if matches!(origins.as_slice(), [origin] if origin.param == 0 && origin.path == AccessPath(vec![1]))),
        "every reachable exit must contribute its origin, got {summary:?}"
    );
}

#[test]
fn test_borrow_summary_different_branch_paths() {
    // Arrange
    let info = module_from_source("Point: Type = { x: Int, y: Int }\nget: (p: &Point, side: Bool, q: Point) -> &Int = { if side { &p.x } else { &p.y } }");

    // Act
    let summary = info
        .exports
        .get("get")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::Unproven { .. })),
        "every reachable exit must contribute its origin, got {summary:?}"
    );
}

#[test]
fn test_borrow_summary_local_exit_precedes_good_tail() {
    // Arrange
    let info = module_from_source("Point: Type = { x: Int, y: Int }\nget: (p: &Point, side: Bool, q: Point) -> &Int = { if side { return &q.y }; return &p.y }");

    // Act
    let summary = info
        .exports
        .get("get")
        .and_then(|export| export.borrow_summary.as_ref());

    // Assert
    assert!(
        matches!(summary, Some(FunctionBorrowSummary::LocalEscape { owner, .. }) if owner == "q"),
        "every reachable exit must contribute its origin, got {summary:?}"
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
