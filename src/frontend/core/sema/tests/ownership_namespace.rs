//! 原生共享所有权类型的模块命名空间解析（RFC-009 §3.2/§3.3、RFC-011 §生命周期契约）。
//!
//! `std.ownership` 的值宇宙导出用 `LocalShared.new` / `AtomicShared.new` 这类
//! 点式原生名登记。模块别名访问必须按类型名分组后再查方法，不能把整条点式
//! 导出名当成一个不可分字段；叶子方法保留真实 native 签名供调用点推断。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::import_face::{ImportFace, WrittenTypeName};
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::types::TypeCheckResult;
use crate::frontend::core::types::const_data::ConstValue;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::MonoType;
use crate::frontend::module::registry::ModuleRegistry;

fn parse_probe_module(source: &str) -> crate::ast::Module {
    let tokens =
        tokenize(source).unwrap_or_else(|error| panic!("源码必须可词法分析: {error:?}\n{source}"));
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "共享所有权类型命名空间夹具必须可解析: {:?}\n{source}",
        parsed.errors
    );
    parsed.module
}

fn check_probe_unit(source: &str) -> TypeCheckResult {
    let module = parse_probe_module(source);
    let mut checker = TypeChecker::new("ownership-namespace-probe");
    checker.check_module(&module, &TypeLevelNamespace::scan_one(&module))
}

fn build_probe_face(module: &crate::ast::Module) -> ImportFace {
    let registry = ModuleRegistry::with_std();
    ImportFace::build(module, &registry, "")
}

fn probe_annotations(module: &crate::ast::Module) -> Vec<&crate::ast::Type> {
    module
        .items
        .iter()
        .filter_map(|stmt| match &stmt.kind {
            crate::ast::StmtKind::Assign {
                type_annotation: Some(ty),
                ..
            } => Some(ty),
            _ => None,
        })
        .collect()
}

fn probe_param_type(
    face: &ImportFace,
    annotation: &crate::ast::Type,
) -> MonoType {
    let converted = face.mono_from_annotation(annotation);
    let MonoType::Fn { params, .. } = converted else {
        panic!("probe annotation must convert to a function type: {converted:?}");
    };
    params
        .first()
        .cloned()
        .expect("probe function must keep its parameter")
}

fn shared_local_argument(arg: MonoType) -> MonoType {
    MonoType::Generic {
        name: Nominal::item("std.ownership", "LocalShared")
            .expect("std.ownership.LocalShared must be a valid identity"),
        args: vec![arg],
    }
}

fn array_with_length(
    element: MonoType,
    len: i128,
) -> MonoType {
    MonoType::Generic {
        name: Nominal::flat("Array").expect("Array must be a valid bare type name"),
        args: vec![
            element,
            MonoType::Literal {
                name: len.to_string(),
                value: ConstValue::Int(len),
                base_type: Box::new(MonoType::Int(64)),
            },
        ],
    }
}

