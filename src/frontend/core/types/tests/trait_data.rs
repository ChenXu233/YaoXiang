//! Trait 数据测试 — 基于语言规范 §3.5
//!
//! §3.5: 接口类型
//! TraitTable 的添加、查询、方法查找、实现管理

use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::{
    MonoType, TraitBound, TraitDefinition, TraitImplementation, TraitMethodImplementation,
    TraitMethodSignature, TraitTable,
};
use std::collections::HashMap;

// ===== TraitTable 基础操作 =====

#[test]
fn test_trait_table_new() {
    assert!(TraitTable::new().trait_names().next().is_none());
}

#[test]
fn test_trait_table_has_trait_returns_false_for_missing() {
    let table = TraitTable::new();
    assert!(
        !table.has_trait("Missing"),
        "empty table should not have any trait"
    );
}

#[test]
fn test_trait_table_get_trait_returns_none_for_missing() {
    let table = TraitTable::new();
    assert!(
        table.get_trait("Missing").is_none(),
        "empty table should return None"
    );
}

/// 病史：迁移句柄复制登记时只保留了 Dup，导致原本可用的 Clone 约束失效。
#[test]
fn test_trait_table_arc_preserves_both_copy_contracts() {
    // Arrange
    let table = TraitTable::with_std();
    let handle = MonoType::Generic {
        name: Nominal::flat("Arc").expect("builtin name"),
        args: vec![MonoType::Int(64)],
    };

    // Act
    let clone = table.satisfies("Clone", &handle);
    let dup = table.satisfies("Dup", &handle);

    // Assert
    assert!(clone, "Arc must retain its explicit Clone capability");
    assert!(dup, "Arc must still support implicit handle duplication");
}

/// RFC-011 §2.4：复制能力来自该名义类型自身的契约，不能从另一个模块借用。
#[test]
fn test_trait_table_foreign_type_cannot_inherit_builtin_dup() {
    // Arrange
    let table = TraitTable::with_std();
    let name = Nominal::item("other", "Arc").expect("qualified fixture name");
    let foreign = MonoType::Generic {
        name: name.clone(),
        args: vec![MonoType::Int(64)],
    };

    // Act
    let applied = table.satisfies("Dup", &foreign);
    let reference = table.satisfies("Dup", &MonoType::TypeRef(name));

    // Assert
    assert!(
        !applied,
        "other.Arc must not inherit the builtin Dup implementation"
    );
    assert!(
        !reference,
        "a qualified type reference must not fall back to its bare name"
    );
}

/// RFC-011 §2.4：局部句柄为否定事实，原子句柄的载荷还必须独立证明。
#[test]
fn test_trait_table_task_safe_policy_is_not_an_unconditional_impl() {
    // Arrange
    let mut env = crate::frontend::core::sema::environment::TypeEnvironment::new();
    crate::frontend::core::sema::add_std_traits(&mut env);
    let table = &env.trait_table;

    // Act
    let exposed = table
        .all_implementations()
        .filter(|((name, _), _)| name == "TaskSafe")
        .map(|((_, ty), _)| ty.as_str())
        .collect::<Vec<_>>();

    // Assert
    for name in [
        "std.ownership.LocalShared",
        "std.ownership.AtomicShared",
        "std.ownership.Weak",
    ] {
        assert!(
            !exposed.contains(&name),
            "{name} must not be advertised as unconditionally TaskSafe"
        );
    }
}

// ===== TraitTable 实现管理 =====

#[test]
fn test_trait_table_impl() {
    let mut table = TraitTable::new();
    table.add_impl(TraitImplementation {
        trait_name: "Clone".to_string(),
        for_type_name: "Point".to_string(),
        methods: HashMap::new(),
    });
    assert!(table.has_impl("Clone", "Point"));
    assert!(table.get_impl("Clone", "Point").is_some());
}

