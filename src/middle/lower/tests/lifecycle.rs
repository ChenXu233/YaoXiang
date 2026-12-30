//! RFC-009 §1.2、§2.4 与 §3.2：类型化 Dup/Drop 的普通调用降级。
//!
//! 准入门（证明）：只有真实源码经接口证明注册的 ProbeHandle 才能产生调用；
//! 直接检查完整 typecheck → lower 链是区分「名字被当作 Dup」与「实现驱动调用」
//! 的最便宜观察点，正确替代实现不会因指令文本或槽位布局而失败。

use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::layers::ownership::{ReleasePlan, TypedDrop};
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::sema::types::TypeCheckResult;
use crate::frontend::core::types::{identity::Nominal, MonoType};
use crate::frontend::module::orchestrator::extract_module_info;
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::ir::ir::{
    BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand, ValueId,
    ValueInfo,
};
use crate::middle::lower::AstToIrGenerator;
use crate::util::span::Span;
use std::collections::HashSet;

const PROBE_CONTRACT: &str = r#"
    ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
    ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
        return ProbeHandle(self.value)
    }
    ProbeHandle.drop: (self: ProbeHandle) -> Void = { return }
"#;

fn typecheck_probe(source: &str) -> TypeCheckResult {
    let tokens = tokenize(source).expect("lifecycle probe must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "lifecycle probe must parse: {:?}",
        parsed.errors
    );
    TypeChecker::new("lifecycle_probe").check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    )
}

fn interface_proofs(
    source: &str
) -> Vec<crate::frontend::core::sema::environment::ImplementationProof> {
    let tokens = tokenize(source).expect("interface proof source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "interface proof source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("lifecycle_probe");
    checker.collect_signatures(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
        &std::collections::HashMap::new(),
    );
    checker.finalize_interface_instantiations();
    checker.env().implementation_proofs.clone()
}

fn compile_probe_with_plan(source: &str) -> (ModuleIR, ReleasePlan) {
    let tokens = tokenize(source).expect("lifecycle probe must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "lifecycle probe must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("lifecycle_probe");
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    assert!(
        result.diagnostics.is_empty(),
        "lifecycle probe must typecheck: {:?}",
        result.diagnostics
    );
    let module = AstToIrGenerator::new_with_type_result(
        &result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    )
    .generate_module_ir(&parsed.module)
    .expect("lifecycle probe must lower");
    (module, result.release_plan)
}

fn compile_probe(source: &str) -> ModuleIR {
    compile_probe_with_plan(source).0
}

fn compile_imported_probe(
    source: &str,
    library_source: &str,
) -> ModuleIR {
    let library_tokens = tokenize(library_source).expect("lifecycle library must tokenize");
    let library = parse_with_probe(&library_tokens, &SemanticProbe);
    assert!(
        !library.has_errors,
        "lifecycle library must parse: {:?}",
        library.errors
    );
    let info = extract_module_info(
        "probe_lib",
        &library.module,
        &TypeLevelNamespace::scan_one(&library.module),
    );
    let tokens = tokenize(source).expect("lifecycle import source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "lifecycle import source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("lifecycle_import_probe");
    checker.env().module_registry.register(info);
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    assert!(
        result.diagnostics.is_empty(),
        "lifecycle import source must typecheck: {:?}",
        result.diagnostics
    );
    let registry = checker.env().module_registry.clone();
    let mut generator = AstToIrGenerator::new_with_type_result(
        &result,
        registry,
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    );
    generator.seed_cross_file_types(&[("", &library.module), ("", &parsed.module)]);
    generator.seed_cross_file_globals(&[("probe_lib.resource".to_string(), 0)]);
    generator
        .generate_module_ir(&parsed.module)
        .expect("lifecycle import source must lower")
}

fn imported_probe_library() -> String {
    format!("{PROBE_CONTRACT}\nresource: ProbeHandle = ProbeHandle(1)")
}

fn assert_local_dup_drop(
    instructions: &[Instruction],
    dup_target: &str,
    drop_target: &str,
) {
    let slot = instructions
        .iter()
        .find_map(|instruction| match instruction {
            Instruction::Call {
                dst: Some(Operand::Local(slot)),
                func: Operand::Const(ConstValue::String(target)),
                ..
            } if target == dup_target => Some(*slot),
            _ => None,
        })
        .unwrap_or_else(|| panic!("local assignment must store the Dup result: {instructions:?}"));
    assert!(
        instructions.iter().any(|instruction| matches!(
            instruction,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(target)),
                args,
                ..
            } if target == drop_target && args.as_slice() == [Operand::Local(slot)]
        )),
        "local owner must execute exactly the qualified user Drop: {instructions:?}"
    );
    assert!(
        instructions.iter().all(|instruction| !matches!(
            instruction,
            Instruction::Drop {
                src: Operand::Global(_),
                ..
            }
        )),
        "the global root must not be dropped by a local assignment: {instructions:?}"
    );
}

fn assert_typed_dup_drop_chain(
    function: &FunctionIR,
    load: &Instruction,
    dup_target: &str,
    drop_target: &str,
) {
    let instructions: Vec<Instruction> = function.all_instructions().cloned().collect();
    let source = match load {
        Instruction::LoadUpvalue { dst, .. }
        | Instruction::Load {
            dst,
            src: Operand::Global(_),
            ..
        } => dst,
        other => panic!("chain must start at an Upvalue/Global load: {other:?}"),
    };
    let dup_result = instructions
        .iter()
        .find_map(|instruction| match instruction {
            Instruction::Call {
                dst: Some(result),
                func: Operand::Const(ConstValue::String(target)),
                args,
                ..
            } if target == dup_target && args.as_slice() == std::slice::from_ref(source) => {
                Some(result)
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Dup must consume the loaded SSA {source:?}: {instructions:?}"));
    assert_ne!(
        dup_result, source,
        "Dup source and result must be distinct SSA values: {instructions:?}"
    );
    let FunctionBody::Code { values, .. } = &function.body else {
        panic!("lifecycle chain must belong to a code function")
    };
    let Operand::Value(id) = source else {
        panic!("loaded Dup source must be an SSA value: {source:?}")
    };
    let source_type = &values[id.0 as usize].ty;
    assert!(
        !crate::middle::ir::ir::is_explicit_unknown_type(source_type),
        "the loaded Dup source must carry a concrete type, got {source_type:?}"
    );
    assert!(
        instructions.iter().any(|instruction| matches!(
            instruction,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(target)),
                args,
                ..
            } if target == drop_target && args.as_slice() == std::slice::from_ref(dup_result)
        )),
        "user Drop must consume the Dup result {dup_result:?}: {instructions:?}; values={values:?}"
    );
}

fn function_instructions<'a>(
    module: &'a ModuleIR,
    name: &str,
) -> &'a [Instruction] {
    let function = module
        .functions
        .iter()
        .find(|function| function.name == name)
        .unwrap_or_else(|| panic!("missing function {name}"));
    match &function.body {
        FunctionBody::Code { blocks, .. } => blocks[0].instructions.as_slice(),
        FunctionBody::TypeDecl { .. } => panic!("{name} must be a code function"),
    }
}

