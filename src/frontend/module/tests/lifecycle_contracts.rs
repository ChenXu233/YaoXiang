//! RFC-009 §1.2/§3.2 与 RFC-029：Dup/Drop 契约随类型导出并按身份恢复。
//!
//! 准入门（证明）：导出与导入必须保留同一目标和普通函数签名；直接驱动真实
//! Registry 生产面与查询面即可区分「保存了证明后契约」与「只有接口名字」。

use crate::ast::Module;
use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::types::TypeCheckResult;
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::trait_data::TraitMethodImplementation;
use crate::frontend::core::types::MonoType;
use crate::frontend::module::orchestrator::extract_module_info;
use crate::frontend::module::registry::ModuleRegistry;

fn export_module(
    namespace: &str,
    source: &str,
) -> crate::frontend::module::ModuleInfo {
    let tokens = tokenize(source).expect("contract export source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "contract export must parse: {:?}",
        parsed.errors
    );
    let module: Module = parsed.module;
    extract_module_info(namespace, &module, &TypeLevelNamespace::scan_one(&module))
}

fn export_probe(source: &str) -> crate::frontend::module::ModuleInfo {
    export_module("probe_lib", source)
}

fn exported_method<'a>(
    info: &'a mut crate::frontend::module::ModuleInfo,
    trait_name: &str,
    method_name: &str,
) -> &'a mut TraitMethodImplementation {
    info.exports
        .get_mut("ProbeHandle")
        .expect("valid export must be mutable in the negative fixture")
        .type_payload
        .as_mut()
        .expect("valid export must have a payload")
        .trait_implementations
        .iter_mut()
        .find(|implementation| implementation.trait_name == trait_name)
        .expect("valid export must contain the selected trait")
        .methods
        .get_mut(method_name)
        .expect("valid export must contain the selected method")
}

fn check_import_with_span(
    info: crate::frontend::module::ModuleInfo,
    type_name: &str,
) -> (TypeCheckResult, crate::util::span::Span) {
    let mut registry = ModuleRegistry::new();
    registry.register(info);
    let source = format!(
        "use probe_lib.{{{type_name}}}\n\
         main: () -> Void = {{ first = {type_name}(1); second = first; return }}"
    );
    let tokens = tokenize(&source).expect("contract import source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "contract import must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("contract_consumer");
    checker.env().module_registry = registry;
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    (result, parsed.module.span)
}

fn check_import(
    info: crate::frontend::module::ModuleInfo,
    type_name: &str,
) -> TypeCheckResult {
    check_import_with_span(info, type_name).0
}

fn assert_unproven_with_span(
    result: &TypeCheckResult,
    scenario: &str,
) {
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "E4023")
        .unwrap_or_else(|| panic!("{scenario} must be Unproven: {:?}", result.diagnostics));
    assert!(
        diagnostic.span.is_some_and(|span| !span.is_dummy()),
        "{scenario} must retain a source position: {diagnostic:?}"
    );
}

fn valid_probe_info() -> crate::frontend::module::ModuleInfo {
    export_probe(&valid_probe_source())
}

fn valid_probe_source() -> String {
    r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            return ProbeHandle(self.value)
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { return }
        "#
    .to_string()
}

fn valid_generic_probe_source() -> String {
    r#"
        ProbeHandle: (T: Type) -> Type = { value: Int, Dup(ProbeHandle(T)), Drop(ProbeHandle(T)), }
        ProbeHandle.dup: (T: Type) -> ((self: &ProbeHandle(T)) -> ProbeHandle(T)) = (self) => {
            return ProbeHandle(T)(self.value)
        }
        ProbeHandle.drop: (T: Type) -> ((self: ProbeHandle(T)) -> Void) = (self) => { return }
        "#
    .to_string()
}

fn generic_probe_type(module: &str) -> MonoType {
    MonoType::Generic {
        name: Nominal::item(module, "ProbeHandle").expect("generic ProbeHandle identity"),
        args: vec![MonoType::Int(64)],
    }
}

