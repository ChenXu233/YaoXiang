//! TaskSafe 前端类型约束 — RFC-011 §跨任务能力 TaskSafe、RFC-024 §2.1，
//! 以及 docs/src/dev/design/shared-ownership-and-structured-concurrency.md §7。

use std::sync::Arc;

use super::rfc011a::check_source_with_checker;
use crate::frontend::core::sema::environment::{GenericTypeDef, SumVariantDef, TypeEnvironment};
use crate::frontend::core::sema::task_safe::{check_task_safe, TaskSafeVerdict};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{Shape, StructBody, StructFieldInfo, StructType};
use crate::frontend::core::types::{MonoType, PolyType, TraitTable};

fn task_safe_env() -> TypeEnvironment {
    let mut env = TypeEnvironment::new();
    crate::frontend::core::sema::add_std_traits(&mut env);
    env
}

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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
    let mut env = task_safe_env();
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
    let env = task_safe_env();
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
    let env = task_safe_env();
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