fn all_function_instructions<'a>(
    module: &'a ModuleIR,
    name: &str,
) -> Vec<&'a Instruction> {
    module
        .functions
        .iter()
        .find(|function| function.name == name)
        .unwrap_or_else(|| panic!("missing function {name}"))
        .all_instructions()
        .collect()
}

fn assert_drop_before_ret(
    instructions: &[Instruction],
    scenario: &str,
) {
    let drop = instructions.iter().position(|instruction| {
        matches!(
            instruction,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(target)),
                ..
            } if target == "ProbeHandle.drop"
        )
    });
    let ret = instructions
        .iter()
        .position(|instruction| matches!(instruction, Instruction::Ret { .. }));
    assert!(
        matches!((drop, ret), (Some(drop), Some(ret)) if drop < ret),
        "{scenario}: Drop must precede Ret: {instructions:?}"
    );
}

fn try_failure_instructions(function: &FunctionIR) -> Vec<Instruction> {
    let blocks = function.blocks();
    let failure = blocks.iter().find(|block| {
        block.instructions.iter().any(|instruction| {
            matches!(
                instruction,
                Instruction::Call {
                    func: Operand::Const(ConstValue::String(target)),
                    ..
                } if target.ends_with(".from_error")
            )
        })
    });
    let failure = failure.expect("? failure path must rebuild its error before Ret");
    let mut instructions = failure.instructions.clone();
    if !instructions
        .iter()
        .any(|instruction| matches!(instruction, Instruction::Ret { .. }))
    {
        assert_eq!(
            failure.successors.len(),
            1,
            "a failure block without Ret must have one continuation: {failure:?}"
        );
        let continuation = blocks
            .iter()
            .find(|block| block.label == failure.successors[0])
            .expect("failure continuation must exist");
        instructions.extend(continuation.instructions.clone());
    }
    instructions
}

fn contract_call_count(
    instructions: &[Instruction],
    expected: &str,
) -> usize {
    instructions
        .iter()
        .filter(|instruction| {
            matches!(
                instruction,
                Instruction::Call {
                    func: Operand::Const(ConstValue::String(target)),
                    ..
                } if target == expected
            )
        })
        .count()
}

fn candidate_generator() -> AstToIrGenerator {
    let tokens = tokenize(PROBE_CONTRACT).expect("candidate contract must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "candidate contract must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("lifecycle_probe");
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    assert!(
        result.diagnostics.is_empty(),
        "candidate contract must typecheck: {:?}",
        result.diagnostics
    );
    AstToIrGenerator::new_with_type_result(
        &result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    )
}

fn probe_type() -> MonoType {
    MonoType::TypeRef(Nominal::flat("ProbeHandle").expect("ProbeHandle must be a bare name"))
}

fn direct_call_value() -> Instruction {
    Instruction::Call {
        dst: Some(Operand::Value(ValueId(0))),
        func: Operand::Const(ConstValue::String("make".to_string())),
        args: Vec::new(),
        span: Span::dummy(),
        def: None,
    }
}

fn direct_call_block() -> BasicBlock {
    BasicBlock {
        label: 0,
        instructions: vec![direct_call_value()],
        successors: Vec::new(),
    }
}

fn candidate_values(count: usize) -> Vec<ValueInfo> {
    (0..count)
        .map(|_| ValueInfo {
            ty: probe_type(),
            debug_name: None,
            defining_block: 0,
        })
        .collect()
}

/// RFC-011 §2.4：普通声明也须验证被调者，签名匹配不能补出其终止证据。
#[test]
fn test_drop_contract_local_unproved_callee_is_rejected() {
    // Arrange
    let source = r#"Handle: Type = { value: Int, Drop(Handle), }
unbounded: (n: Int) -> Void = { while true { n }; return }
Handle.drop: (self: Handle) -> Void = { unbounded(self.value); return }
main: () -> Void = { h = Handle(1); return }
main()"#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some_and(|span| !span.is_dummy())),
        "implicit Drop cannot inherit a signature-only callee proof: {:?}",
        result.diagnostics
    );
}

/// RFC-009 §1.2：普通输出不是复制资源的步骤，不能被隐式 Dup 隐藏。
#[test]
fn test_dup_contract_cannot_hide_output_in_helper() {
    // Arrange
    let source = r#"use std.io
Ticket: Type = { value: Int, Dup(Ticket), }
emit: (n: Int) -> Void = { io.println(n) }
Ticket.dup: (self: &Ticket) -> Ticket = { emit(self.value); return Ticket(self.value) }
main: () -> Void = { a = Ticket(1); b = a; return }
main()"#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some_and(|s| !s.is_dummy())),
        "a business effect is not evidence for implicit duplication: {:?}",
        result.diagnostics
    );
}

/// RFC-011 §2.4：未返回的局部值在作用域退出时析构，形成实际调用回边。
#[test]
fn test_drop_contract_rejects_implicit_self_recursion() {
    // Arrange
    let source = r#"Ticket: Type = { value: Int, Drop(Ticket), }
Ticket.drop: (self: Ticket) -> Void = { again = Ticket(self.value); return }
main: () -> Void = { t = Ticket(1); return }
main()"#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some_and(|s| !s.is_dummy())),
        "dropping the local calls the same unproved method: {:?}",
        result.diagnostics
    );
}