#[test]
fn test_trait_contract_export_restores_same_target_and_signature() {
    // Arrange
    let info = export_probe(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            return ProbeHandle(self.value)
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { return }
        "#,
    );
    let ty = MonoType::TypeRef(
        Nominal::item("probe_lib", "ProbeHandle").expect("ProbeHandle identity must be valid"),
    );

    // Act
    let mut registry = ModuleRegistry::new();
    registry.register(info);

    // Assert
    for (trait_name, method_name) in [("Dup", "dup"), ("Drop", "drop")] {
        let restored = registry
            .trait_implementation_for(trait_name, &ty)
            .unwrap_or_else(|| panic!("{trait_name} contract must survive export/import"));
        let method = &restored.methods[method_name];
        assert_eq!(
            method.target.as_deref(),
            Some(format!("probe_lib.ProbeHandle.{method_name}").as_str()),
            "restored {method_name} target must be the definition-side identity"
        );
        assert!(
            matches!(method.signature, MonoType::Fn { .. }),
            "restored {method_name} must retain its ordinary function signature"
        );
    }
}

#[test]
fn test_trait_contract_export_without_proof_has_no_callable_target() {
    // Arrange
    let info = export_probe("BrokenProbe: Type = { value: Int, Dup(BrokenProbe), }");

    // Act
    let payload = info.exports["BrokenProbe"]
        .type_payload
        .as_ref()
        .expect("the interface declaration itself must remain visible");

    // Assert
    assert!(
        payload.trait_implementations.is_empty(),
        "an interface without its proof must not export a callable contract"
    );
}

/// RFC-011 §2.4：跨模块使用的证明必须属于被调用的目标。
#[test]
fn test_trait_contract_import_rejects_substituted_target() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Drop", "drop").target = Some("other.release".into());

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "a different target cannot inherit proof");
}

/// RFC-011 §2.4：即使方法签名已通过，也不能从无限循环导出隐式调用证明。
#[test]
fn test_trait_contract_import_rejects_unproved_termination() {
    // Arrange
    let info =
        export_probe(&valid_probe_source().replace("{ return }", "{ while true { 1 }; return }"));

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "unproved termination");
}

/// RFC-011 §2.4：仅登记原生签名不能证明其运行时效果和失败语义。
#[test]
fn test_trait_contract_signature_only_native_target_is_unproven() {
    // Arrange
    let source = "Ticket: Type = { value: Int, Drop(Ticket), drop = release[0], }\nmain: () -> Void = { t = Ticket(1); return }\nmain()";
    let tokens = tokenize(source).expect("native declaration must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "native declaration must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("native_signature_only");
    checker
        .env()
        .add_native_signature("release", "(value: Self) -> Void")
        .expect("ordinary signature");
    let ty = checker
        .env()
        .get_native_signature("release")
        .expect("native callable")
        .clone();
    checker.env().add_var(
        "release".into(),
        crate::frontend::core::types::PolyType::mono(ty),
    );

    // Act
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert
    assert_unproven_with_span(&result, "native signature without execution contract");
}

/// RFC-011 §2.4：签名与目标存在，但证明缺失时，导入方不得自行恢复。
#[test]
fn test_trait_contract_import_rejects_missing_execution_evidence() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Dup", "dup").contract = None;

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "missing execution evidence");
}

/// RFC-011 §2.4：名义身份未变也不能将同一证明用于另一份签名。
#[test]
fn test_trait_contract_import_rejects_substituted_signature() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Drop", "drop").signature = MonoType::Fn {
        params: vec![generic_probe_type("probe_lib")],
        return_type: Box::new(MonoType::Void),
    };

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "an altered receiver cannot inherit proof");
}

#[test]
fn test_trait_contract_import_without_proof_is_unproven_with_span() {
    // Arrange
    let info = export_probe("BrokenProbe: Type = { value: Int, Dup(BrokenProbe), }");

    // Act
    let result = check_import(info, "BrokenProbe");

    // Assert
    assert_unproven_with_span(&result, "missing implementation proof");
}

