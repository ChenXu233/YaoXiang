//! TaskSafe 前端类型约束 — RFC-011 §跨任务能力 TaskSafe、RFC-024 §2.1，
//! 以及 docs/src/dev/design/shared-ownership-and-structured-concurrency.md §7。

use std::sync::Arc;

use super::rfc011a::check_source_with_checker;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::environment::{GenericTypeDef, SumVariantDef, TypeEnvironment};
use crate::frontend::core::sema::task_safe::{check_task_safe, TaskSafeVerdict};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{Shape, StructBody, StructFieldInfo, StructType};
use crate::frontend::core::types::{MonoType, PolyType, TraitTable};

fn ownership_type(
    name: &str,
    args: Vec<MonoType>,
) -> MonoType {
    MonoType::Generic {
        name: Nominal::item("std.ownership", name)
            .expect("std.ownership names must be valid nominal paths"),
        args,
    }
}

fn struct_with_field(field_ty: MonoType) -> MonoType {
    let field = StructFieldInfo {
        name: "member".to_string(),
        ty: field_ty,
        quantity: None,
        is_mut: false,
        has_default: false,
    };
    let body = Arc::new(StructBody::new(
        Vec::new(),
        vec![field],
        std::collections::HashMap::new(),
        Vec::new(),
    ));
    MonoType::Struct(StructType::new(
        Nominal::flat("TaskSafeFixtureRecord").expect("fixture name must be valid"),
        Vec::new(),
        body,
        Shape::Synthetic,
    ))
}

#[test]
fn test_task_safe_marker_registered_for_generic_constraint() {
    // Arrange: the standard trait table is the source that classifies generic parameter annotations.
    let table = TraitTable::with_std();

    // Act
    let definition = table.get_trait("TaskSafe");

    // Assert
    let definition = definition
        .unwrap_or_else(|| panic!("TaskSafe must be registered as a standard marker trait"));
    assert!(
        definition.is_marker,
        "TaskSafe must be a marker trait without callable methods: {definition:?}"
    );
}

#[test]
fn test_task_safe_generic_constraint_classifies_type_parameter() {
    // Arrange: TaskSafe is a trait-bound annotation, not a value parameter type.
    let source = r#"
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "T: TaskSafe must classify T as a type parameter with no diagnostics: {:?}",
        result.diagnostics
    );
    let params = checker.generic_fn_type_params_snapshot();
    assert_eq!(
        params.get("id").map(Vec::as_slice),
        Some(&[String::from("T")][..]),
        "T: TaskSafe must be recorded as id's generic type parameter: {params:?}"
    );
}

#[test]
fn test_task_safe_generic_type_constraint_classifies_type_parameter() {
    // Arrange: the same trait-bound classification must recognize a generic type parameter.
    let source = r#"
Box: (T: TaskSafe) -> Type = { value: T }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let names = checker
        .env()
        .generic_def("Box")
        .map(|definition| definition.type_param_names.clone())
        .unwrap_or_default();

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "T: TaskSafe on a generic type must be recognized without diagnostics: {:?}",
        result.diagnostics
    );
    assert_eq!(
        names,
        vec![String::from("T")],
        "T: TaskSafe must be recorded as Box's generic type parameter"
    );
}

#[test]
fn test_task_safe_local_shared_is_unsafe() {
    // Arrange: RFC-011 TaskSafe forbids the local non-atomic shared handle across tasks.
    let env = TypeEnvironment::new();
    let ty = ownership_type("LocalShared", vec![MonoType::Int(64)]);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unsafe { .. }),
        "LocalShared(Int) must be definitely unsafe, not unproven: {verdict:?}"
    );
}

#[test]
fn test_task_safe_local_weak_is_unsafe() {
    // Arrange: a Weak handle to LocalShared still carries only local control-block authority.
    let env = TypeEnvironment::new();
    let local = ownership_type("LocalShared", vec![MonoType::Int(64)]);
    let ty = ownership_type("Weak", vec![local]);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unsafe { .. }),
        "Weak(LocalShared(Int)) must be definitely unsafe: {verdict:?}"
    );
}