/// RFC-011 §2.4：资源更新之后发生普通算术错误时，不能让半份复制逃避结算。
#[test]
fn test_dup_contract_rejects_update_before_fallible_expression() {
    // Arrange
    let source = r#"mut holders = 1
Ticket: Type = { value: Int, Dup(Ticket), }
Ticket.dup: (self: &Ticket) -> Ticket = {
    holders = holders + 1
    return Ticket(self.value + 1)
}
main: () -> Void = { a = Ticket(9223372036854775807); b = a; return }
main()"#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some_and(|s| !s.is_dummy())),
        "checked addition can fail after updating holders: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_dup_lowering_assignment_emits_contract_call() {
    // Arrange
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            return ProbeHandle(self.value)
        }
        main: () -> Void = {
            first = ProbeHandle(1)
            second = first
            return
        }
    "#;

    // Act
    let module = compile_probe(source);
    let instructions = function_instructions(&module, "main");

    // Assert
    assert!(
        instructions.iter().any(|instruction| matches!(
            instruction,
            Instruction::Call {
                func: Operand::Const(ConstValue::String(target)),
                args,
                ..
            } if target == "ProbeHandle.dup" && args.len() == 1
        )),
        "assignment of a proven Dup value must call ProbeHandle.dup: {instructions:?}"
    );
}

#[test]
fn test_dup_lowering_repeated_consume_preserves_source() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        take: (value: ProbeHandle) -> Void = {{ return }}\n\
        main: () -> Void = {{\n\
            value = ProbeHandle(1)\n\
            take(value)\n\
            take(value)\n\
            return\n\
        }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions = function_instructions(&module, "main");

    // Assert
    assert_eq!(
        contract_call_count(instructions, "ProbeHandle.dup"),
        2,
        "two by-value Consume sites must each call dup and leave the source readable"
    );
}

#[test]
fn test_dup_lowering_borrow_argument_skips_dup() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        read: (value: &ProbeHandle) -> Int = {{ return value.value }}\n\
        main: () -> Void = {{\n\
            value = ProbeHandle(1)\n\
            observed = read(value)\n\
            return\n\
        }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions = function_instructions(&module, "main");

    // Assert
    assert_eq!(
        contract_call_count(instructions, "ProbeHandle.dup"),
        0,
        "Borrow argument must not be disguised as Consume plus representation clone"
    );
}

#[test]
fn test_dup_lowering_method_consume_receiver_uses_var_occurrence() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        ProbeHandle.consume: (self: ProbeHandle) -> Int = {{ return self.value }}\n\
        main: () -> Void = {{ value = ProbeHandle(1); value.consume() }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions = function_instructions(&module, "main");

    // Assert
    assert_eq!(
        contract_call_count(instructions, "ProbeHandle.dup"),
        1,
        "by-value receiver must consume the Dup plan at the receiver occurrence"
    );
}

#[test]
fn test_dup_lowering_method_borrow_receiver_skips_dup() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        ProbeHandle.read: (self: &ProbeHandle) -> Int = {{ return self.value }}\n\
        main: () -> Void = {{ value = ProbeHandle(1); value.read() }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions = function_instructions(&module, "main");

    // Assert
    assert_eq!(
        contract_call_count(instructions, "ProbeHandle.dup"),
        0,
        "borrow receiver must not create an owning Dup temporary"
    );
}

#[test]
fn test_dup_lowering_return_emits_dup_for_source() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        identity: (value: ProbeHandle) -> ProbeHandle = {{\n\
            return value\n\
        }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions = function_instructions(&module, "identity");

    // Assert
    assert_eq!(
        contract_call_count(instructions, "ProbeHandle.dup"),
        1,
        "returning a Dup parameter must duplicate the returned holder"
    );
}

#[test]
fn test_dup_lowering_spawn_upvalue_releases_consume_temporary() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        consume: (value: ProbeHandle) -> Void = {{ return }}\n\
        noop: () -> Void = {{ return }}\n\
        main: () -> Void = {{ resource = ProbeHandle(1); result = spawn {{ consume(resource); noop() }}; return }}"
    );

    // Act
    let module = compile_probe(&source);
    let closure = module
        .functions
        .iter()
        .find(|function| {
            function
                .all_instructions()
                .any(|instruction| matches!(instruction, Instruction::LoadUpvalue { .. }))
        })
        .expect("spawn task must load its captured ProbeHandle");
    let load = closure
        .all_instructions()
        .find(|instruction| matches!(instruction, Instruction::LoadUpvalue { .. }))
        .expect("the upvalue chain must have a load")
        .clone();
    let instructions: Vec<Instruction> = closure.all_instructions().cloned().collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.dup"),
        1,
        "the captured Dup value must create one owning Consume temporary: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        1,
        "the upvalue Consume temporary must execute its user Drop once: {instructions:?}"
    );
    assert_typed_dup_drop_chain(closure, &load, "ProbeHandle.dup", "ProbeHandle.drop");
}

#[test]
fn test_dup_lowering_global_releases_consume_temporary() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        resource: ProbeHandle = ProbeHandle(1)\n\
        consume: (value: ProbeHandle) -> Int = {{ return value.value }}\n\
        main: () -> Void = {{ observed = consume(resource); return }}"
    );

    // Act
    let module = compile_probe(&source);
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("global Consume must have a main function");
    let load = main
        .all_instructions()
        .find(|instruction| {
            matches!(
                instruction,
                Instruction::Load {
                    src: Operand::Global(_),
                    ..
                }
            )
        })
        .expect("the global Dup chain must load its source slot")
        .clone();
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.dup"),
        1,
        "the global Dup value must create one owning Consume temporary: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        1,
        "the global Consume temporary must execute its user Drop once: {instructions:?}"
    );
    assert_typed_dup_drop_chain(main, &load, "ProbeHandle.dup", "ProbeHandle.drop");
}

#[test]
fn test_dup_lowering_spawn_upvalue_borrow_skips_contract_calls() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        read: (T: Type) -> ((value: &T) -> Void) = (value) => {{ return }}\n\
        noop: () -> Void = {{ return }}\n\
        main: () -> Void = {{ resource = ProbeHandle(1); result = spawn {{ read(resource); noop() }}; return }}"
    );

    // Act
    let module = compile_probe(&source);
    let closure = module
        .functions
        .iter()
        .find(|function| {
            function
                .all_instructions()
                .any(|instruction| matches!(instruction, Instruction::LoadUpvalue { .. }))
        })
        .expect("spawn task must load its borrowed ProbeHandle");
    let instructions: Vec<Instruction> = closure.all_instructions().cloned().collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.dup"),
        0,
        "a borrowed upvalue must not create an owning Dup temporary: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        0,
        "a borrowed upvalue must not execute the user's owning Drop: {instructions:?}"
    );
}

#[test]
fn test_dup_lowering_global_borrow_skips_contract_calls() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        resource: ProbeHandle = ProbeHandle(1)\n\
        read: (value: &ProbeHandle) -> Int = {{ return value.value }}\n\
        main: () -> Void = {{ observed = read(resource); return }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.dup"),
        0,
        "a borrowed global must not create an owning Dup temporary: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        0,
        "a borrowed global must not execute the user's owning Drop: {instructions:?}"
    );
}