#[test]
fn test_trait_contract_import_without_target_is_unproven_with_span() {
    // Arrange
    let mut info = valid_probe_info();
    info.exports
        .get_mut("ProbeHandle")
        .expect("valid export must be mutable in the negative fixture")
        .type_payload
        .as_mut()
        .expect("valid export must have a payload")
        .trait_implementations
        .iter_mut()
        .find(|implementation| implementation.trait_name == "Dup")
        .expect("valid export must have Dup")
        .methods
        .get_mut("dup")
        .expect("valid Dup export must have dup")
        .target = None;

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "missing Dup target");
}

#[test]
fn test_trait_contract_import_without_signature_is_unproven_with_span() {
    // Arrange
    let mut info = valid_probe_info();
    info.exports
        .get_mut("ProbeHandle")
        .expect("valid export must be mutable in the negative fixture")
        .type_payload
        .as_mut()
        .expect("valid export must have a payload")
        .trait_implementations
        .iter_mut()
        .find(|implementation| implementation.trait_name == "Dup")
        .expect("valid export must have Dup")
        .methods
        .remove("dup");

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "missing Dup signature");
}

#[test]
fn test_trait_contract_import_dup_borrowed_int_param_is_unproven() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Dup", "dup").signature = MonoType::Fn {
        params: vec![MonoType::Ref {
            inner: Box::new(MonoType::Int(64)),
            mutable: false,
        }],
        return_type: Box::new(MonoType::TypeRef(
            Nominal::item("probe_lib", "ProbeHandle").expect("ProbeHandle identity"),
        )),
    };

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "Dup borrowed Int receiver");
}

#[test]
fn test_trait_contract_import_dup_int_return_is_unproven() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Dup", "dup").signature = MonoType::Fn {
        params: vec![MonoType::Ref {
            inner: Box::new(MonoType::TypeRef(
                Nominal::item("probe_lib", "ProbeHandle").expect("ProbeHandle identity"),
            )),
            mutable: false,
        }],
        return_type: Box::new(MonoType::Int(64)),
    };

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "Dup Int return");
}

#[test]
fn test_trait_contract_import_drop_int_param_is_unproven() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Drop", "drop").signature = MonoType::Fn {
        params: vec![MonoType::Int(64)],
        return_type: Box::new(MonoType::Void),
    };

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "Drop Int receiver");
}

#[test]
fn test_trait_contract_import_drop_int_return_is_unproven() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Drop", "drop").signature = MonoType::Fn {
        params: vec![MonoType::TypeRef(
            Nominal::item("probe_lib", "ProbeHandle").expect("ProbeHandle identity"),
        )],
        return_type: Box::new(MonoType::Int(64)),
    };

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "Drop Int return");
}

#[test]
fn test_trait_contract_import_drop_borrow_receiver_is_unproven() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Drop", "drop").signature = MonoType::Fn {
        params: vec![MonoType::Ref {
            inner: Box::new(MonoType::TypeRef(
                Nominal::item("probe_lib", "ProbeHandle").expect("ProbeHandle identity"),
            )),
            mutable: false,
        }],
        return_type: Box::new(MonoType::Void),
    };

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert_unproven_with_span(&result, "Drop borrowed receiver");
}

#[test]
fn test_trait_contract_import_error_uses_consumer_span() {
    // Arrange
    let mut info = valid_probe_info();
    exported_method(&mut info, "Dup", "dup").target = None;

    // Act
    let (result, consumer_span) = check_import_with_span(info, "ProbeHandle");

    // Assert
    let diagnostic = result
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.code == "E4023")
        .expect("missing target must be rejected");
    assert_eq!(
        diagnostic.span,
        Some(consumer_span),
        "import-side contract errors must point into the consumer module, not its definition"
    );
}