#[test]
fn test_trait_table_has_impl_returns_false_for_missing() {
    let table = TraitTable::new();
    assert!(
        !table.has_impl("Clone", "Point"),
        "empty table should not have impl"
    );
}

#[test]
fn test_trait_table_get_impl_returns_none_for_missing() {
    let table = TraitTable::new();
    assert!(
        table.get_impl("Clone", "Point").is_none(),
        "empty table should return None"
    );
}

// ===== TraitTable 方法查找 =====

#[test]
fn test_trait_table_get_method_impl() {
    let mut table = TraitTable::new();
    table.add_trait(TraitDefinition {
        name: "Clone".to_string(),
        methods: HashMap::new(),
        parent_traits: vec![],
        generic_params: vec![],
        span: None,
        is_marker: false,
    });
    let mut methods = HashMap::new();
    methods.insert(
        "clone".to_string(),
        TraitMethodImplementation::signature_only(MonoType::Fn {
            params: vec![MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                    .expect("type name must be bare and non-empty"),
            )],
            return_type: Box::new(MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                    .expect("type name must be bare and non-empty"),
            )),
        }),
    );
    table.add_impl(TraitImplementation {
        trait_name: "Clone".to_string(),
        for_type_name: "Point".to_string(),
        methods,
    });
    let method = table.get_method_impl("Clone", "Point", "clone");
    assert!(method.is_some(), "should find clone method");
    assert!(
        matches!(method.unwrap(), MonoType::Fn { .. }),
        "method should be Fn type"
    );
}

#[test]
fn test_trait_table_get_method_impl_missing_method() {
    let mut table = TraitTable::new();
    table.add_impl(TraitImplementation {
        trait_name: "Clone".to_string(),
        for_type_name: "Point".to_string(),
        methods: HashMap::new(),
    });
    let method = table.get_method_impl("Clone", "Point", "nonexistent");
    assert!(method.is_none(), "should return None for missing method");
}

#[test]
fn test_trait_table_get_method_impl_missing_trait() {
    let table = TraitTable::new();
    let method = table.get_method_impl("Missing", "Point", "clone");
    assert!(method.is_none(), "should return None for missing trait");
}

#[test]
fn test_trait_table_get_method_impl_missing_type() {
    let mut table = TraitTable::new();
    table.add_trait(TraitDefinition {
        name: "Clone".to_string(),
        methods: HashMap::new(),
        parent_traits: vec![],
        generic_params: vec![],
        span: None,
        is_marker: false,
    });
    let method = table.get_method_impl("Clone", "MissingType", "clone");
    assert!(method.is_none(), "should return None for missing type");
}

// ===== TraitTable 多 trait 管理 =====

#[test]
fn test_trait_table_trait_names() {
    let mut table = TraitTable::new();
    table.add_trait(TraitDefinition {
        name: "A".to_string(),
        methods: HashMap::new(),
        parent_traits: vec![],
        generic_params: vec![],
        span: None,
        is_marker: false,
    });
    table.add_trait(TraitDefinition {
        name: "B".to_string(),
        methods: HashMap::new(),
        parent_traits: vec![],
        generic_params: vec![],
        span: None,
        is_marker: false,
    });
    let names: Vec<&String> = table.trait_names().collect();
    assert_eq!(names.len(), 2, "should have 2 trait names");
    assert!(names.contains(&&"A".to_string()), "should contain A");
    assert!(names.contains(&&"B".to_string()), "should contain B");
}

// ===== TraitMethodSignature 测试 =====

#[test]
fn test_trait_method_signature_creation() {
    let sig = TraitMethodSignature {
        name: "clone".to_string(),
        params: vec![MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                .expect("type name must be bare and non-empty"),
        )],
        return_type: MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                .expect("type name must be bare and non-empty"),
        ),
        is_static: false,
    };
    assert!(!sig.is_static);
    assert_eq!(sig.name, "clone");
    assert_eq!(sig.params.len(), 1, "should have 1 param");
    assert_eq!(
        sig.return_type,
        MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                .expect("type name must be bare and non-empty")
        )
    );
}