#[test]
fn test_dup_lowering_namespaced_global_releases_consume_temporary() {
    // Arrange
    let source = "use probe_lib\nuse probe_lib.{ProbeHandle}\n\
        consume: (value: ProbeHandle) -> Void = { return }\n\
        main: () -> Void = { observed = consume(probe_lib.resource); return }";

    // Act
    let module = compile_imported_probe(source, &imported_probe_library());
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("namespaced global Consume must have a main function");
    let load = main
        .all_instructions()
        .find(|instruction| {
            matches!(
                instruction,
                Instruction::Load {
                    src: Operand::Global(_),
                    ..
                }
            )
        })
        .expect("namespaced global Dup must load its source slot")
        .clone();

    // Assert
    assert_typed_dup_drop_chain(
        main,
        &load,
        "probe_lib.ProbeHandle.dup",
        "probe_lib.ProbeHandle.drop",
    );
}

#[test]
fn test_dup_lowering_namespaced_global_borrow_skips_contract_calls() {
    // Arrange
    let source = "use probe_lib\nuse probe_lib.{ProbeHandle}\n\
        read: (T: Type) -> ((value: &T) -> Void) = (value) => { return }\n\
        main: () -> Void = { observed = read(probe_lib.resource); return }";

    // Act
    let module = compile_imported_probe(source, &imported_probe_library());
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "probe_lib.ProbeHandle.dup"),
        0,
        "a borrowed namespaced global must not create a Dup temporary: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "probe_lib.ProbeHandle.drop"),
        0,
        "a borrowed namespaced global must not execute user Drop: {instructions:?}"
    );
}

#[test]
fn test_dup_lowering_import_alias_global_releases_consume_temporary() {
    // Arrange
    let source = "use probe_lib.{ProbeHandle, resource}\n\
        consume: (value: ProbeHandle) -> Void = { return }\n\
        main: () -> Void = { observed = consume(resource); return }";

    // Act
    let module = compile_imported_probe(source, &imported_probe_library());
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("import-alias global Consume must have a main function");
    let load = main
        .all_instructions()
        .find(|instruction| {
            matches!(
                instruction,
                Instruction::Load {
                    src: Operand::Global(_),
                    ..
                }
            )
        })
        .expect("import-alias global Dup must load its source slot")
        .clone();

    // Assert
    assert_typed_dup_drop_chain(
        main,
        &load,
        "probe_lib.ProbeHandle.dup",
        "probe_lib.ProbeHandle.drop",
    );
}

#[test]
fn test_dup_lowering_import_alias_local_owner_executes_qualified_drop() {
    // Arrange
    let source = "use probe_lib.{ProbeHandle, resource}\n\
        main: () -> Void = { local = resource; return }";

    // Act
    let module = compile_imported_probe(source, &imported_probe_library());
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_local_dup_drop(
        &instructions,
        "probe_lib.ProbeHandle.dup",
        "probe_lib.ProbeHandle.drop",
    );
}

#[test]
fn test_dup_lowering_namespaced_local_owner_executes_qualified_drop() {
    // Arrange
    let source = "use probe_lib\nuse probe_lib.{ProbeHandle}\n\
        main: () -> Void = { local = probe_lib.resource; return }";

    // Act
    let module = compile_imported_probe(source, &imported_probe_library());
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_local_dup_drop(
        &instructions,
        "probe_lib.ProbeHandle.dup",
        "probe_lib.ProbeHandle.drop",
    );
}

#[test]
fn test_dup_lowering_namespaced_expression_assignment_executes_qualified_drop() {
    // Arrange
    let source = "use probe_lib\nuse probe_lib.{ProbeHandle}\n\
        main: () -> Void = { other = (local = probe_lib.resource); return }";

    // Act
    let module = compile_imported_probe(source, &imported_probe_library());
    let main = module
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("expression assignment must have a main function");
    let load = main
        .all_instructions()
        .find(|instruction| {
            matches!(
                instruction,
                Instruction::Load {
                    src: Operand::Global(_),
                    ..
                }
            )
        })
        .expect("expression assignment must load its global slot")
        .clone();

    // Assert
    assert_typed_dup_drop_chain(
        main,
        &load,
        "probe_lib.ProbeHandle.dup",
        "probe_lib.ProbeHandle.drop",
    );
}

#[test]
fn test_drop_lowering_scope_exit_emits_drop_call() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        main: () -> Void = {{\n\
            value = ProbeHandle(1)\n\
            return\n\
        }}"
    );

    // Act
    let (module, plan) = compile_probe_with_plan(&source);
    assert!(
        !plan.drops.is_empty(),
        "ProbeHandle scope must produce a release plan: {plan:?}"
    );
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        1,
        "the ProbeHandle local must be dropped once at scope exit"
    );
}

#[test]
fn test_drop_lowering_return_releases_before_ret() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        make: () -> ProbeHandle = {{\n\
            value = ProbeHandle(1)\n\
            return value\n\
        }}"
    );

    // Act
    let (module, plan) = compile_probe_with_plan(&source);
    assert!(
        !plan.drops.is_empty(),
        "returning ProbeHandle must retain its drop plan: {plan:?}"
    );
    let instructions: Vec<Instruction> = all_function_instructions(&module, "make")
        .into_iter()
        .cloned()
        .collect();
    // Assert
    assert_drop_before_ret(&instructions, "returning ProbeHandle");
}