#[test]
fn test_std_ownership_namespace_exposes_type_grouped_native_constructors() {
    // Arrange: 两个类型构造器都借模块别名的点式原生名调用，旧实现会把 LocalShared.new 当整字段而报 E1043。
    let source = "use std.ownership\nmain: () -> Void = { local = ownership.LocalShared.new(1); atomic = ownership.AtomicShared.new(2); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "std.ownership 应按 LocalShared/AtomicShared 命名空间暴露原生构造器: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_std_grouped_import_preserves_shared_type_namespaces() {
    // Arrange: 分组导入走表达式推断的模块字段构造路径，与整模块导入必须同形。
    let source = "use std.{ownership}\nmain: () -> Void = { weakFactory = ownership.Weak.upgrade; return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "分组导入 std.ownership 后应可读取 Weak 命名空间的原生成员: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_native_weak_identity_separates_ownership_from_legacy_weak() {
    // Arrange: ownership downgrade and legacy std.weak.new both spell their result "Weak" in source-facing signatures.
    let mut checker = TypeChecker::new("native-weak-identity-probe");
    let ownership = checker
        .env()
        .get_native_signature("std.ownership.LocalShared.downgrade")
        .cloned()
        .expect("ownership downgrade signature must be registered");
    let legacy = checker
        .env()
        .get_native_signature("std.weak.new")
        .cloned()
        .expect("legacy weak constructor signature must be registered");

    // Act
    let result_type = |signature: &MonoType| match signature {
        MonoType::Fn { return_type, .. } => (**return_type).clone(),
        other => panic!("native Weak operation must be a function: {other:?}"),
    };
    let ownership_weak = result_type(&ownership);
    let legacy_weak = result_type(&legacy);

    // Assert
    let MonoType::Generic { name, args } = &ownership_weak else {
        panic!("ownership downgrade must return generic Weak: {ownership_weak:?}");
    };
    assert_eq!(
        name.module(),
        "std.ownership",
        "ownership Weak must carry its defining module identity"
    );
    assert_eq!(
        name.bare(),
        "Weak",
        "qualified ownership Weak keeps its declared bare name"
    );
    assert!(
        matches!(args.as_slice(), [MonoType::Generic { name, .. }] if name.module() == "std.ownership" && name.bare() == "LocalShared"),
        "ownership Weak's strong source argument must also carry std.ownership identity: {args:?}"
    );
    let MonoType::Generic {
        name: legacy_name, ..
    } = &legacy_weak
    else {
        panic!("legacy weak constructor must still return generic Weak: {legacy_weak:?}");
    };
    assert!(
        legacy_name.module().is_empty() && legacy_name.bare() == "Weak",
        "legacy std.weak.Weak must remain the independent flat type, got {}",
        legacy_name.project()
    );
}

#[test]
fn test_qualified_shared_annotations_accept_matching_module_identity() {
    // Arrange: return, local, and nested type annotations use canonical module-qualified spelling while values come from alias calls.
    let source = "use std.ownership\nmake: () -> std.ownership.LocalShared(Int) = () => { return ownership.LocalShared.new(5) }\nmain: () -> Void = { held: std.ownership.LocalShared(Int) = make(); weak: std.ownership.Weak(std.ownership.LocalShared(Int)) = ownership.LocalShared.downgrade(held); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "canonical std.ownership.LocalShared(Int) annotations must typecheck against native results: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_annotation_rejects_different_module_type() {
    // Arrange: a qualified annotation must be enforced, not silently treated as an opaque proof expression.
    let source = "use std.ownership\nmain: () -> Void = { held: std.ownership.AtomicShared(Int) = ownership.LocalShared.new(5); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1002"),
        "binding LocalShared to a different qualified shared type must report E1002: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_annotations_resolve_module_namespace_aliases() {
    // Arrange: an import alias may qualify both native calls and the corresponding annotation without changing identity.
    let source = "use std.ownership as own\nmain: () -> Void = { held: own.LocalShared(Int) = own.LocalShared.new(5); weak: own.Weak(own.LocalShared(Int)) = own.LocalShared.downgrade(held); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "namespace-qualified annotations must resolve to the same std.ownership identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_alias_annotation_normalizes_record_field_identity() {
    // Arrange: the record definition's field type uses the module alias, while the constructor value comes from the same native shared family.
    let source = "use std.ownership as own\nHolder: Type = { value: own.LocalShared(Int) }\nmain: () -> Void = { h = Holder(own.LocalShared.new(1)); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "record field annotation through a module alias must normalize to std.ownership identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_alias_annotation_normalizes_nested_tuple_identity() {
    // Arrange: the tuple element annotation spells the shared type through the module alias while the value comes from the native constructor.
    let source = "use std.ownership as own\nmain: () -> Void = { pair: (own.LocalShared(Int), Int) = (own.LocalShared.new(1), 2); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "nested tuple annotation through a module alias must normalize to std.ownership identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_alias_annotation_normalizes_list_record_field_identity() {
    // Arrange: the record field's container argument uses the module alias, and the constructor receives a list of values from the matching native family.
    let source = "use std.ownership as own\nHolder: Type = { values: List(own.LocalShared(Int)) }\nmain: () -> Void = { h = Holder([own.LocalShared.new(1)]); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "list record field annotation through a module alias must normalize nested std.ownership identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_alias_annotation_normalizes_named_struct_field_identity() {
    // Arrange: the inline named-struct field annotation uses the module alias while the constructor value comes from the native family.
    let source = "use std.ownership as own\nHolder: Type = Named(value: own.LocalShared(Int))\nmain: () -> Void = { h = Holder(own.LocalShared.new(1)); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "named-struct field annotation through a module alias must normalize to std.ownership identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_bare_list_annotation_preserves_vec_face() {
    // Arrange: bare List(T) remains a source spelling for the Vec container face.
    let source =
        "main: () -> Void = { xs: List(Int) = [1, 2]; ys: Vec(Int) = xs; return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "bare List(Int) annotation must keep its Vec face: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_generic_parameter_annotation_stays_flat() {
    // Arrange: a declared type parameter name is not a module-qualified type identity.
    let source =
        "id: (T: Type) -> ((x: T) -> T) = (x) => x\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "type parameter T in generic annotations must stay valid: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_alias_annotation_normalizes_list_argument_identity() {
    // Arrange: the native shared type takes List(Int) as its argument, and the value comes from a list literal through the same constructor.
    let source = "use std.ownership as own\nmain: () -> Void = { held: own.LocalShared(List(Int)) = own.LocalShared.new([1, 2]); return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "qualified shared type argument List(Int) must normalize to the Vec container face: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_bare_list_annotation_normalizes_nested_shared_identity() {
    // Arrange: bare List carries a nested qualified shared type and its value is a list of the matching native family.
    let source = "use std.ownership as own\nmain: () -> Void = { held: List(own.LocalShared(Int)) = [own.LocalShared.new(1)]; return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "bare List annotation must normalize its nested std.ownership identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_alias_annotation_normalizes_json_argument_identity() {
    // Arrange: Json is a declared std type reached bare here, while the shared wrapper uses the import alias.
    let source = "use std.json\nuse std.ownership as own\nwrap: (x: Json) -> own.LocalShared(Json) = (x) => own.LocalShared.new(x)\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "qualified shared type argument Json must carry the std.json.Json identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_json_field_path_converts_to_declared_identity() {
    // Arrange: both canonical and aliased qualified Json paths are pure FieldAccess annotations.
    let module = parse_probe_module(
        "use std.json as j\nprobe_std: (x: std.json.Json) -> Int = 0\nprobe_alias: (x: j.Json) -> Int = 0\n",
    );
    let registry = ModuleRegistry::with_std();
    let face = ImportFace::build(&module, &registry, "");
    let expected =
        Nominal::item("std.json", "Json").expect("std.json.Json must be a valid identity");
    let annotations: Vec<&crate::ast::Type> = module
        .items
        .iter()
        .filter_map(|stmt| match &stmt.kind {
            crate::ast::StmtKind::Assign {
                type_annotation: Some(ty),
                ..
            } => Some(ty),
            _ => None,
        })
        .collect();

    // Act & Assert
    assert_eq!(
        annotations.len(),
        2,
        "fixture must expose both probe annotations"
    );
    for annotation in annotations {
        let converted = face.mono_from_annotation(annotation);
        let MonoType::Fn { params, .. } = converted else {
            panic!("probe annotation must convert to a function type: {converted:?}");
        };
        assert_eq!(
            params.first(),
            Some(&MonoType::TypeRef(expected.clone())),
            "qualified Json field path must resolve to the std.json.Json identity: {params:?}"
        );
    }
}

#[test]
fn test_qualified_phantom_type_families_gain_no_module_identity() {
    // Arrange: Error and Assert are undeclared type-family exports, while LocalShared is a native type head with a declared arity.
    let module = parse_probe_module("use std.result\nuse std.assert\nuse std.ownership as own\nprobe_error: (x: std.result.Error(Int)) -> Int = 0\nprobe_assert: (x: std.assert.Assert(Bool)) -> Int = 0\n");
    let registry = ModuleRegistry::with_std();
    let face = ImportFace::build(&module, &registry, "");
    let annotations: Vec<&crate::ast::Type> = module
        .items
        .iter()
        .filter_map(|stmt| match &stmt.kind {
            crate::ast::StmtKind::Assign {
                type_annotation: Some(ty),
                ..
            } => Some(ty),
            _ => None,
        })
        .collect();

    // Act & Assert
    assert_eq!(
        face.type_identity(WrittenTypeName::from_ast("std.result.Error")),
        None,
        "std.result.Error is an undeclared type family and must not carry a qualified identity"
    );
    assert_eq!(
        face.type_identity(WrittenTypeName::from_ast("std.assert.Assert")),
        None,
        "std.assert.Assert is an undeclared type family and must not carry a qualified identity"
    );
    assert_eq!(
        face.type_identity(WrittenTypeName::from_ast("own.LocalShared")),
        Nominal::item("std.ownership", "LocalShared"),
        "std.ownership.LocalShared must keep its native declared identity"
    );
    assert_eq!(
        annotations.len(),
        2,
        "fixture must expose both phantom probes"
    );
    for annotation in annotations {
        let converted = face.mono_from_annotation(annotation);
        let MonoType::Fn { params, .. } = converted else {
            panic!("phantom probe must convert to a function type: {converted:?}");
        };
        let param = params
            .first()
            .expect("probe function must keep its parameter");
        match param {
            MonoType::Generic { name, .. } | MonoType::TypeRef(name) => assert!(
                name.module().is_empty(),
                "undeclared type family argument must not gain module identity: {}",
                name.project()
            ),
            other => {
                panic!("undeclared type family must convert without module identity: {other:?}")
            }
        }
    }
}

#[test]
fn test_qualified_native_annotation_rejects_misspelled_lowercase_type_name() {
    // Arrange: identifier spelling is case-sensitive; a lowercase type head must not silently become an opaque const expression.
    let source = "use std.ownership\nbad: (x: std.ownership.localshared(Int)) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == "E1003")
            .count()
            == 1,
        "misspelled lowercase qualified type name must report one E1003: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_native_annotation_requires_its_type_argument() {
    // Arrange: the native shared family declares one type parameter; omitting its arguments must not become an opaque const expression.
    let source = "use std.ownership\nbad: (x: std.ownership.LocalShared) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == "E1060")
            .count()
            == 1,
        "bare native shared type name must report one argument count mismatch E1060: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_native_annotation_rejects_extra_type_arguments() {
    // Arrange: only one type argument is declared even though the validator can resolve the qualified native type head.
    let source = "use std.ownership\nbad: (x: std.ownership.LocalShared(Int, String)) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.code == "E1060")
            .count()
            == 1,
        "extra native shared type arguments must report one E1060: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_native_annotation_rejects_unknown_bare_type_name() {
    // Arrange: a misspelled bare qualified path must not silently remain an opaque const-expression type.
    let source = "use std.ownership\nbad: (x: std.ownership.LocalShred) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1003"),
        "misspelled bare qualified type name must report E1003: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_legacy_weak_cannot_impersonate_ownership_weak() {
    // Arrange: legacy std.weak exports functions but no Weak type identity; qualifying its old flat spelling must stay unknown.
    let source = "use std.weak\nbad: (x: std.weak.Weak(Int)) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1003"),
        "std.weak.Weak has no qualified type identity and must report E1003: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_shared_alias_annotation_converts_array_const_literal_argument() {
    // Arrange: both canonical and aliased qualified natives wrap Array(Int, 2) in their type argument list.
    let module = parse_probe_module(
        "use std.ownership as own\nprobe_std: (x: std.ownership.LocalShared(Array(Int, 2))) -> Int = 0\nprobe_alias: (x: own.LocalShared(Array(Int, 2))) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let expected = shared_local_argument(array_with_length(MonoType::Int(64), 2));
    let annotations = probe_annotations(&module);

    // Act & Assert
    assert_eq!(
        annotations.len(),
        2,
        "fixture must expose both probe annotations"
    );
    for annotation in annotations {
        assert_eq!(
            probe_param_type(&face, annotation),
            expected,
            "qualified shared Array(Int, 2) argument must keep its declared identity and const length"
        );
    }
}

#[test]
fn test_qualified_shared_alias_annotation_converts_array_const_expression_argument() {
    // Arrange: the Array length type argument is an arithmetic const expression inside the qualified call.
    let module = parse_probe_module(
        "use std.ownership as own\nprobe: (x: own.LocalShared(Array(Int, 1 + 1))) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let expected = shared_local_argument(array_with_length(MonoType::Int(64), 2));
    let annotations = probe_annotations(&module);

    // Act & Assert
    let annotation = annotations
        .first()
        .expect("fixture must expose the probe annotation");
    assert_eq!(
        probe_param_type(&face, annotation),
        expected,
        "qualified shared Array(Int, 1 + 1) argument must fold its const length to 2"
    );
}

#[test]
fn test_qualified_shared_alias_annotation_converts_ref_argument() {
    // Arrange: the qualified shared argument is a reference type, not a value borrow expression.
    let module = parse_probe_module(
        "use std.ownership as own\nprobe: (x: own.LocalShared(&Int)) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let expected = shared_local_argument(MonoType::Ref {
        mutable: false,
        inner: Box::new(MonoType::Int(64)),
    });
    let annotations = probe_annotations(&module);

    // Act & Assert
    let annotation = annotations
        .first()
        .expect("fixture must expose the probe annotation");
    assert_eq!(
        probe_param_type(&face, annotation),
        expected,
        "qualified shared &Int argument must convert to a Ref(Int) type"
    );
}

#[test]
fn test_qualified_shared_alias_annotation_converts_fn_argument() {
    // Arrange: the qualified shared argument is a function type whose arrow cannot be a value expression.
    let module = parse_probe_module(
        "use std.ownership as own\nprobe: (x: own.LocalShared((Int) -> Int)) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let expected = shared_local_argument(MonoType::Fn {
        params: vec![MonoType::Int(64)],
        return_type: Box::new(MonoType::Int(64)),
    });
    let annotations = probe_annotations(&module);

    // Act & Assert
    let annotation = annotations
        .first()
        .expect("fixture must expose the probe annotation");
    assert_eq!(
        probe_param_type(&face, annotation),
        expected,
        "qualified shared function type argument must convert to Fn(Int) -> Int"
    );
}

#[test]
fn test_qualified_assert_type_family_is_visible_without_identity() {
    // Arrange: std.assert.Assert is a type family with no Nominal identity but is legally visible through its imported namespace.
    let source = "use std.assert\nCapped: (N: Int) -> Type = { _ok: std.assert.Assert(N > 0) }\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "qualified std.assert.Assert type family must be accepted without gaining a Nominal identity: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_error_type_family_is_visible_without_identity() {
    // Arrange: std.result.Error is a phantom type family accepted in path and call spellings after importing its namespace.
    let module = parse_probe_module(
        "use std.result\nprobe_path: (x: std.result.Error) -> Int = 0\nprobe_call: (x: std.result.Error(Int)) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let source = "use std.result\nprobe_path: (x: std.result.Error) -> Int = 0\nprobe_call: (x: std.result.Error(Int)) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);
    let error_identity = face.type_identity(WrittenTypeName::from_ast("std.result.Error"));

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "qualified std.result.Error type family must be accepted without gaining a module identity: {:?}",
        result.diagnostics
    );
    assert_eq!(
        error_identity, None,
        "std.result.Error must remain an undeclared phantom type family with no Nominal identity"
    );
    for annotation in probe_annotations(&module) {
        let param = probe_param_type(&face, annotation);
        match param {
            MonoType::Generic { name, .. } | MonoType::TypeRef(name) => assert!(
                name.module().is_empty(),
                "phantom Error conversion must not carry module identity: {}",
                name.project()
            ),
            other => panic!("phantom Error must convert to a flat type: {other:?}"),
        }
    }
}

#[test]
fn test_bare_assert_and_error_type_families_remain_accepted() {
    // Arrange: bare imported type-family names stay valid while qualified phantom visibility is added.
    let source = "use std.assert.{Assert}\nuse std.result.{Error}\nok_assert: (x: Assert(1 > 0)) -> Int = 0\nok_error: (x: Error) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "bare Assert and Error type families must remain accepted: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_qualified_unknown_type_names_still_report_e1003() {
    // Arrange: imported namespaces with unknown type names must still be rejected after accepting visible phantom families.
    let source = "use std.assert\nuse std.result\nbad_assert: (x: std.assert.Bogus) -> Int = 0\nbad_error: (x: std.result.Errorz) -> Int = 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let result = check_probe_unit(source);

    // Assert
    let unknown: Vec<&str> = result
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.code == "E1003")
        .map(|diagnostic| diagnostic.message.as_str())
        .collect();
    assert!(
        unknown.len() == 2
            && unknown.iter().any(|m| m.contains("Bogus"))
            && unknown.iter().any(|m| m.contains("Errorz")),
        "unknown qualified type names must still report E1003: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_structured_phantom_error_argument_matches_simple_flat_identity() {
    // Arrange: structured and simple qualified phantom Error arguments in the same imported namespace.
    let module = parse_probe_module(
        "use std.result\nprobe_structured: (x: std.result.Error(List(Int))) -> Int = 0\nprobe_simple: (x: std.result.Error(Int)) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let annotations = probe_annotations(&module);

    // Act
    let structured = probe_param_type(&face, annotations[0]);
    let simple = probe_param_type(&face, annotations[1]);

    // Assert
    assert_eq!(
        structured, simple,
        "structured phantom Error argument must match the simple flat conversion"
    );
    match &structured {
        MonoType::Generic { name, .. } | MonoType::TypeRef(name) => assert!(
            name.module().is_empty(),
            "structured phantom Error must not fabricate a module identity: {}",
            name.project()
        ),
        other => panic!("structured phantom Error must convert to a flat type: {other:?}"),
    }
}

#[test]
fn test_structured_phantom_error_diagnostics_match_simple_form() {
    // Arrange: the same function shape with structured and simple phantom Error arguments.
    let structured_source = "use std.result\nf: (x: std.result.Error(List(Int))) -> Int = (x: Error) => 0\nmain: () -> Void = { return }\nmain()\n";
    let simple_source = "use std.result\nf: (x: std.result.Error(Int)) -> Int = (x: Error) => 0\nmain: () -> Void = { return }\nmain()\n";

    // Act
    let structured = check_probe_unit(structured_source);
    let simple = check_probe_unit(simple_source);
    let structured_diags: Vec<(String, String)> = structured
        .diagnostics
        .iter()
        .map(|d| (d.code.clone(), d.message.clone()))
        .collect();
    let simple_diags: Vec<(String, String)> = simple
        .diagnostics
        .iter()
        .map(|d| (d.code.clone(), d.message.clone()))
        .collect();

    // Assert
    assert_eq!(
        structured_diags, simple_diags,
        "structured phantom Error must produce the same diagnostics as the simple form"
    );
    assert!(
        !structured
            .diagnostics
            .iter()
            .any(|d| d.message.contains("std.result.Error(")),
        "structured phantom Error must not materialize a module-qualified identity in diagnostics: {:?}",
        structured.diagnostics
    );
}

#[test]
fn test_structured_phantom_assert_argument_matches_simple_flat_identity() {
    // Arrange: structured Assert type-family argument and its simple form.
    let module = parse_probe_module(
        "use std.assert\nprobe_structured: (x: std.assert.Assert(List(Int))) -> Int = 0\nprobe_simple: (x: std.assert.Assert(Int)) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let annotations = probe_annotations(&module);
    let validation = check_probe_unit(
        "use std.assert\nCapped: (N: Int) -> Type = { _ok: std.assert.Assert(List(Int)) }\nmain: () -> Void = { return }\nmain()\n",
    );

    // Act
    let structured = probe_param_type(&face, annotations[0]);
    let simple = probe_param_type(&face, annotations[1]);

    // Assert
    assert_eq!(
        structured, simple,
        "structured phantom Assert argument must match the simple flat conversion"
    );
    match &structured {
        MonoType::Generic { name, .. } | MonoType::TypeRef(name) => assert!(
            name.module().is_empty(),
            "structured phantom Assert must not fabricate a module identity: {}",
            name.project()
        ),
        other => panic!("structured phantom Assert must convert to a flat type: {other:?}"),
    }
    assert!(
        !validation
            .diagnostics
            .iter()
            .any(|d| d.code == "E1003" || d.message.contains("std.assert.Assert(")),
        "structured Assert type family must remain accepted without module identity: {:?}",
        validation.diagnostics
    );
}

#[test]
fn test_structured_value_call_argument_keeps_flat_identity() {
    // Arrange: a qualified standard value function called with a structured type-looking argument and its simple form.
    let module = parse_probe_module(
        "use std.math\nprobe_structured: (x: std.math.abs(List(Int))) -> Int = 0\nprobe_simple: (x: std.math.abs(Int)) -> Int = 0\n",
    );
    let face = build_probe_face(&module);
    let annotations = probe_annotations(&module);

    // Act
    let structured = probe_param_type(&face, annotations[0]);
    let simple = probe_param_type(&face, annotations[1]);

    // Assert
    assert_eq!(
        structured, simple,
        "structured standard value call argument must match the simple flat conversion"
    );
    match &structured {
        MonoType::Generic { name, .. } | MonoType::TypeRef(name) => assert!(
            name.module().is_empty(),
            "standard value function name must not fabricate a module identity: {}",
            name.project()
        ),
        other => panic!(
            "standard value call must convert without fabricating a module identity: {other:?}"
        ),
    }
}