#[test]
fn test_trait_method_signature_static() {
    let sig = TraitMethodSignature {
        name: "new".to_string(),
        params: vec![],
        return_type: MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                .expect("type name must be bare and non-empty"),
        ),
        is_static: true,
    };
    assert!(sig.is_static, "should be static");
    assert!(sig.params.is_empty(), "static method should have no params");
}

// ===== TraitDefinition 测试 =====

#[test]
fn test_trait_definition_with_parents() {
    let def = TraitDefinition {
        name: "PartialOrd".to_string(),
        methods: HashMap::new(),
        parent_traits: vec!["Eq".to_string()],
        generic_params: vec![],
        span: None,
        is_marker: false,
    };
    assert_eq!(def.parent_traits[0], "Eq");
    assert_eq!(def.parent_traits.len(), 1);
}

#[test]
fn test_trait_definition_with_generic_params() {
    let def = TraitDefinition {
        name: "From".to_string(),
        methods: HashMap::new(),
        parent_traits: vec![],
        generic_params: vec!["T".to_string()],
        span: None,
        is_marker: false,
    };
    assert_eq!(def.generic_params.len(), 1, "should have 1 generic param");
    assert_eq!(def.generic_params[0], "T");
}

// ===== TraitBound 测试 =====

#[test]
fn test_trait_bound() {
    let b = TraitBound {
        trait_name: "Clone".to_string(),
        self_type: MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("T")))
                .expect("type name must be bare and non-empty"),
        ),
    };
    assert_eq!(b.trait_name, "Clone");
    assert_eq!(
        b.self_type,
        MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("T")))
                .expect("type name must be bare and non-empty")
        )
    );
}

#[test]
fn test_trait_bound_equality() {
    let b1 = TraitBound {
        trait_name: "Clone".to_string(),
        self_type: MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("T")))
                .expect("type name must be bare and non-empty"),
        ),
    };
    let b2 = TraitBound {
        trait_name: "Clone".to_string(),
        self_type: MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&("T")))
                .expect("type name must be bare and non-empty"),
        ),
    };
    assert_eq!(b1, b2, "identical bounds should be equal");
}

// ===== TraitImplementation 测试 =====

#[test]
fn test_trait_implementation_creation() {
    let mut methods = HashMap::new();
    methods.insert(
        "clone".to_string(),
        TraitMethodImplementation::signature_only(MonoType::Fn {
            params: vec![],
            return_type: Box::new(MonoType::TypeRef(
                Nominal::flat(AsRef::<str>::as_ref(&("Self")))
                    .expect("type name must be bare and non-empty"),
            )),
        }),
    );
    let impl_ = TraitImplementation {
        trait_name: "Clone".to_string(),
        for_type_name: "Point".to_string(),
        methods,
    };
    assert_eq!(impl_.trait_name, "Clone");
    assert_eq!(impl_.for_type_name, "Point");
    assert!(impl_.methods.contains_key("clone"));
}