#[test]
fn test_task_safe_atomic_shared_int_is_safe() {
    // Arrange: Int is TaskSafe and provides the immutable read fact required by AtomicShared.
    let env = TypeEnvironment::new();
    let ty = ownership_type("AtomicShared", vec![MonoType::Int(64)]);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        verdict == TaskSafeVerdict::Safe,
        "AtomicShared(Int) must be safe: {verdict:?}"
    );
}

#[test]
fn test_task_safe_atomic_shared_local_shared_is_unsafe() {
    // Arrange: an atomic handle cannot hide a non-TaskSafe payload behind its control block.
    let env = TypeEnvironment::new();
    let local = ownership_type("LocalShared", vec![MonoType::Int(64)]);
    let ty = ownership_type("AtomicShared", vec![local]);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unsafe { .. }),
        "AtomicShared(LocalShared(Int)) must be definitely unsafe: {verdict:?}"
    );
}

#[test]
fn test_task_safe_atomic_shared_ref_sync_gap_is_unproven() {
    // Arrange: a nominal record has no read-only/synchronized access fact in the frontend today.
    let env = TypeEnvironment::new();
    let payload = struct_with_field(MonoType::Int(64));
    let ty = ownership_type("AtomicShared", vec![payload]);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unproven { .. }),
        "AtomicShared(record) must be unproven without a read-only or synchronization fact: {verdict:?}"
    );
}

#[test]
fn test_task_safe_tuple_of_primitives_is_safe() {
    // Arrange: a tuple derives TaskSafe from all of its fields.
    let env = TypeEnvironment::new();
    let ty = MonoType::make_tuple(vec![MonoType::Int(64), MonoType::make_string()]);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        verdict == TaskSafeVerdict::Safe,
        "a tuple of TaskSafe primitives must be safe: {verdict:?}"
    );
}

#[test]
fn test_task_safe_tuple_with_local_shared_is_unsafe() {
    // Arrange: aggregate derivation must inspect every tuple field.
    let env = TypeEnvironment::new();
    let local = ownership_type("LocalShared", vec![MonoType::Int(64)]);
    let ty = MonoType::make_tuple(vec![MonoType::Int(64), local]);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unsafe { .. }),
        "a tuple containing LocalShared must be definitely unsafe: {verdict:?}"
    );
}

#[test]
fn test_task_safe_struct_with_local_shared_field_is_unsafe() {
    // Arrange: struct fields participate recursively in TaskSafe derivation.
    let env = TypeEnvironment::new();
    let local = ownership_type("LocalShared", vec![MonoType::Int(64)]);
    let ty = struct_with_field(local);

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unsafe { .. }),
        "a record containing LocalShared must be definitely unsafe: {verdict:?}"
    );
}

#[test]
fn test_task_safe_enum_substitutes_payload_arguments() {
    // Arrange: Maybe(T) has a payload field T; its nominal identity alone does not carry the fields.
    let nominal = Nominal::flat("Maybe").expect("fixture name must be valid");
    let mut env = TypeEnvironment::new();
    env.sum_types.insert(
        nominal.clone(),
        vec![SumVariantDef {
            name: "some".to_string(),
            params: vec![MonoType::TypeRef(
                Nominal::flat("T").expect("parameter name must be valid"),
            )],
        }],
    );
    env.generic_type_defs.insert(
        nominal.clone(),
        GenericTypeDef {
            poly: PolyType::new(Vec::new(), MonoType::Void),
            type_param_names: vec!["T".to_string()],
            type_param_bounds: vec![Vec::new()],
        },
    );
    let safe_ty = MonoType::Generic {
        name: nominal.clone(),
        args: vec![MonoType::Int(64)],
    };
    let bad_local = ownership_type("LocalShared", vec![MonoType::Int(64)]);
    let unsafe_ty = MonoType::Generic {
        name: nominal,
        args: vec![bad_local],
    };

    // Act
    let safe_verdict = check_task_safe(&safe_ty, &env);
    let unsafe_verdict = check_task_safe(&unsafe_ty, &env);

    // Assert
    assert!(
        safe_verdict == TaskSafeVerdict::Safe,
        "Maybe(Int) must substitute T and derive safely: {safe_verdict:?}"
    );
    assert!(
        matches!(unsafe_verdict, TaskSafeVerdict::Unsafe { .. }),
        "Maybe(LocalShared(Int)) must be definitely unsafe: {unsafe_verdict:?}"
    );
}