#[test]
fn test_drop_lowering_discarded_direct_call_releases_result() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        make: () -> ProbeHandle = {{ value = ProbeHandle(1); return value }}\n\
        main: () -> Void = {{ make() }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        1,
        "a discarded direct Call result must execute its user Drop exactly once: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_discarded_calldyn_releases_result() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
         main: () -> Void = {{ make_fn = () => {{ value = ProbeHandle(1); return value }}; make_fn(); return }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert!(
        instructions.iter().any(|instruction| matches!(
            instruction,
            Instruction::CallDyn {
                dst: Some(Operand::Value(_)),
                ..
            }
        )),
        "local closure call must produce a CallDyn result instruction: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        1,
        "a discarded CallDyn result must execute its user Drop exactly once: {instructions:?}"
    );
    crate::middle::ir::verify::verify_ssa(&module)
        .expect("discarded CallDyn disposal must preserve strict SSA");
}

#[test]
fn test_drop_lowering_discarded_dict_literal_releases_result() {
    // Arrange
    let source = "main: () -> Void = { ({\"a\": 1}); return }";

    // Act
    let module = compile_probe(source);
    let instructions = all_function_instructions(&module, "main");

    // Assert
    let dst = instructions
        .iter()
        .find_map(|instruction| match instruction {
            Instruction::NewDict {
                dst: Operand::Value(id),
                ..
            } => Some(*id),
            _ => None,
        });
    let dst = dst.expect("dict literal must lower to NewDict");
    assert!(
        instructions.iter().any(|instruction| matches!(
            instruction,
            Instruction::Drop {
                src: Operand::Value(id),
                ..
            } if *id == dst
        )),
        "dead NewDict result must receive a definition-point Drop: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_discarded_closure_literal_releases_result() {
    // Arrange
    let source = "main: () -> Void = { (() => { return 1 }); return }";

    // Act
    let module = compile_probe(source);
    let instructions = all_function_instructions(&module, "main");

    // Assert
    let dst = instructions
        .iter()
        .find_map(|instruction| match instruction {
            Instruction::MakeClosure {
                dst: Operand::Value(id),
                ..
            } => Some(*id),
            _ => None,
        });
    let dst = dst.expect("closure literal must lower to MakeClosure");
    assert!(
        instructions.iter().any(|instruction| matches!(
            instruction,
            Instruction::Drop {
                src: Operand::Value(id),
                ..
            } if *id == dst
        )),
        "dead MakeClosure result must receive a definition-point Drop: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_discarded_list_literal_releases_result() {
    // Arrange
    let source = "main: () -> Void = { ([1, 2]); return }";

    // Act
    let module = compile_probe(source);
    let instructions = all_function_instructions(&module, "main");

    // Assert
    let dst = instructions
        .iter()
        .find_map(|instruction| match instruction {
            Instruction::AllocArray {
                dst: Operand::Value(id),
                ..
            } => Some(*id),
            _ => None,
        });
    let dst = dst.expect("list literal must lower to AllocArray");
    assert!(
        instructions.iter().any(|instruction| matches!(
            instruction,
            Instruction::Drop {
                src: Operand::Value(id),
                ..
            } if *id == dst
        )),
        "dead AllocArray result must receive a definition-point Drop: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_std_ownership_source_calls_native_lifecycle() {
    // Arrange
    let source = r#"use std.ownership
main: () -> Void = {
    local = ownership.LocalShared.new(1)
    local_copy = local
    atomic = ownership.AtomicShared.new(2)
    weak = ownership.LocalShared.downgrade(&local)
    return
}
main()"#;

    // Act
    let module = compile_probe(source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "std.ownership.LocalShared.dup"),
        1,
        "reusing LocalShared must lower to its native Dup: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "std.ownership.LocalShared.drop"),
        2,
        "the original and Dup LocalShared holders must each drop natively: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "std.ownership.AtomicShared.drop"),
        1,
        "AtomicShared scope exit must call its native Drop: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "std.ownership.Weak.drop"),
        1,
        "Weak scope exit must call its native Drop: {instructions:?}"
    );
}

#[test]
fn test_discarded_calldyn_analysis_keeps_live_uses() {
    // Arrange
    let generator = candidate_generator();
    let mut block = BasicBlock {
        label: 0,
        instructions: vec![
            Instruction::CallDyn {
                dst: Some(Operand::Value(ValueId(0))),
                func: Operand::Local(0),
                args: Vec::new(),
                span: Span::dummy(),
            },
            Instruction::Move {
                dst: Operand::Value(ValueId(1)),
                src: Operand::Value(ValueId(0)),
                span: Span::dummy(),
            },
        ],
        successors: Vec::new(),
    };
    let values = candidate_values(2);

    // Act
    let dead = generator
        .discarded_call_results(std::slice::from_ref(&block), &values, &[], None)
        .expect("analyzing a forwarded CallDyn result must succeed");
    let pinned = generator
        .discarded_call_results(
            std::slice::from_ref(&block),
            &values,
            &[(ValueId(1), 0)],
            None,
        )
        .expect("analyzing a pinned CallDyn forwarder must succeed");
    block.instructions.push(Instruction::Ret {
        value: Some(Operand::Value(ValueId(0))),
        span: Span::dummy(),
    });
    let returned = generator
        .discarded_call_results(&[block], &values, &[], None)
        .expect("analyzing a returned CallDyn source must succeed");

    // Assert
    assert!(
        dead.contains(&0),
        "a dead Move forwarder must not hide a discarded CallDyn owner: {dead:?}"
    );
    assert!(
        pinned.is_empty(),
        "a pinned forwarder destination owns the value and must keep it alive: {pinned:?}"
    );
    assert!(
        returned.is_empty(),
        "a real Ret use must survive Move cancellation on a CallDyn source: {returned:?}"
    );
}

#[test]
fn test_discarded_branch_lowering_releases_only_unbound_results() {
    // Arrange
    let source = format!(
        r#"{PROBE_CONTRACT}
        make: (n: Int) -> ProbeHandle = {{ return ProbeHandle(n) }}
        discard: (side: Bool) -> Void = {{ (if side {{ make(1) }} else {{ make(2) }}); return }}
        tail: (side: Bool) -> Void = {{ if side {{ make(1) }} else {{ make(2) }} }}
        forward: (side: Bool) -> ProbeHandle = {{ if side {{ make(1) }} else {{ make(2) }} }}
    "#
    );

    // Act
    let module = compile_probe(&source);

    // Assert
    for name in ["discard", "tail", "forward"] {
        let instructions = all_function_instructions(&module, name);
        let has_drop = instructions.iter().any(|instruction| matches!(
            instruction, Instruction::Call { func: Operand::Const(ConstValue::String(target)), .. }
                if target == "ProbeHandle.drop"
        ));
        assert_eq!(
            has_drop,
            name != "forward",
            "only discarded branch results need a user Drop in {name}: {instructions:?}"
        );
    }
    crate::middle::ir::verify::verify_ssa(&module)
        .expect("branch result disposal must preserve strict SSA");
}

#[test]
fn test_if_return_branches_do_not_move_undefined_tail_values() {
    // Arrange
    let source = "max: (a: Int, b: Int) -> Int = {
        if a > b { return a } else { return b }
    }
    main: () -> Void = { result = max(10, 20); return }
    main()";

    // Act
    let module = compile_probe(source);
    let instructions = all_function_instructions(&module, "max");
    let defined = instructions
        .iter()
        .flat_map(|instruction| instruction.def_operands())
        .filter_map(|operand| match operand {
            Operand::Value(id) => Some(*id),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let dangling_moves = instructions
        .iter()
        .filter_map(|instruction| match instruction {
            Instruction::Move {
                src: Operand::Value(id),
                ..
            } if !defined.contains(id) => Some(*id),
            _ => None,
        })
        .collect::<Vec<_>>();

    // Assert
    assert!(
        dangling_moves.is_empty(),
        "return-terminating branches must not forward undefined tail values: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_bound_direct_call_releases_result_once() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        make: () -> ProbeHandle = {{ value = ProbeHandle(1); return value }}\n\
        main: () -> Void = {{ value = make(); return }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        1,
        "binding a direct Call result must retain only its scope-exit Drop: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_bound_calldyn_releases_at_scope_exit() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
         main: () -> Void = {{ make_fn = () => {{ return ProbeHandle(1) }}; kept = make_fn(); return }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert!(
        instructions
            .iter()
            .any(|instruction| matches!(instruction, Instruction::CallDyn { dst: Some(_), .. })),
        "binding a local closure call result must produce a CallDyn instruction: {instructions:?}"
    );
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        1,
        "a bound CallDyn local must emit exactly one scope-exit user Drop: {instructions:?}"
    );
    crate::middle::ir::verify::verify_ssa(&module)
        .expect("bound CallDyn scope-exit disposal must preserve strict SSA");
}

#[test]
fn test_discarded_call_analysis_phi_incoming_counts_as_use() {
    // Arrange
    let generator = candidate_generator();
    let blocks = vec![
        direct_call_block(),
        BasicBlock {
            label: 1,
            instructions: vec![Instruction::Phi {
                dst: Operand::Value(ValueId(1)),
                incoming: vec![(0, Operand::Value(ValueId(0)))],
                span: Span::dummy(),
            }],
            successors: Vec::new(),
        },
    ];
    let values = candidate_values(2);

    // Act
    let without_phi = generator
        .discarded_call_results(&blocks[..1], &values, &[], None)
        .expect("bare direct Call analysis must succeed");
    let with_phi = generator
        .discarded_call_results(&blocks, &values, &[], None)
        .expect("Phi direct Call analysis must succeed");

    // Assert
    assert!(
        without_phi.contains(&0),
        "the bare Call must be discarded so this fixture distinguishes the Phi guard"
    );
    assert!(
        !with_phi.contains(&0),
        "a direct Call value used only by Phi incoming must not be discarded"
    );
}

#[test]
fn test_discarded_branch_loop_phi_keeps_incoming_uses() {
    // Arrange: the entry value can survive a zero-iteration loop; the back edge
    // carries the next iteration value. Neither is an ordinary dead definition.
    let generator = candidate_generator();
    let blocks = crate::middle::ir::ir::partition_blocks(vec![
        direct_call_value(),
        Instruction::Jmp {
            target: 2,
            span: Span::dummy(),
        },
        Instruction::Phi {
            dst: Operand::Value(ValueId(1)),
            incoming: vec![
                (0, Operand::Value(ValueId(0))),
                (2, Operand::Value(ValueId(2))),
            ],
            span: Span::dummy(),
        },
        Instruction::JmpIfNot {
            cond: Operand::Local(0),
            target: 6,
            span: Span::dummy(),
        },
        Instruction::Call {
            dst: Some(Operand::Value(ValueId(2))),
            func: Operand::Const(ConstValue::String("next".to_string())),
            args: Vec::new(),
            span: Span::dummy(),
            def: None,
        },
        Instruction::Jmp {
            target: 2,
            span: Span::dummy(),
        },
        Instruction::Ret {
            value: Some(Operand::Value(ValueId(1))),
            span: Span::dummy(),
        },
    ]);
    let mut values = candidate_values(3);
    values[1].defining_block = 1;
    values[2].defining_block = 2;

    // Act
    let discarded = generator
        .discarded_call_results(&blocks, &values, &[], Some(&MonoType::Void))
        .expect("analyzing loop-carried holders must succeed");

    // Assert
    assert!(
        discarded.is_empty(),
        "a loop Phi cannot be treated as a discarded forward transfer: {discarded:?}"
    );
}

#[test]
fn test_discarded_branch_other_uses_protect_forwarded_owner() {
    // Arrange
    let generator = candidate_generator();
    let mut block = direct_call_block();
    block.instructions.push(Instruction::Move {
        dst: Operand::Value(ValueId(1)),
        src: Operand::Value(ValueId(0)),
        span: Span::dummy(),
    });
    let values = candidate_values(2);
    let analyze = |block, pins| {
        generator
            .discarded_call_results(&[block], &values, pins, None)
            .expect("analyzing a forwarded direct Call must succeed")
    };

    // Act
    let dead = analyze(block.clone(), &[]);
    let pinned = analyze(block.clone(), &[(ValueId(1), 0)]);
    block.instructions.push(Instruction::Ret {
        value: Some(Operand::Value(ValueId(0))),
        span: Span::dummy(),
    });
    let returned = analyze(block, &[]);

    // Assert
    assert!(
        dead.contains(&0),
        "dead transfer alone must not keep the owner alive"
    );
    assert!(
        pinned.is_empty(),
        "a named destination takes responsibility for the source"
    );
    assert!(
        returned.is_empty(),
        "a dead copy cannot cancel a real use of the same source"
    );
}

#[test]
fn test_discarded_call_analysis_pinned_value_is_not_discarded() {
    // Arrange
    let generator = candidate_generator();
    let blocks = vec![direct_call_block()];
    let values = candidate_values(1);

    // Act
    let without_pin = generator
        .discarded_call_results(&blocks, &values, &[], None)
        .expect("unpinned direct Call analysis must succeed");
    let with_pin = generator
        .discarded_call_results(&blocks, &values, &[(ValueId(0), 0)], None)
        .expect("pinned direct Call analysis must succeed");

    // Assert
    assert!(
        without_pin.contains(&0),
        "the bare Call must be discarded so this fixture distinguishes the pin guard"
    );
    assert!(
        !with_pin.contains(&0),
        "a direct Call value pinned to a named slot must not be discarded"
    );
}

#[test]
fn test_drop_lowering_returned_direct_call_preserves_result() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        make: () -> ProbeHandle = {{ value = ProbeHandle(1); return value }}\n\
        forward: () -> ProbeHandle = {{ make() }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "forward")
        .into_iter()
        .cloned()
        .collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        0,
        "a non-Void direct Call result must escape without a caller-side Drop: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_inferred_lambda_return_preserves_direct_call_result() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        make: () -> ProbeHandle = {{ value = ProbeHandle(1); return value }}\n\
        main: () -> Void = {{ forward = () => make(); value = forward(); return }}"
    );

    // Act
    let module = compile_probe(&source);
    let forward = module
        .functions
        .iter()
        .find(|function| {
            function.name != "make"
                && function.all_instructions().any(|instruction| {
                    matches!(
                        instruction,
                        Instruction::Call {
                            func: Operand::Const(ConstValue::String(target)),
                            ..
                        } if target == "make"
                    )
                })
        })
        .expect("inferred lambda must contain the direct make call");
    let instructions: Vec<Instruction> = forward.all_instructions().cloned().collect();

    // Assert
    assert_eq!(
        contract_call_count(&instructions, "ProbeHandle.drop"),
        0,
        "an inferred lambda return must not drop its result before the return type is derived: {instructions:?}"
    );
}

#[test]
fn test_drop_lowering_try_failure_releases_before_ret() {
    // Arrange
    let source = format!(
        "use std.result\n{PROBE_CONTRACT}\n\
        fail: () -> Result(Int, String) = {{ return Result(Int, String).err(\"boom\") }}\n\
        use_resource: () -> Result(Int, String) = {{\n\
            resource = ProbeHandle(1)\n\
            value = fail()?\n\
            return Result(Int, String).ok(value)\n\
        }}"
    );

    // Act
    let checked = typecheck_probe(&source);
    let conditional: Vec<&TypedDrop> = checked
        .release_plan
        .early_drops
        .values()
        .flatten()
        .filter(|drop| drop.conditional)
        .collect();
    assert!(
        conditional.is_empty(),
        "straight-line ? must not be marked conditional: {:?}",
        checked.release_plan.early_drops
    );
    let module = compile_probe(&source);
    let function = module
        .functions
        .iter()
        .find(|function| function.name == "use_resource")
        .expect("try probe must contain use_resource");
    let failure = try_failure_instructions(function);

    // Assert
    assert_drop_before_ret(&failure, "? failure propagation");
}

#[test]
fn test_drop_lowering_reassignment_releases_old_after_rhs() {
    // Arrange
    let source = format!(
        "{PROBE_CONTRACT}\n\
        main: () -> Void = {{ mut resource = ProbeHandle(1); resource = ProbeHandle(2) }}"
    );

    // Act
    let module = compile_probe(&source);
    let instructions: Vec<Instruction> = all_function_instructions(&module, "main")
        .into_iter()
        .cloned()
        .collect();
    let constructors: Vec<usize> = instructions
        .iter()
        .enumerate()
        .filter_map(|(index, instruction)| {
            matches!(
                instruction,
                Instruction::Call {
                    func: Operand::Const(ConstValue::String(target)),
                    ..
                } if target == "ProbeHandle"
            )
            .then_some(index)
        })
        .collect();
    let drops: Vec<usize> = instructions
        .iter()
        .enumerate()
        .filter_map(|(index, instruction)| {
            matches!(
                instruction,
                Instruction::Call {
                    func: Operand::Const(ConstValue::String(target)),
                    ..
                } if target == "ProbeHandle.drop"
            )
            .then_some(index)
        })
        .collect();
    let guards: Vec<usize> = instructions
        .iter()
        .enumerate()
        .filter_map(|(index, instruction)| {
            matches!(
                instruction,
                Instruction::Call {
                    func: Operand::Const(ConstValue::String(target)),
                    ..
                } if target.starts_with("__yx_drop_if_owned_")
            )
            .then_some(index)
        })
        .collect();
    let executed_drops = module
        .functions
        .iter()
        .flat_map(|function| match &function.body {
            crate::middle::ir::ir::FunctionBody::Code { blocks, .. } => blocks
                .iter()
                .flat_map(|block| block.instructions.iter())
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .filter(|instruction| {
            matches!(
                instruction,
                Instruction::Call {
                    func: Operand::Const(ConstValue::String(target)),
                    ..
                } if target == "ProbeHandle.drop"
            )
        })
        .count();

    // Assert
    assert_eq!(
        constructors.len(),
        2,
        "both RHS constructors must execute: {instructions:?}"
    );
    assert_eq!(
        executed_drops, 2,
        "caller and guard must execute one Drop for each holder: {instructions:?}"
    );
    assert_eq!(
        guards.len(),
        1,
        "overwrite must be conditional: {instructions:?}"
    );
    assert_eq!(
        drops.len(),
        1,
        "scope exit must Drop the replacement: {instructions:?}"
    );
    assert!(
        constructors[1] < guards[0] && guards[0] < drops[0],
        "old holder must drop after its RHS is ready and before scope exit: {instructions:?}"
    );
}

#[test]
fn test_dup_plan_value_copy_stays_empty() {
    // Arrange
    let source = "main: () -> Int = { value = 1; return value }";

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result.release_plan.dups.is_empty(),
        "ValueCopy must not produce a Dup call plan: {:?}",
        result.release_plan.dups
    );
}

#[test]
fn test_dup_plan_void_global_stays_value_copy() {
    // Arrange
    let source = "empty = {}\nmain: () -> Void = { e: Void = empty; return }";

    // Act
    let (module, plan) = compile_probe_with_plan(source);

    // Assert
    assert!(
        plan.dups.is_empty(),
        "Void must remain ValueCopy instead of producing an uncallable Dup plan: {plan:?}"
    );
    assert!(
        module
            .functions
            .iter()
            .any(|function| function.name == "main"),
        "the Void global program must reach IR generation"
    );
}

#[test]
fn test_dup_plan_move_consume_rejects_second_read() {
    // Arrange
    let source = r#"
        MoveProbe: Type = { items: List(Int), }
        take: (value: MoveProbe) -> Void = { return }
        main: () -> Void = {
            value = MoveProbe([1])
            take(value)
            take(value)
            return
        }
    "#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E2014"),
        "a Move value must be unreadable after Consume: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_dup_plan_generic_move_payload_rejects_second_read() {
    // Arrange
    let source = r#"
        MoveProbe: (T: Type) -> Type = { value: T, }
        main: () -> Void = {
            first = MoveProbe([1])
            second = first
            third = first
            return
        }
    "#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E2014"),
        "a generic aggregate with a Move payload must reject reading its moved source: {:?}",
        result.diagnostics
    );
    assert!(
        result.release_plan.dups.is_empty(),
        "a generic aggregate with a Move payload must not produce a Dup plan: {:?}",
        result.release_plan.dups
    );
}

#[test]
fn test_dup_plan_generic_wrong_return_reports_signature_mismatch() {
    // Arrange
    let source = r#"
        ProbeHandle: (T: Type) -> Type = { value: Int, Dup(ProbeHandle(T)), }
        ProbeHandle.dup: (T: Type) -> ((self: &ProbeHandle(T)) -> Int) = (self) => {
            return self.value
        }
    "#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1099"),
        "a generic Dup method with the wrong return type must be rejected: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_dup_plan_generic_extra_type_param_reports_signature_mismatch() {
    // Arrange
    let source = r#"
        ProbeHandle: (T: Type) -> Type = { value: Int, Dup(ProbeHandle(T)), }
        ProbeHandle.dup: (T: Type, U: Type) -> ((self: &ProbeHandle(T)) -> ProbeHandle(T)) = (self) => {
            return ProbeHandle(T)(self.value)
        }
    "#;

    // Act
    let result = typecheck_probe(source);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "E1099"),
        "an unused extra method type parameter must not be erased before signature validation: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_dup_plan_generic_type_and_const_contract_is_proven() {
    // Arrange
    let source = r#"
        ProbeHandle: (T: Type, N: Int) -> Type = {
            value: Int,
            Dup(ProbeHandle(T, N)),
            Drop(ProbeHandle(T, N)),
        }
        ProbeHandle.dup: (T: Type, N: Int) -> ((self: &ProbeHandle(T, N)) -> ProbeHandle(T, N)) = (self) => {
            return ProbeHandle(T, N)(self.value)
        }
        ProbeHandle.drop: (T: Type, N: Int) -> ((self: ProbeHandle(T, N)) -> Void) = (self) => {
            return
        }
    "#;

    // Act
    let proofs = interface_proofs(source);

    // Assert
    assert!(
        ["Dup", "Drop"].into_iter().all(|trait_name| {
            proofs
                .iter()
                .any(|proof| proof.type_name == "ProbeHandle" && proof.interface_name == trait_name)
        }),
        "matching Type+Const lifecycle signatures must produce both proofs without erasing N: {:?}",
        proofs
    );
}