#[test]
fn test_dup_contract_two_distinct_probe_types_register_from_source() {
    // Arrange
    let source = r#"
        ProbeLeft: Type = { value: Int, Dup(ProbeLeft), }
        ProbeLeft.dup: (self: &ProbeLeft) -> ProbeLeft = {
            return ProbeLeft(self.value)
        }
        ProbeRight: Type = { value: Int, Dup(ProbeRight), }
        ProbeRight.dup: (self: &ProbeRight) -> ProbeRight = {
            return ProbeRight(self.value)
        }
    "#;
    let tokens =
        crate::frontend::core::lexer::tokenize(source).expect("Probe Dup source must tokenize");
    let parsed = crate::frontend::core::parser::parse(&tokens);
    assert!(
        !parsed.has_errors,
        "Probe Dup source must parse: {:?}",
        parsed.errors
    );

    // Act
    let mut checker = TypeChecker::new("probe_contract");
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "proven Dup implementations must typecheck: {:?}",
        result.diagnostics
    );
    for type_name in ["ProbeLeft", "ProbeRight"] {
        let implementation = result
            .trait_table
            .get_impl("Dup", type_name)
            .unwrap_or_else(|| panic!("{type_name} must have a Dup implementation"));
        assert!(
            implementation.methods.contains_key("dup"),
            "{type_name} must register its proven dup signature"
        );
        let method = &implementation.methods["dup"];
        assert_eq!(
            method.target.as_deref(),
            Some(format!("{type_name}.dup").as_str()),
            "each Probe name must keep its own direct target"
        );
        assert!(
            matches!(
                &method.signature,
                MonoType::Fn { params, return_type }
                    if matches!(params.as_slice(), [MonoType::Ref { mutable: false, .. }])
                        && matches!(**return_type, MonoType::TypeRef(_))
            ),
            "dup must have the ordinary (&Self) -> Self signature"
        );
    }
}

#[test]
fn test_dup_contract_external_decoy_does_not_replace_proven_candidate() {
    // Arrange
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), dup = decoy_dup[0], }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            return ProbeHandle(self.value)
        }
    "#;
    let tokens = crate::frontend::core::lexer::tokenize(source)
        .expect("external decoy source must tokenize");
    let parsed = crate::frontend::core::parser::parse(&tokens);
    assert!(
        !parsed.has_errors,
        "external decoy source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("external_decoy");
    checker
        .env()
        .add_native_signature("decoy_dup", "(self: Self) -> Self")
        .expect("decoy native signature must register");
    let decoy_ty = checker
        .env()
        .get_native_signature("decoy_dup")
        .expect("decoy signature must be readable")
        .clone();
    checker.env().add_var(
        "decoy_dup".to_string(),
        crate::frontend::core::types::PolyType::mono(decoy_ty),
    );

    // Act
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "the ordinary candidate must prove Dup: {:?}",
        result.diagnostics
    );
    let target = result
        .trait_table
        .get_impl("Dup", "ProbeHandle")
        .and_then(|implementation| implementation.methods.get("dup"))
        .and_then(|method| method.target.as_deref());
    assert_eq!(
        target,
        Some("ProbeHandle.dup"),
        "a mismatched external candidate must not steal the ordinary proven target"
    );
}

#[test]
fn test_dup_contract_positions_candidate_keeps_bound_signature_and_target() {
    // Arrange
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), dup = positioned_dup[0, 1], }
    "#;
    let tokens =
        crate::frontend::core::lexer::tokenize(source).expect("positions source must tokenize");
    let parsed = crate::frontend::core::parser::parse(&tokens);
    assert!(
        !parsed.has_errors,
        "positions source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("positions_candidate");
    checker
        .env()
        .add_native_signature(
            "positioned_dup",
            "(left: Int, right: Int, self: &Self) -> Self",
        )
        .expect("positions native signature must register");
    checker
        .dependent_type_env
        .register_effect_spec(crate::std::EffectSpec::runtime(
            "positioned_dup",
            crate::std::CallStep::Scalar,
        ));
    let native = checker
        .env()
        .get_native_signature("positioned_dup")
        .expect("positions signature must be readable")
        .clone();
    checker.env().add_var(
        "positioned_dup".to_string(),
        crate::frontend::core::types::PolyType::mono(native),
    );

    // Act
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "bound candidate must prove Dup: {:?}",
        result.diagnostics
    );
    let method = result
        .trait_table
        .get_impl("Dup", "ProbeHandle")
        .and_then(|implementation| implementation.methods.get("dup"))
        .expect("positions Dup method must exist");
    assert_eq!(
        method.target.as_deref(),
        Some("positioned_dup"),
        "candidate must carry its external target"
    );
    assert!(
        matches!(&method.signature, MonoType::Fn { params, .. } if params.len() == 1),
        "both bound positions must be removed from the candidate signature: {:?}",
        method.signature
    );
}