#[test]
fn test_task_safe_unresolved_type_is_unproven() {
    // Arrange: an undeclared type name gives no fact from which to prove safety.
    let env = TypeEnvironment::new();
    let ty =
        MonoType::TypeRef(Nominal::flat("UnknownPayload").expect("fixture name must be valid"));

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unproven { .. }),
        "an unresolved type reference must be unproven, not unsafe or safe: {verdict:?}"
    );
}

#[test]
fn test_task_safe_function_value_without_environment_is_unproven() {
    // Arrange: MonoType::Fn stores params and return type but not the captured closure environment.
    let env = TypeEnvironment::new();
    let ty = MonoType::Fn {
        params: Vec::new(),
        return_type: Box::new(MonoType::Void),
    };

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unproven { .. }),
        "a function value without capture-environment facts must be unproven: {verdict:?}"
    );
}
fn first_param_type(
    checker: &mut TypeChecker,
    function: &str,
) -> MonoType {
    let poly = checker
        .env()
        .get_var(function)
        .cloned()
        .unwrap_or_else(|| panic!("checked function {function} must have a registered type"));
    let MonoType::Fn { mut params, .. } = poly.body else {
        panic!("checked function {function} must have a function type");
    };
    assert!(
        !params.is_empty(),
        "checked function {function} must have at least one value parameter"
    );
    params.remove(0)
}

#[test]
fn test_task_safe_checker_bound_accepts_box_int() {
    // Arrange: Box(T: TaskSafe) is applied to Int by the real checker.
    let source = r#"
use std.ownership
Box: (T: TaskSafe) -> Type = { value: T }
probe: (value: Box(Int)) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let ty = first_param_type(&mut checker, "probe");
    let verdict = check_task_safe(&ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "Box(Int) must satisfy its TaskSafe bound without diagnostics: {:?}",
        result.diagnostics
    );
    assert_eq!(
        verdict,
        TaskSafeVerdict::Safe,
        "checker-produced Box(Int) must be TaskSafe"
    );
}

#[test]
fn test_task_safe_checker_bound_rejects_box_local_shared() {
    // Arrange: Box(T: TaskSafe) is applied to a local shared handle by the real checker.
    let source = r#"
use std.ownership
Box: (T: TaskSafe) -> Type = { value: T }
probe: (value: Box(std.ownership.LocalShared(Int))) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let ty = first_param_type(&mut checker, "probe");
    let verdict = check_task_safe(&ty, checker.env());

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4001" && diagnostic.message.contains("TaskSafe")),
        "Box(LocalShared(Int)) must be rejected by the production TaskSafe bound check: {:?}",
        result.diagnostics
    );
    let TaskSafeVerdict::Unsafe { reason } = verdict else {
        panic!("Box(LocalShared(Int)) must be definitely unsafe, got {verdict:?}");
    };
    assert!(
        reason.contains("LocalShared"),
        "Box(LocalShared(Int)) reason must name the offending payload: {reason}"
    );
}