#[test]
fn test_dup_plan_generic_overload_arity_ignores_declaration_order() {
    // Arrange
    let declaration = r#"
        ProbeHandle: (T: Type) -> Type = { value: Int, Dup(ProbeHandle(T)), }
    "#;
    let other_arity = r#"
        ProbeHandle.dup: (T: Type, U: Type) -> ((self: &ProbeHandle(U)) -> ProbeHandle(U)) = (self) => {
            return ProbeHandle(U)(self.value)
        }
    "#;
    let matching = r#"
        ProbeHandle.dup: (T: Type) -> ((self: &ProbeHandle(T)) -> ProbeHandle(T)) = (self) => {
            return ProbeHandle(T)(self.value)
        }
    "#;

    // Act
    let other_first = interface_proofs(&format!("{declaration}\n{other_arity}\n{matching}"));
    let matching_first = interface_proofs(&format!("{declaration}\n{matching}\n{other_arity}"));

    // Assert
    for proofs in [&other_first, &matching_first] {
        assert!(
            proofs
                .iter()
                .any(|proof| { proof.type_name == "ProbeHandle" && proof.interface_name == "Dup" }),
            "a matching overload must be proven regardless of declaration order: {proofs:?}"
        );
    }
}

#[test]
fn test_release_plan_duplicate_consumption_is_rejected() {
    // Arrange
    let mut plan = ReleasePlan::default();
    let span = crate::util::span::Span::dummy();
    let point = crate::util::plan_id::PlanId::UNPLANNED;
    plan.early_drops.insert(span, Vec::new());
    plan.return_drops.insert(point, Vec::new());
    plan.overwrite_drops.insert(point, Vec::new());

    // Act
    let early_first = plan.consume_early_drops(span);
    let early_second = plan.consume_early_drops(span);
    let return_first = plan.consume_return_drops(point);
    let return_second = plan.consume_return_drops(point);
    let overwrite_first = plan.consume_overwrite_drops(point);
    let overwrite_second = plan.consume_overwrite_drops(point);

    // Assert
    assert!(
        matches!(early_first, Ok(Some(_))),
        "first early consume must succeed"
    );
    assert!(
        early_second.is_err(),
        "second early consume must be rejected"
    );
    assert!(
        matches!(return_first, Ok(Some(_))),
        "first return consume must succeed"
    );
    assert!(
        return_second.is_err(),
        "second return consume must be rejected"
    );
    assert!(
        matches!(overwrite_first, Ok(Some(_))),
        "first overwrite consume must succeed"
    );
    assert!(
        overwrite_second.is_err(),
        "second overwrite consume must be rejected"
    );
}