#[test]
fn test_dup_contract_duplicate_signature_keeps_candidate_target_aligned() {
    // Arrange
    let mut env = crate::frontend::core::sema::environment::TypeEnvironment::default();
    env.add_method_binding(
        "ProbeHandle",
        "dup",
        crate::frontend::core::types::MonoType::Void,
    );
    let self_type = crate::frontend::core::types::MonoType::TypeRef(
        crate::frontend::core::types::identity::Nominal::flat("ProbeHandle")
            .expect("ProbeHandle identity"),
    );
    let signature = crate::frontend::core::types::MonoType::Fn {
        params: vec![crate::frontend::core::types::MonoType::Ref {
            mutable: false,
            inner: Box::new(self_type.clone()),
        }],
        return_type: Box::new(self_type),
    };

    // Act
    let external = env.add_external_method_overload(
        "ProbeHandle",
        "dup",
        signature.clone(),
        "positioned_dup".to_string(),
    );
    let duplicate = env.add_method_overload_with_params(
        "ProbeHandle",
        "dup",
        signature,
        vec!["self".to_string()],
    );

    // Assert
    assert!(external.is_some(), "first external candidate must register");
    assert!(
        duplicate.is_none(),
        "same-signature candidate must be deduplicated"
    );
    let key = env
        .resolve_method_key("ProbeHandle", "dup")
        .expect("method identity must resolve");
    let group = env.overload_group(&key).expect("overload group must exist");
    assert_eq!(
        group.candidates.len(),
        1,
        "duplicate signature must not shift ordinals"
    );
    assert_eq!(
        group.targets,
        [Some("positioned_dup".to_string())],
        "dedup must preserve the candidate's own target"
    );
}

#[test]
fn test_method_overload_three_columns_survive_snapshot_injection() {
    // Arrange
    let key =
        crate::frontend::core::types::identity::DefPath::method("probe", "ProbeHandle", "dup");
    let group = crate::frontend::core::sema::environment::MethodOverloadCandidates {
        candidates: vec![MonoType::Int(64), MonoType::Bool],
        param_names: vec![vec!["left".to_string()], vec!["right".to_string()]],
        targets: vec![Some("probe_dup".to_string()), None],
    };
    let mut env = crate::frontend::core::sema::environment::TypeEnvironment::default();
    env.inject_method_overloads(vec![(key.clone(), group)]);

    // Act
    let snapshot = env.method_overload_snapshot();
    let mut imported = crate::frontend::core::sema::environment::TypeEnvironment::default();
    imported.inject_method_overloads(snapshot);

    // Assert
    let restored = imported
        .overload_group(&key)
        .expect("injected overload group must exist");
    assert_eq!(
        restored.candidates.len(),
        2,
        "two signatures must survive injection"
    );
    assert_eq!(
        restored.param_names.len(),
        restored.candidates.len(),
        "parameter names must stay aligned"
    );
    assert_eq!(
        restored.targets.len(),
        restored.candidates.len(),
        "targets must stay aligned"
    );
    assert_eq!(
        restored.targets,
        [Some("probe_dup".to_string()), None],
        "target order must follow candidate order"
    );
}

#[test]
#[should_panic(expected = "候选组 targets 必须等长")]
fn test_method_overload_mismatched_targets_rejected() {
    // Arrange
    let key =
        crate::frontend::core::types::identity::DefPath::method("probe", "ProbeHandle", "dup");
    let malformed = crate::frontend::core::sema::environment::MethodOverloadCandidates {
        candidates: vec![MonoType::Int(64)],
        param_names: vec![vec!["self".to_string()]],
        targets: Vec::new(),
    };
    let mut env = crate::frontend::core::sema::environment::TypeEnvironment::default();

    // Act / Assert: the append invariant rejects the malformed third column.
    env.inject_method_overloads(vec![(key, malformed)]);
}