#[test]
fn test_task_safe_checker_annotation_unproven_bound_reports_e4023() {
    // Arrange: T has no TaskSafe fact, so Box(T) cannot be closed in a function annotation.
    let source = r#"
use std.ownership
Box: (T: TaskSafe) -> Type = { value: T }
probe: (T: Type, value: Box(T)) -> Void = { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4023" && diagnostic.message.contains("TaskSafe")),
        "an unproven Box(T) annotation must report its missing TaskSafe fact: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checker_type_body_unproven_bound_reports_e4023() {
    // Arrange: Wrap(T) applies Box to an unconstrained T in its declared type body.
    let source = r#"
use std.ownership
Box: (T: TaskSafe) -> Type = { value: T }
Wrap: (T: Type) -> Type = { inner: Box(T) }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4023" && diagnostic.message.contains("TaskSafe")),
        "an unproven Box(T) in a type body must report its missing TaskSafe fact: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_checker_phantom_bound_accepts_task_safe_argument() {
    // Arrange: Marker's T is phantom, so only the declared TaskSafe bound can protect it.
    let source = r#"
use std.ownership
Marker: (T: TaskSafe) -> Type = { enabled: Bool }
probe: (value: Marker(Int)) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let ty = first_param_type(&mut checker, "probe");
    let verdict = check_task_safe(&ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "Marker(Int) must satisfy its TaskSafe bound: {:?}",
        result.diagnostics
    );
    assert_eq!(
        verdict,
        TaskSafeVerdict::Safe,
        "Marker(Int) must remain safe through its declared phantom bound"
    );
}

#[test]
fn test_task_safe_checker_phantom_bound_rejects_local_shared_argument() {
    // Arrange: Marker's T is phantom, so a structural field walk cannot notice LocalShared.
    let source = r#"
use std.ownership
Marker: (T: TaskSafe) -> Type = { enabled: Bool }
probe: (value: Marker(std.ownership.LocalShared(Int))) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let ty = first_param_type(&mut checker, "probe");
    let verdict = check_task_safe(&ty, checker.env());

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4001" && diagnostic.message.contains("TaskSafe")),
        "Marker(LocalShared(Int)) must be rejected by its declared TaskSafe bound: {:?}",
        result.diagnostics
    );
    let TaskSafeVerdict::Unsafe { reason } = verdict else {
        panic!("Marker(LocalShared(Int)) must be definitely unsafe, got {verdict:?}");
    };
    assert!(
        reason.contains("LocalShared"),
        "Marker's phantom TaskSafe bound must surface the offending argument: {reason}"
    );
}

#[test]
fn test_task_safe_checker_aliases_expand_for_weak_targets() {
    // Arrange: type aliases hide the LocalShared/AtomicShared family from a shallow pattern match.
    let source = r#"
use std.ownership
LocalAlias: Type = std.ownership.LocalShared(Int)
AtomicAlias: Type = std.ownership.AtomicShared(Int)
weak_local: (value: std.ownership.Weak(LocalAlias)) -> Void = (value) => { return }
weak_atomic: (value: std.ownership.Weak(AtomicAlias)) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let local_ty = first_param_type(&mut checker, "weak_local");
    let atomic_ty = first_param_type(&mut checker, "weak_atomic");
    let local_verdict = check_task_safe(&local_ty, checker.env());
    let atomic_verdict = check_task_safe(&atomic_ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the alias-based fixture must pass ordinary type checking: {:?}",
        result.diagnostics
    );
    assert!(
        matches!(&local_ty, MonoType::Generic { args, .. } if matches!(args.first(), Some(MonoType::TypeRef(_)))),
        "fixture must keep the Weak argument as an alias TypeRef, got {local_ty:?}"
    );
    let TaskSafeVerdict::Unsafe { reason } = local_verdict else {
        panic!("Weak(LocalAlias) must be definitely unsafe, got {local_verdict:?}");
    };
    assert!(
        reason.contains("LocalShared"),
        "Weak(LocalAlias) must report the expanded local owner: {reason}"
    );
    assert_eq!(
        atomic_verdict,
        TaskSafeVerdict::Safe,
        "Weak(AtomicAlias) must expand to AtomicShared(Int) and be safe"
    );
}

#[test]
fn test_task_safe_checker_production_struct_derivation() {
    // Arrange: real checker-produced nominal records carry one safe and one unsafe field shape.
    let source = r#"
use std.ownership
GoodRecord: Type = { count: Int, label: String }
BadRecord: Type = { shared: std.ownership.LocalShared(Int) }
probe_good: (value: GoodRecord) -> Void = (value) => { return }
probe_bad: (value: BadRecord) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let good_ty = first_param_type(&mut checker, "probe_good");
    let bad_ty = first_param_type(&mut checker, "probe_bad");
    let good_verdict = check_task_safe(&good_ty, checker.env());
    let bad_verdict = check_task_safe(&bad_ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the production record fixture must typecheck cleanly: {:?}",
        result.diagnostics
    );
    assert!(
        matches!(&good_ty, MonoType::TypeRef(name) if name.bare() == "GoodRecord"),
        "fixture must carry the checker-produced nominal record reference, got {good_ty:?}"
    );
    assert!(
        checker
            .env()
            .get_type_by_nominal(&Nominal::flat("GoodRecord").expect("record name must be valid"))
            .is_some(),
        "fixture must register the nominal record declaration in the checker environment"
    );
    assert_eq!(
        good_verdict,
        TaskSafeVerdict::Safe,
        "GoodRecord must derive TaskSafe from its fields"
    );
    let TaskSafeVerdict::Unsafe { reason } = bad_verdict else {
        panic!("BadRecord must be definitely unsafe, got {bad_verdict:?}");
    };
    assert!(
        reason.contains("LocalShared") && reason.contains("shared"),
        "BadRecord reason must retain the offending field path: {reason}"
    );
}

