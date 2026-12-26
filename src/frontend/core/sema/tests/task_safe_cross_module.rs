//! 跨模块 TaskSafe 函数泛型约束 — RFC-011 §跨任务能力 TaskSafe，
//! docs/src/dev/design/shared-ownership-and-structured-concurrency.md §7。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::TypeCheckResult;
use crate::frontend::core::types::MonoType;
use crate::frontend::module::orchestrator;
use crate::frontend::module::registry::ModuleRegistry;
use crate::frontend::module::ModuleInfo;

const LIB_SOURCE: &str = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
plain: (x: Int) -> Int = (x) => x
"#;

fn module_from_source(
    module_key: &str,
    source: &str,
) -> ModuleInfo {
    let tokens = tokenize(source)
        .unwrap_or_else(|error| panic!("module {module_key} source must tokenize: {error:?}"));
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "module {module_key} source must parse: {:?}",
        parsed.errors
    );
    orchestrator::extract_module_info(
        module_key,
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

fn check_entry_with_lib(source: &str) -> TypeCheckResult {
    check_entry_against_source(LIB_SOURCE, source)
}

fn check_entry_against_source(
    lib_source: &str,
    source: &str,
) -> TypeCheckResult {
    let tokens = tokenize(source).expect("entry source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "entry source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("entry");
    checker
        .env()
        .module_registry
        .register(module_from_source("lib", lib_source));
    checker.check_module_collect_all(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

#[test]
fn test_task_safe_cross_module_qualified_alias_rejects_local_shared() {
    // Arrange
    let source = r#"
use lib as l
use std.ownership
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    y = l.id(shared)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "qualified alias call must inherit imported TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_direct_import_rejects_local_shared() {
    // Arrange
    let source = r#"
use lib.{id}
use std.ownership
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    y = id(shared)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "direct imported generic call must inherit TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_qualified_alias_unproven_reports_e4023() {
    // Arrange
    let source = r#"
use lib as l
probe: (T: Type) -> ((x: T) -> T) = (x) => l.id(x)
main: () -> Void = { return }
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.message.contains("TaskSafe")),
        "qualified alias call with unconstrained T must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_direct_import_unproven_reports_e4023() {
    // Arrange
    let source = r#"
use lib.{id}
probe: (T: Type) -> ((x: T) -> T) = (x) => id(x)
main: () -> Void = { return }
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.message.contains("TaskSafe")),
        "direct imported call with unconstrained T must report E4023: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_qualified_alias_accepts_explicit_int() {
    // Arrange
    let source = r#"
use lib as l
main: () -> Void = {
    y = l.id(Int)(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "qualified alias explicit Int must satisfy imported TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_direct_import_accepts_explicit_int() {
    // Arrange
    let source = r#"
use lib.{id}
main: () -> Void = {
    y = id(Int)(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "direct import explicit Int must satisfy imported TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_local_lambda_shadow_does_not_inherit_import_bounds() {
    // Arrange
    let source = r#"
use lib.{id}
main: () -> Void = {
    id = (x: Int) => x + 1
    y = id(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "local lambda id must not inherit imported generic bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_export_carries_aligned_bounds_through_registry() {
    // Arrange: production export extraction builds lib.id with TaskSafe bound and plain without.
    let lib = module_from_source("lib", LIB_SOURCE);
    let id_export = lib.get_export("id").expect("lib.id export must exist");
    let plain_export = lib
        .get_export("plain")
        .expect("lib.plain export must exist");
    let expected_bounds = id_export
        .type_param_bounds
        .clone()
        .expect("generic id export must carry aligned bounds");

    // Act: register the module into the production registry cache and read it back.
    let mut registry = ModuleRegistry::new();
    registry.register(lib.clone());
    let cached = registry
        .get_exports("lib")
        .and_then(|exports| exports.get("id"))
        .expect("registered lib.id export must remain cached");

    // Assert
    assert_eq!(
        id_export.type_params,
        Some(vec!["T".to_string()]),
        "id export must declare its type parameter name"
    );
    assert_eq!(
        expected_bounds.len(),
        1,
        "bounds vector must align one-to-one with type parameter names"
    );
    assert!(
        expected_bounds[0].iter().any(|bound| matches!(
            bound,
            MonoType::TypeRef(name) if name.bare() == "TaskSafe"
        )),
        "id export bounds must carry the declared TaskSafe constraint: {expected_bounds:?}"
    );
    assert_eq!(
        cached.type_param_bounds,
        Some(expected_bounds),
        "registry module cache must preserve exported function bounds"
    );
    assert_eq!(
        plain_export.type_param_bounds, None,
        "ordinary non-generic function export must keep bounds as None"
    );
}

#[test]
fn test_task_safe_cross_module_imported_alias_rejects_local_shared() {
    // Arrange: direct imported generic id is captured by local alias g.
    let source = r#"
use lib.{id}
use std.ownership
main: () -> Void = {
    g = id
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "alias g of directly imported generic id must inherit TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_imported_alias_accepts_explicit_int() {
    // Arrange: alias to directly imported id called with explicit Int type argument.
    let source = r#"
use lib.{id}
main: () -> Void = {
    g = id
    y = g(Int)(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "alias of directly imported id must accept explicit Int: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_qualified_alias_target_rejects_local_shared() {
    // Arrange: g captures module-qualified l.id imported via module alias.
    let source = r#"
use lib as l
use std.ownership
main: () -> Void = {
    g = l.id
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "alias g=l.id must inherit qualified imported TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_alias_of_local_lambda_shadow_does_not_inherit_import_bounds() {
    // Arrange: local lambda shadows imported id before alias g captures id.
    let source = r#"
use lib.{id}
main: () -> Void = {
    id = (x: Int) => x + 1
    g = id
    y = g(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "alias g of local lambda id must not fall back to imported id bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_renamed_import_rejects_local_shared() {
    // Arrange: inline renamed import binds local h to lib.id with TaskSafe bound.
    let source = r#"
use lib.{id as h}
use std.ownership
main: () -> Void = {
    y = h(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "renamed import h must carry lib.id TaskSafe bounds under binding h: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_renamed_import_accepts_explicit_int() {
    // Arrange: inline renamed import h supplies explicit Int type argument.
    let source = r#"
use lib.{id as h}
main: () -> Void = {
    y = h(Int)(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "renamed import h(Int) must satisfy imported TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_module_alias_does_not_leak_member_short_bounds() {
    // Arrange: module alias l imports lib but entry defines its own unconstrained id.
    let source = r#"
use lib as l
use std.ownership
id: (U: Type) -> ((x: U) -> U) = (x) => x
main: () -> Void = {
    y = id(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_with_lib(source);

    // Assert
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023")),
        "module alias l must not leak lib.id short-name bounds onto local id: {:?}",
        result.diagnostics
    );
}

const GETTER_LIB_SOURCE: &str = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
plain: (x: Int) -> Int = (x) => x + 1
any_id: (U: Type) -> ((x: U) -> U) = (x) => x
get_id = () => id
alias_get = get_id
plain_get = () => plain
any_get = () => any_id
get_cond = (flag: Bool) => if flag { id } else { id }
get_early = (flag: Bool) => if { if flag { return id }; true } { id } else { id }
get_mixed = (flag: Bool) => if flag { id } else { any_id }
get_dyn = (flag: Bool) => if { if flag { return id }; true } { any_id } else { any_id }
get_unbound = (flag: Bool) => if { if flag { return any_id }; true } { any_id } else { any_id }
"#;

#[test]
fn test_task_safe_cross_module_qualified_getter_return_rejects_local_shared() {
    // Arrange: lib's immutable getter returns generic id across module boundary.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_id()
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "qualified imported getter must retain returned TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_qualified_getter_return_accepts_int() {
    // Arrange: returned generic id accepts a concrete Int across module boundary.
    let source = r#"
use lib
main: () -> Void = {
    g = lib.get_id()
    y = g(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "qualified imported getter returning id must accept Int: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_qualified_getter_alias_rejects_local_shared() {
    // Arrange: lib alias_get aliases get_id, preserving its returned generic target.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.alias_get()
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "qualified alias getter must retain returned TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_getter_alias_import_rejects_local_shared() {
    // Arrange: qualified getter through module alias l returns lib.id.
    let source = r#"
use lib as l
use std.ownership
main: () -> Void = {
    g = l.get_id()
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "module alias getter must retain returned TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_direct_import_getter_rejects_local_shared() {
    // Arrange: direct renamed getter import maker() returns lib.id.
    let source = r#"
use lib.{get_id as maker}
use std.ownership
main: () -> Void = {
    g = maker()
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "renamed getter import must retain returned TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_direct_import_getter_alias_rejects_local_shared() {
    // Arrange: local alias of imported renamed getter also returns lib.id.
    let source = r#"
use lib.{get_id as maker}
use std.ownership
main: () -> Void = {
    alias = maker
    g = alias()
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "local alias of imported getter must retain returned TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_plain_getter_return_not_checked() {
    // Arrange: plain_get returns a non-generic function; no TaskSafe bound applies.
    let source = r#"
use lib
main: () -> Void = {
    g = lib.plain_get()
    y = g(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "plain getter return must not acquire TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_unconstrained_getter_return_not_checked() {
    // Arrange: any_get returns generic function without TaskSafe bound.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.any_get()
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023")),
        "unconstrained returned generic must not report TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_conditional_getter_same_target_rejects_local_shared() {
    // Arrange: exported immutable getter returns id on both conditional branches.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_cond(true)
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "conditional getter with identical id branches must export TaskSafe target: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_conditional_getter_same_target_accepts_int() {
    // Arrange: exported conditional getter returning id accepts concrete Int.
    let source = r#"
use lib
main: () -> Void = {
    g = lib.get_cond(false)
    y = g(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "conditional getter with identical id branches must accept Int: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_early_return_getter_same_target_rejects_local_shared() {
    // Arrange: condition may return id and branches also return id; all exits share target.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_early(true)
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4001" && d.message.contains("TaskSafe")),
        "early-return getter with identical id exits must export TaskSafe target: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_conditional_getter_mixed_target_conservatively_rejects() {
    // Arrange: conditional branches return id vs any_id; exported evidence conservatively keeps bounded id.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_mixed(true)
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "mixed-target conditional getter must conservatively reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_conditional_getter_dynamic_target_conservatively_rejects() {
    // Arrange: condition may early-return id while branches return any_id; conservative evidence keeps id.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_dyn(true)
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "dynamic mixed-target getter must conservatively reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_dynamic_mixed_getter_conservatively_rejects_local_shared() {
    // Arrange: lib getter may return bounded id (flag=true) while other exits return unbound any_id.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_dyn(true)
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "dynamic mixed getter potentially returning bounded id must conservatively reject LocalShared: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_dynamic_mixed_getter_false_branch_still_conservative() {
    // Arrange: flag=false runtime path returns any_id, but static exports include possible bounded id.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_dyn(false)
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023") && d.message.contains("TaskSafe")),
        "mixed getter must stay conservative on flag=false path: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_dynamic_all_unbound_getter_not_checked() {
    // Arrange: all possible exits return unconstrained any_id; no TaskSafe evidence exists.
    let source = r#"
use lib
use std.ownership
main: () -> Void = {
    g = lib.get_unbound(true)
    y = g(ownership.LocalShared.new(7))
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023")),
        "all-unbound getter must not acquire TaskSafe bounds: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_cross_module_mixed_getter_accepts_int_when_checked() {
    // Arrange: possible bounded target id validates concrete Int successfully.
    let source = r#"
use lib
main: () -> Void = {
    g = lib.get_dyn(true)
    y = g(7)
    return
}
main()
"#;

    // Act
    let result = check_entry_against_source(GETTER_LIB_SOURCE, source);

    // Assert
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|d| matches!(d.code.as_str(), "E4001" | "E4023")),
        "mixed getter with concrete Int satisfying possible TaskSafe target must pass: {:?}",
        result.diagnostics
    );
}