#[test]
fn test_trait_contract_same_name_modules_keep_identity_targets() {
    // Arrange
    let left = export_module("left", &valid_probe_source());
    let right = export_module("right", &valid_probe_source());
    let local = export_module("consumer", &valid_probe_source());
    let mut registry = ModuleRegistry::new();
    for info in [left, right, local] {
        registry.register(info);
    }
    let local_traits = registry
        .trait_implementation_for(
            "Dup",
            &MonoType::TypeRef(
                Nominal::item("consumer", "ProbeHandle").expect("consumer identity"),
            ),
        )
        .expect("consumer Dup must restore")
        .clone();
    let mut local_table = crate::frontend::core::types::TraitTable::new();
    local_table.add_impl(local_traits);

    // Act
    let targets: Vec<String> = ["left", "right", "consumer"]
        .into_iter()
        .map(|module| {
            let ty = MonoType::TypeRef(
                Nominal::item(module, "ProbeHandle").expect("module ProbeHandle identity"),
            );
            crate::frontend::core::sema::layers::ownership::find_trait_implementation(
                &local_table,
                &registry,
                "Dup",
                &ty,
            )
            .and_then(|implementation| implementation.methods.get("dup"))
            .and_then(|method| method.target.clone())
            .expect("each identity must have a direct Dup target")
        })
        .collect();

    // Assert
    assert_eq!(
        targets,
        [
            "left.ProbeHandle.dup",
            "right.ProbeHandle.dup",
            "consumer.ProbeHandle.dup"
        ],
        "same bare type name must not steal another module's direct target"
    );
}

#[test]
fn test_trait_contract_generic_same_name_modules_keep_identity_targets() {
    // Arrange
    let source = valid_generic_probe_source();
    let left = export_module("left", &source);
    let right = export_module("right", &source);
    let local = export_module("consumer", &source);
    let mut registry = ModuleRegistry::new();
    for info in [left, right, local] {
        registry.register(info);
    }
    let local_traits = registry
        .trait_implementation_for("Dup", &generic_probe_type("consumer"))
        .expect("consumer generic Dup must restore")
        .clone();
    let mut local_table = crate::frontend::core::types::TraitTable::new();
    local_table.add_impl(local_traits);

    // Act
    let targets: Vec<String> = ["left", "right", "consumer"]
        .into_iter()
        .map(|module| {
            crate::frontend::core::sema::layers::ownership::find_trait_implementation(
                &local_table,
                &registry,
                "Dup",
                &generic_probe_type(module),
            )
            .and_then(|implementation| implementation.methods.get("dup"))
            .and_then(|method| method.target.clone())
            .expect("each generic identity must have its own direct Dup target")
        })
        .collect();

    // Assert
    assert_eq!(
        targets,
        [
            "left.ProbeHandle.dup",
            "right.ProbeHandle.dup",
            "consumer.ProbeHandle.dup"
        ],
        "same-bare-name generic types must not steal another module's direct target"
    );
}

#[test]
fn test_trait_contract_qualified_missing_proof_does_not_use_local_bare_name() {
    // Arrange
    let mut registry = ModuleRegistry::new();
    registry.register(export_module("left", &valid_probe_source()));
    let mut local_registry = ModuleRegistry::new();
    local_registry.register(export_module("consumer", &valid_probe_source()));
    let local_traits = local_registry
        .trait_implementation_for(
            "Dup",
            &MonoType::TypeRef(
                Nominal::item("consumer", "ProbeHandle").expect("consumer identity"),
            ),
        )
        .expect("consumer Dup fixture must exist")
        .clone();
    let mut local_table = crate::frontend::core::types::TraitTable::new();
    local_table.add_impl(local_traits);
    let missing = MonoType::TypeRef(
        Nominal::item("right", "ProbeHandle").expect("right ProbeHandle identity"),
    );

    // Act
    let implementation = crate::frontend::core::sema::layers::ownership::find_trait_implementation(
        &local_table,
        &registry,
        "Dup",
        &missing,
    );

    // Assert
    assert!(
        implementation.is_none(),
        "a qualified type without its own proof must not borrow a same-bare-name local proof"
    );
}