#[test]
fn test_task_safe_checker_production_tuple_derivation() {
    // Arrange: real checker-produced tuples hide neither safe nor unsafe element facts.
    let source = r#"
use std.ownership
probe_good: (value: (Int, String)) -> Void = (value) => { return }
probe_bad: (value: (Int, std.ownership.LocalShared(Int))) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let good_ty = first_param_type(&mut checker, "probe_good");
    let bad_ty = first_param_type(&mut checker, "probe_bad");
    let good_verdict = check_task_safe(&good_ty, checker.env());
    let bad_verdict = check_task_safe(&bad_ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the production tuple fixture must typecheck cleanly: {:?}",
        result.diagnostics
    );
    assert!(
        matches!(&good_ty, MonoType::Generic { name, .. } if name.bare() == "Tuple"),
        "fixture must carry the checker-produced Tuple type, got {good_ty:?}"
    );
    assert_eq!(
        good_verdict,
        TaskSafeVerdict::Safe,
        "a checker-produced tuple of primitives must be safe"
    );
    let TaskSafeVerdict::Unsafe { reason } = bad_verdict else {
        panic!("a tuple with LocalShared must be definitely unsafe, got {bad_verdict:?}");
    };
    assert!(
        reason.contains("LocalShared"),
        "tuple violation reason must name LocalShared: {reason}"
    );
}

#[test]
fn test_task_safe_checker_production_enum_derivation() {
    // Arrange: Option(Int) and Option(LocalShared(Int)) resolve through the real checker's sum table.
    let source = r#"
use std.ownership
use std.option
probe_good: (value: Option(Int)) -> Void = (value) => { return }
probe_bad: (value: Option(std.ownership.LocalShared(Int))) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let good_ty = first_param_type(&mut checker, "probe_good");
    let bad_ty = first_param_type(&mut checker, "probe_bad");
    let good_verdict = check_task_safe(&good_ty, checker.env());
    let bad_verdict = check_task_safe(&bad_ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the production Option fixture must typecheck cleanly: {:?}",
        result.diagnostics
    );
    assert!(
        matches!(&good_ty, MonoType::Generic { name, .. } if name.bare() == "Option"),
        "fixture must carry the checker-produced Option type, got {good_ty:?}"
    );
    assert_eq!(
        good_verdict,
        TaskSafeVerdict::Safe,
        "a checker-produced Option(Int) enum must be safe"
    );
    let TaskSafeVerdict::Unsafe { reason } = bad_verdict else {
        panic!("Option(LocalShared(Int)) must be definitely unsafe, got {bad_verdict:?}");
    };
    assert!(
        reason.contains("LocalShared"),
        "enum violation reason must name LocalShared: {reason}"
    );
}

#[test]
fn test_task_safe_checker_production_recursive_ring_is_unproven() {
    // Arrange: Ring is a declared recursive record; a finite value could only close by a fixed-point assumption.
    let source = r#"
Ring: Type = { next: Ring }
probe: (value: Ring) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let ty = first_param_type(&mut checker, "probe");
    let verdict = check_task_safe(&ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the recursive record fixture must typecheck cleanly: {:?}",
        result.diagnostics
    );
    let TaskSafeVerdict::Unproven { reason } = verdict else {
        panic!("a recursive Ring must remain unproven, got {verdict:?}");
    };
    assert!(
        reason.contains("recursive") || reason.contains("closed"),
        "recursive ring reason must explain the missing fixed point: {reason}"
    );
}