#[test]
fn test_drop_guard_same_bare_name_uses_distinct_identities() {
    // Arrange
    let left = crate::frontend::core::types::MonoType::TypeRef(
        crate::frontend::core::types::identity::Nominal::item("left", "ProbeHandle")
            .expect("left identity"),
    );
    let right = crate::frontend::core::types::MonoType::TypeRef(
        crate::frontend::core::types::identity::Nominal::item("right", "ProbeHandle")
            .expect("right identity"),
    );

    // Act
    let left_name = crate::middle::lower::lifecycle::drop_guard_name(&left);
    let right_name = crate::middle::lower::lifecycle::drop_guard_name(&right);

    // Assert
    assert_ne!(
        left_name, right_name,
        "same-bare-name modules must not share a conditional Drop helper"
    );
}

#[test]
fn test_drop_guard_generic_args_include_module_identities() {
    // Arrange
    let make = |module: &str| crate::frontend::core::types::MonoType::Generic {
        name: crate::frontend::core::types::identity::Nominal::item(module, "Box")
            .expect("Box identity"),
        args: vec![crate::frontend::core::types::MonoType::TypeRef(
            crate::frontend::core::types::identity::Nominal::item(module, "Probe")
                .expect("Probe identity"),
        )],
    };

    // Act
    let left = crate::middle::lower::lifecycle::drop_guard_name(&make("left"));
    let right = crate::middle::lower::lifecycle::drop_guard_name(&make("right"));

    // Assert
    assert_ne!(
        left, right,
        "left.Box(left.Probe) and right.Box(right.Probe) must not share a guard"
    );
}