#[test]
fn test_trait_contract_import_missing_proof_rejects_local_same_name_in_check_module() {
    // Arrange
    let mut info = valid_probe_info();
    info.exports
        .get_mut("ProbeHandle")
        .expect("ProbeHandle export must exist")
        .type_payload
        .as_mut()
        .expect("ProbeHandle payload must exist")
        .trait_implementations
        .retain(|implementation| implementation.trait_name != "Dup");
    let mut registry = ModuleRegistry::new();
    registry.register(info);
    let source = "use probe_lib.{ProbeHandle}\nmain: () -> Void = { first = ProbeHandle(1); second = first; return }";
    let tokens = tokenize(source).expect("same-name import source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "same-name import source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("same_name_consumer");
    checker.env().module_registry = registry;
    let local_type =
        MonoType::TypeRef(Nominal::flat("ProbeHandle").expect("local ProbeHandle identity"));
    checker.env().trait_table.add_impl(
        crate::frontend::core::types::trait_data::TraitImplementation {
            trait_name: "Dup".to_string(),
            for_type_name: "ProbeHandle".to_string(),
            methods: std::collections::HashMap::from([(
                "dup".to_string(),
                TraitMethodImplementation {
                    contract: None,
                    signature: MonoType::Fn {
                        params: vec![MonoType::Ref {
                            mutable: false,
                            inner: Box::new(local_type.clone()),
                        }],
                        return_type: Box::new(local_type),
                    },
                    target: Some("consumer.ProbeHandle.dup".to_string()),
                    span: None,
                    declared_drop_body: false,
                },
            )]),
        },
    );

    // Act
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert
    assert_unproven_with_span(
        &result,
        "imported missing proof with valid local same-name contract",
    );
}

#[test]
fn test_trait_contract_generic_import_missing_proof_rejects_local_same_name() {
    // Arrange
    let mut info = export_module("probe_lib", &valid_generic_probe_source());
    info.exports
        .get_mut("ProbeHandle")
        .expect("generic ProbeHandle export must exist")
        .type_payload
        .as_mut()
        .expect("generic ProbeHandle payload must exist")
        .trait_implementations
        .retain(|implementation| implementation.trait_name != "Dup");
    let mut registry = ModuleRegistry::new();
    registry.register(info);
    let source = "use probe_lib.{ProbeHandle}\nmain: () -> Void = { first = ProbeHandle(Int)(1); second = first; return }";
    let tokens = tokenize(source).expect("generic same-name import source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "generic same-name import source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("generic_same_name_consumer");
    checker.env().module_registry = registry;
    let local_type = MonoType::Generic {
        name: Nominal::item("probe_lib", "ProbeHandle").expect("imported generic identity"),
        args: vec![MonoType::TypeRef(
            Nominal::flat("T").expect("generic method parameter identity"),
        )],
    };
    checker.env().trait_table.add_impl(
        crate::frontend::core::types::trait_data::TraitImplementation {
            trait_name: "Dup".to_string(),
            for_type_name: "ProbeHandle".to_string(),
            methods: std::collections::HashMap::from([(
                "dup".to_string(),
                TraitMethodImplementation {
                    contract: None,
                    declared_drop_body: false,
                    signature: MonoType::Fn {
                        params: vec![MonoType::Ref {
                            mutable: false,
                            inner: Box::new(local_type.clone()),
                        }],
                        return_type: Box::new(local_type),
                    },
                    target: Some("consumer.ProbeHandle.dup".to_string()),
                    span: None,
                },
            )]),
        },
    );

    // Act
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );

    // Assert
    assert_unproven_with_span(
        &result,
        "generic import missing proof with valid local same-name contract",
    );
}

#[test]
fn test_trait_contract_valid_import_produces_dup_plan_in_check_module() {
    // Arrange
    let info = valid_probe_info();

    // Act
    let result = check_import(info, "ProbeHandle");

    // Assert
    assert!(
        result.diagnostics.is_empty(),
        "valid imported proof must pass full check_module: {:?}",
        result.diagnostics
    );
    assert_eq!(
        result.release_plan.dups.len(),
        1,
        "the valid imported Dup contract must produce the consumer's Dup plan"
    );
}