#[test]
fn test_task_safe_checker_production_legacy_weak_is_unproven() {
    // Arrange: std.weak.new's registered return type is the legacy flat Weak, not std.ownership.Weak.
    let source = r#"
use std.weak
main: () -> Void = { return }
main()
"#;
    let (result, mut checker) = check_source_with_checker(source);
    let signature = checker
        .env()
        .get_native_signature("std.weak.new")
        .cloned()
        .unwrap_or_else(|| panic!("std.weak.new must have a registered native signature"));
    let MonoType::Fn { return_type, .. } = signature else {
        panic!("std.weak.new must have a function signature, got {signature:?}");
    };
    let concrete = TypeEnvironment::replace_type_params(
        &return_type,
        &[String::from("T")],
        &[MonoType::Int(64)],
    );

    // Act
    let verdict = check_task_safe(&concrete, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the legacy std.weak import fixture must typecheck cleanly: {:?}",
        result.diagnostics
    );
    let TaskSafeVerdict::Unproven { reason } = verdict else {
        panic!("legacy flat Weak must be unproven, got {verdict:?}");
    };
    assert!(
        reason.contains("Weak") || reason.contains("no registered TaskSafe"),
        "legacy Weak reason must not be mistaken for std.ownership.Weak: {reason}"
    );
}

#[test]
fn test_task_safe_checker_production_atomic_weak_polarity() {
    // Arrange: std.ownership.Weak(AtomicShared(...)) is safe only when its atomic target is safe.
    let source = r#"
use std.ownership
probe_good: (value: std.ownership.Weak(std.ownership.AtomicShared(Int))) -> Void = (value) => { return }
probe_bad: (value: std.ownership.Weak(std.ownership.AtomicShared(std.ownership.LocalShared(Int)))) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, mut checker) = check_source_with_checker(source);
    let good_ty = first_param_type(&mut checker, "probe_good");
    let bad_ty = first_param_type(&mut checker, "probe_bad");
    let good_verdict = check_task_safe(&good_ty, checker.env());
    let bad_verdict = check_task_safe(&bad_ty, checker.env());

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the atomic Weak fixture must typecheck cleanly: {:?}",
        result.diagnostics
    );
    assert_eq!(
        good_verdict,
        TaskSafeVerdict::Safe,
        "Weak(AtomicShared(Int)) must be safe"
    );
    let TaskSafeVerdict::Unsafe { reason } = bad_verdict else {
        panic!(
            "Weak(AtomicShared(LocalShared(Int))) must be definitely unsafe, got {bad_verdict:?}"
        );
    };
    assert!(
        reason.contains("LocalShared"),
        "atomic Weak violation reason must name LocalShared: {reason}"
    );
}

