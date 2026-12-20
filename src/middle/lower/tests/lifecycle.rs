//! RFC-009 §1.2 与 §3.2：类型化 Dup/Drop 的普通调用降级。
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
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::ir::ir::{
    BasicBlock, ConstValue, FunctionBody, FunctionIR, Instruction, ModuleIR, Operand, ValueId,
    ValueInfo,
};
use crate::middle::lower::AstToIrGenerator;
use crate::util::span::Span;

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
        .discarded_direct_call_results(&blocks[..1], &values, &[], None)
        .expect("bare direct Call analysis must succeed");
    let with_phi = generator
        .discarded_direct_call_results(&blocks, &values, &[], None)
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
fn test_discarded_call_analysis_pinned_value_is_not_discarded() {
    // Arrange
    let generator = candidate_generator();
    let blocks = vec![direct_call_block()];
    let values = candidate_values(1);

    // Act
    let without_pin = generator
        .discarded_direct_call_results(&blocks, &values, &[], None)
        .expect("unpinned direct Call analysis must succeed");
    let with_pin = generator
        .discarded_direct_call_results(&blocks, &values, &[(ValueId(0), 0)], None)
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