#[test]
fn test_task_safe_generic_fn_inferred_call_accepts_int() {
    // Arrange: id has a declared TaskSafe bound and is inferred with a TaskSafe argument.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    y = id(1)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "an inferred call id(1) must satisfy TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_fn_inferred_call_rejects_local_shared() {
    // Arrange: inference binds id's T to std.ownership.LocalShared(Int).
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    y = id(shared)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4001" && diagnostic.message.contains("TaskSafe")),
        "an inferred call id(LocalShared(Int)) must be rejected by the function bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_fn_explicit_call_accepts_int() {
    // Arrange: explicit type application supplies Int directly for id's T.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
main: () -> Void = {
    y = id(Int)(7)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "explicit id(Int)(7) must satisfy TaskSafe: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_fn_explicit_call_rejects_local_shared() {
    // Arrange: explicit type application supplies LocalShared(Int) for id's T.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
SharedAlias: Type = ownership.LocalShared(Int)
main: () -> Void = {
    shared = ownership.LocalShared.new(7)
    y = id(SharedAlias)(shared)
    return
}
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4001" && diagnostic.message.contains("TaskSafe")),
        "explicit id(LocalShared(Int)) must be rejected by the function bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_generic_fn_unproven_argument_reports_e4023() {
    // Arrange: the caller parameter T has no TaskSafe fact, so id(x) is not proved.
    let source = r#"
use std.ownership
id: (T: TaskSafe) -> ((x: T) -> T) = (x) => x
probe: (T: Type) -> ((x: T) -> Void) = (x) => {
    y = id(x)
    return
}
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4023" && diagnostic.message.contains("TaskSafe")),
        "id(x) with unconstrained lexical T must report its missing TaskSafe fact: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_type_definition_keeps_generic_task_safe_context() {
    // Arrange: Wrap's lexical T is declared TaskSafe and is passed to Box(T).
    let source = r#"
use std.ownership
Box: (T: TaskSafe) -> Type = { value: T }
Wrap: (T: TaskSafe) -> Type = { inner: Box(T) }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "Wrap(T: TaskSafe) must pass Box(T) using its lexical bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_function_annotation_keeps_generic_task_safe_context() {
    // Arrange: consume's lexical T is declared TaskSafe in its own annotation.
    let source = r#"
use std.ownership
Box: (T: TaskSafe) -> Type = { value: T }
consume: (T: TaskSafe) -> ((value: Box(T)) -> Void) = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "Box(T) in a function annotation must use the lexical TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_unconstrained_lexical_parameter_shadows_safe_global_type() {
    // Arrange: a top-level T=Int must not make an unconstrained lexical T look TaskSafe.
    let source = r#"
use std.ownership
T: Type = Int
Box: (T: TaskSafe) -> Type = { value: T }
probe: (T: Type) -> ((value: Box(T)) -> Void) = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4023" && diagnostic.message.contains("TaskSafe")),
        "Box(T) must stay unproven even when a top-level T=Int exists: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_unconstrained_lexical_parameter_shadows_unsafe_global_type() {
    // Arrange: a top-level T=LocalShared(Int) must not turn unconstrained lexical T into Unsafe.
    let source = r#"
use std.ownership
T: Type = std.ownership.LocalShared(Int)
Box: (T: TaskSafe) -> Type = { value: T }
probe: (T: Type) -> ((value: Box(T)) -> Void) = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4023" && diagnostic.message.contains("TaskSafe")),
        "Box(T) must be unproven rather than picking unsafe top-level T: {:?}",
        result.diagnostics
    );
    assert!(
        !result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4001" && diagnostic.message.contains("TaskSafe")),
        "lexical T must not fall back to the top-level LocalShared type: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_lexical_task_safe_parameter_shadows_unsafe_global_type() {
    // Arrange: Wrap's own T: TaskSafe declaration shadows a top-level unsafe T alias.
    let source = r#"
use std.ownership
T: Type = std.ownership.LocalShared(Int)
Box: (T: TaskSafe) -> Type = { value: T }
Wrap: (T: TaskSafe) -> Type = { inner: Box(T) }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "lexical T: TaskSafe must shadow the top-level unsafe T alias: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_shadowed_set_generic_checks_declared_body() {
    // Arrange: a user generic named Set contains LocalShared; the bare builtin name must not prove it safe.
    let source = r#"
use std.ownership
Set: (T: Type) -> Type = { shared: std.ownership.LocalShared(Int) }
Box: (T: TaskSafe) -> Type = { value: T }
probe: (value: Box(Set(Int))) -> Void = (value) => { return }
main: () -> Void = { return }
main()
"#;

    // Act
    let (result, _checker) = check_source_with_checker(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E4001" && diagnostic.message.contains("TaskSafe")),
        "user-defined Set with LocalShared field must fail the TaskSafe bound: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_task_safe_rc_reference_is_not_cross_task_safe() {
    // Arrange: Rc is single-task-only even when its payload is an Int primitive.
    let env = TypeEnvironment::new();
    let ty = MonoType::Generic {
        name: Nominal::flat("Rc").expect("Rc must be a valid flat type name"),
        args: vec![MonoType::Int(64)],
    };

    // Act
    let verdict = check_task_safe(&ty, &env);

    // Assert
    assert!(
        matches!(verdict, TaskSafeVerdict::Unproven { .. }),
        "Rc(Int) must not receive a cross-task TaskSafe proof: {verdict:?}"
    );
}
