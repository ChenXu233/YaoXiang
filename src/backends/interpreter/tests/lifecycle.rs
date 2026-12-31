//! RFC-009 §1.2/§2.4/§3.2：普通/native Dup/Drop 的 VM 直驱与零生产 IR 负例。
//!
//! 准入门（证明）：逻辑持有数必须随 Dup 增加、随每次 Drop 减少，最后持有者
//! 才能 destroy；直接观察 native 契约计数比观察 Rust 表示层 clone 更强且与槽位无关。

use crate::backends::common::RuntimeValue;
use crate::backends::interpreter::executor::Interpreter;
use crate::backends::{Executor, ExecutorError};
use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse_with_probe;
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::probe::{SemanticProbe, TypeLevelNamespace};
use crate::frontend::core::types::{MonoType, PolyType};
use crate::frontend::module::registry::ModuleRegistry;
use crate::middle::bytecode::BytecodeModule;
use crate::middle::ir::ir::{BasicBlock, FunctionBody, FunctionIR, Instruction, ModuleIR};
use crate::middle::lower::AstToIrGenerator;
use crate::middle::passes::codegen::CodegenContext;
use crate::std::NativeContext;
use crate::util::span::{Position, Span};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

static LIFECYCLE_COUNTERS_LOCK: Mutex<()> = Mutex::new(());
static DUP_CALLS: AtomicUsize = AtomicUsize::new(0);
static LIVE_HOLDERS: AtomicUsize = AtomicUsize::new(0);
static DESTROY_CALLS: AtomicUsize = AtomicUsize::new(0);
static DROP_CALLS: AtomicUsize = AtomicUsize::new(0);
static EXPECT_TWO_CALLS: AtomicUsize = AtomicUsize::new(0);

fn native_dup(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    DUP_CALLS.fetch_add(1, Ordering::SeqCst);
    LIVE_HOLDERS.fetch_add(1, Ordering::SeqCst);
    Ok(args[0].clone())
}

fn native_drop(
    _args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    DROP_CALLS.fetch_add(1, Ordering::SeqCst);
    let previous = LIVE_HOLDERS.fetch_sub(1, Ordering::SeqCst);
    if previous == 1 {
        DESTROY_CALLS.fetch_add(1, Ordering::SeqCst);
    }
    Ok(RuntimeValue::Void)
}

fn native_consume(
    _args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    let previous = LIVE_HOLDERS.fetch_sub(1, Ordering::SeqCst);
    if previous == 1 {
        DESTROY_CALLS.fetch_add(1, Ordering::SeqCst);
    }
    Ok(RuntimeValue::Int(0))
}

fn native_dup_value(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    DUP_CALLS.fetch_add(1, Ordering::SeqCst);
    LIVE_HOLDERS.fetch_add(1, Ordering::SeqCst);
    Ok(args[0].clone())
}

fn native_drop_value(
    args: &[RuntimeValue],
    ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    native_drop(args, ctx)
}

fn result_is_failure(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match &args[0] {
        RuntimeValue::Enum { variant_id, .. } => Ok(RuntimeValue::Bool(*variant_id == 1)),
        other => panic!("Result.is_failure expects enum, got {other:?}"),
    }
}

fn result_success(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match &args[0] {
        RuntimeValue::Enum {
            variant_id: 0,
            payload,
            ..
        } => Ok((**payload).clone()),
        other => panic!("Result.success expects ok, got {other:?}"),
    }
}

fn result_residual(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    match &args[0] {
        RuntimeValue::Enum {
            variant_id: 1,
            payload,
            ..
        } => Ok((**payload).clone()),
        other => panic!("Result.residual expects err, got {other:?}"),
    }
}

fn result_from_error(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    Ok(crate::std::result::result_err(args[0].clone()))
}

fn native_expect_two(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    assert!(
        matches!(args[0], RuntimeValue::Int(2)),
        "Phi result must be two, got {:?}",
        args[0]
    );
    EXPECT_TWO_CALLS.fetch_add(1, Ordering::SeqCst);
    Ok(RuntimeValue::Void)
}

// 证明与实际测试处理程序同表登记。辅助断言和 Result 投影没有资源调用保证。
const COUNTED_HANDLERS: &[(&str, crate::std::NativeHandler, crate::std::CallStep)] = &[
    (
        "probe_dup",
        native_dup,
        crate::std::CallStep::Retain { atomic: true },
    ),
    (
        "probe_drop",
        native_drop,
        crate::std::CallStep::Release { atomic: true },
    ),
    (
        "probe_dup_value",
        native_dup_value,
        crate::std::CallStep::Retain { atomic: true },
    ),
    (
        "probe_drop_value",
        native_drop_value,
        crate::std::CallStep::Release { atomic: true },
    ),
];

const DUP_DROP_SIGNATURES: &[(&str, &str)] = &[
    ("probe_dup", "(self: &Self) -> Self"),
    ("probe_drop", "(self: Self) -> Void"),
];

fn check_native_source(
    source: &str,
    signatures: &[(&'static str, &str)],
) -> (
    crate::frontend::core::sema::types::TypeCheckResult,
    crate::ast::Module,
) {
    let tokens = tokenize(source).expect("native lifecycle source must tokenize");
    let parsed = parse_with_probe(&tokens, &SemanticProbe);
    assert!(
        !parsed.has_errors,
        "native lifecycle source must parse: {:?}",
        parsed.errors
    );
    let mut checker = TypeChecker::new("native_lifecycle");
    for (name, signature) in signatures {
        checker
            .env()
            .add_native_signature(name, signature)
            .expect("native lifecycle signature must register");
        if let Some((_, _, step)) = COUNTED_HANDLERS.iter().find(|(key, _, _)| key == name) {
            checker
                .dependent_type_env
                .register_effect_spec(crate::std::EffectSpec::runtime(name, step.clone()));
        }
        let ty = checker
            .env()
            .get_native_signature(name)
            .expect("registered native signature must be readable")
            .clone();
        checker
            .env()
            .add_var((*name).to_string(), PolyType::mono(ty));
    }
    let result = checker.check_module(
        &parsed.module,
        &TypeLevelNamespace::scan_one(&parsed.module),
    );
    (result, parsed.module)
}

fn native_ir(
    source: &str,
    signatures: &[(&'static str, &str)],
) -> ModuleIR {
    native_ir_with_scope_facts(source, signatures, true)
}

fn native_ir_with_scope_facts(
    source: &str,
    signatures: &[(&'static str, &str)],
    require_scope_facts: bool,
) -> ModuleIR {
    let (result, module) = check_native_source(source, signatures);
    assert!(
        result.diagnostics.is_empty(),
        "native lifecycle source must typecheck: {:?}",
        result.diagnostics
    );
    if require_scope_facts {
        assert!(
            !result.release_plan.drops.is_empty()
                || !result.release_plan.consume_value_moves.is_empty(),
            "native ProbeHandle scope must produce Drop facts: {:?}",
            result.release_plan
        );
    }
    AstToIrGenerator::new_with_type_result(
        &result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&module),
    )
    .generate_module_ir(&module)
    .expect("native lifecycle source must lower")
}

fn native_bytecode(ir: ModuleIR) -> BytecodeModule {
    let file = CodegenContext::new(ir)
        .generate()
        .expect("native lifecycle calls must translate");
    BytecodeModule::from(file)
}

fn native_module(
    source: &str,
    signatures: &[(&'static str, &str)],
) -> BytecodeModule {
    native_bytecode(native_ir(source, signatures))
}

fn native_module_without_scope_facts(
    source: &str,
    signatures: &[(&'static str, &str)],
) -> BytecodeModule {
    native_bytecode(native_ir_with_scope_facts(source, signatures, false))
}

fn native_interpreter() -> Interpreter {
    let mut interpreter = Interpreter::new();
    for (name, handler, _) in COUNTED_HANDLERS {
        interpreter.ffi_registry_mut().register(name, *handler);
    }
    interpreter
        .ffi_registry_mut()
        .register("probe_consume", native_consume);
    interpreter
        .ffi_registry_mut()
        .register("std.result.Result.is_failure", result_is_failure);
    interpreter
        .ffi_registry_mut()
        .register("std.result.Result.success", result_success);
    interpreter
        .ffi_registry_mut()
        .register("std.result.Result.residual", result_residual);
    interpreter
        .ffi_registry_mut()
        .register("std.result.Result.from_error", result_from_error);
    interpreter
        .ffi_registry_mut()
        .register("probe_expect_two", native_expect_two);
    interpreter
}

fn lock_counters(live: usize) -> MutexGuard<'static, ()> {
    let guard = LIFECYCLE_COUNTERS_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    DUP_CALLS.store(0, Ordering::SeqCst);
    LIVE_HOLDERS.store(live, Ordering::SeqCst);
    DESTROY_CALLS.store(0, Ordering::SeqCst);
    DROP_CALLS.store(0, Ordering::SeqCst);
    EXPECT_TWO_CALLS.store(0, Ordering::SeqCst);
    guard
}

fn assert_single_holder_released(source: &str) {
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "single-holder source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "the holder must execute exactly one user Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the holder must not leak"
    );
}

fn assert_branch_holders(
    body: &str,
    side: bool,
    temporaries: usize,
) {
    // Keep an independent local alive across each branch, including the read-only arm.
    let holders = 1 + temporaries;
    let _counter_guard = lock_counters(holders);
    let source = format!(
        r#"
        LinearHandle: Type = {{ value: Int, Drop(LinearHandle), drop = probe_drop[0], }}
        make: (n: Int) -> LinearHandle = {{ return LinearHandle(n) }}
        run: (side: Bool) -> Void = {{ h = make(9); {body} }}
        main: () -> Void = {{ run({side}) }}
        main()
    "#
    );
    let module = native_module(&source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "branch must execute: {execution:?} for {source}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        holders,
        "one Drop per owner for {source}"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "no leaked holder for {source}"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "destroy only after the final holder for {source}"
    );
}

fn assert_direct_calls(
    ir: &ModuleIR,
    target: &str,
    expected: usize,
) {
    let main = ir
        .functions
        .iter()
        .find(|function| function.name == "main")
        .expect("native lifecycle module must contain main");
    let direct_targets: Vec<&str> = main
        .all_instructions()
        .filter_map(|instruction| match instruction {
            Instruction::Call {
                func:
                    crate::middle::ir::ir::Operand::Const(crate::middle::ir::ir::ConstValue::String(
                        target,
                    )),
                ..
            } => Some(target.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        direct_targets
            .iter()
            .filter(|name| **name == target)
            .count(),
        expected,
        "native source must emit {expected} direct {target} calls: {direct_targets:?}"
    );
}

fn native_probe_module() -> BytecodeModule {
    let ir = native_ir(
        r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = probe_dup[0],
            drop = probe_drop[0],
        }
        main: () -> Void = { first = ProbeHandle(1); second = first; third = first }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    assert_direct_calls(&ir, "probe_dup", 2);
    assert_direct_calls(&ir, "probe_drop", 3);
    native_bytecode(ir)
}

#[test]
fn test_native_dup_drop_vm_destroys_only_last_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_probe_module();
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "native lifecycle VM run must succeed: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        2,
        "two assignments must each execute native dup"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "every holder must execute Drop"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final Drop may destroy the payload"
    );
}

#[test]
fn test_native_generic_dup_drop_vm_destroys_only_last_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: (T: Type) -> Type = {
            value: T,
            Dup(ProbeHandle(T)),
            Drop(ProbeHandle(T)),
            dup = probe_dup[0],
            drop = probe_drop[0],
        }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic lifecycle VM run must succeed: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "the generic instance assignment must execute native dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "both generic instance holders must execute Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the generic instance must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final generic holder Drop may destroy the payload"
    );
}

#[test]
fn test_native_discarded_direct_call_releases_result() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = probe_dup[0],
            drop = probe_drop[0],
        }
        make: () -> ProbeHandle = { value = ProbeHandle(1); return value }
        main: () -> Void = { make() }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded direct Call VM run must succeed: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "returning the local must duplicate one holder"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "both the returned local and the discarded result must execute user Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the discarded direct Call result must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final discarded-result Drop may destroy the payload"
    );
}

#[test]
fn test_native_discarded_calldyn_releases_result() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = probe_dup[0],
            drop = probe_drop[0],
        }
        main: () -> Void = {
            make_fn = () => { return ProbeHandle(1) }
            make_fn()
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded CallDyn VM run must succeed: {execution:?}"
    );
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        live,
        0,
        "discarded CallDyn result must not leak holders (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        drops,
        1,
        "a fresh CallDyn result with no inner local must execute one user Drop (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        destroys,
        1,
        "only the discarded CallDyn holder Drop may destroy the payload (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
}

#[test]
fn test_native_returned_calldyn_drops_only_at_caller_discard() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = probe_dup[0],
            drop = probe_drop[0],
        }
        forward: () -> ProbeHandle = {
            make_fn = () => { return ProbeHandle(1) }
            return make_fn()
        }
        main: () -> Void = { forward() }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "returned CallDyn VM run must succeed: {execution:?}"
    );
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        live,
        0,
        "returned CallDyn result must reach caller and release without leaking (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        drops,
        1,
        "caller-discarded forward() must drop once without a premature Drop inside forward (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        destroys,
        1,
        "payload must be destroyed exactly once after caller discard (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
}

#[test]
fn test_native_bound_calldyn_drops_once_at_scope_exit() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = probe_dup[0],
            drop = probe_drop[0],
        }
        main: () -> Void = {
            make_fn = () => { return ProbeHandle(1) }
            kept = make_fn()
            return
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "bound CallDyn VM run must succeed: {execution:?}"
    );
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        live,
        0,
        "bound CallDyn local must not leak its holder at scope exit (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        drops,
        1,
        "a bound CallDyn local with no inner local Drop must execute exactly one user Drop at scope exit (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        destroys,
        1,
        "the bound CallDyn holder must be destroyed exactly once at scope exit (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
}

#[test]
fn test_native_bound_calldyn_dup_return_drops_each_holder_once() {
    // Arrange: ProbeHandle 实现 Dup 契约——RFC-009 §1.2 规定返回时自动执行 Dup，原绑定在作用域出口照常释放。
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = {
            value: Int,
            Dup(ProbeHandle),
            Drop(ProbeHandle),
            dup = probe_dup[0],
            drop = probe_drop[0],
        }
        give: () -> ProbeHandle = {
            make_fn = () => { return ProbeHandle(1) }
            kept = make_fn()
            return kept
        }
        main: () -> Void = { give() }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "Dup-return bound CallDyn VM run must succeed: {execution:?}"
    );
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        dups,
        1,
        "returning a Dup-contract local must execute one user Dup (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        drops,
        2,
        "both the retained original holder and the Dup return holder must each be dropped once (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        live,
        0,
        "no holder may leak after Dup-return and caller discard (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        destroys,
        1,
        "underlying resource must be destroyed only once after both holders drop (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
}

#[test]
fn test_native_linear_bound_calldyn_moved_drops_only_at_caller() {
    // Arrange: LinearHandle 只实现 Drop 不实现 Dup——无 Dup 契约默认 Move，移出后源绑定在作用域出口不再 Drop。
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        give: () -> LinearHandle = {
            make_fn = () => { return LinearHandle(1) }
            kept = make_fn()
            return kept
        }
        main: () -> Void = { give() }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "moved linear bound CallDyn VM run must succeed: {execution:?}"
    );
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        dups,
        0,
        "returning a Drop-only linear local must move without Dup (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        drops,
        1,
        "a moved-out linear local must not be dropped at give scope exit, only by caller discard (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        live,
        0,
        "moved linear holder must not leak (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        destroys,
        1,
        "moved linear resource must be destroyed exactly once (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
}

/// RFC-011 §2.4：读取值位置的可复制绑定，所有持有者各结算一次。
fn assert_value_position_dup_balances(source: &str) {
    let _counter_guard = lock_counters(1);
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "value-position Dup source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "reading a Dup-contract binding in value-tail position must call its Dup exactly once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the original binding and the duplicated value must each drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "no holder may leak or be dropped twice"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "destroy happens only after the final holder is dropped"
    );
}

#[test]
fn test_native_exit_path_calldyn_loop_body_drops_each_iteration() {
    // Arrange: 循环体内每轮绑定 item = make_fn()，item 不出块也不跨轮回边携带，须在每轮词法块出口各释放一次（RFC-009 §3.2「循环」）。
    let _counter_guard = lock_counters(2);
    let module = native_module(
        r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = {
            make_fn = () => { return LinearHandle(1) }
            for i in [1, 2] {
                item = make_fn()
            }
            return
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "loop-body bound CallDyn VM run must succeed: {execution:?}"
    );
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        dups,
        0,
        "loop-local LinearHandle must not execute Dup (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        drops,
        2,
        "each loop-body item must execute one user Drop at iteration end (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        live,
        0,
        "all loop-body holders must be released after two iterations (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
}

#[test]
fn test_native_overwrite_in_loop_releases_each_previous_holder() {
    // Arrange: 循环内每次重赋值覆盖旧持有者，Drop 守卫只在旧持有者存活时释放（RFC-009 §3.2「循环」）。
    let _counter_guard = lock_counters(3);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { mut resource = LinearHandle(1); for i in [1, 2] { resource = LinearHandle(i) } }
        main()
    "#;
    // Act
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(
        execution.is_ok(),
        "loop overwrite must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        3,
        "loop overwrite must drop each previous holder once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "loop overwrite must not leak"
    );
}

#[test]
fn test_native_overwrite_dup_source_drops_each_holder_once() {
    // Arrange: 对实现 Dup 契约的类型，重赋值 `resource = source` 自动复制一份；旧持有者经重赋值守卫释放，副本与源各自在出口 Drop。
    let _counter_guard = lock_counters(2);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { mut resource = ProbeHandle(1); source = ProbeHandle(2); resource = source }
        main()
    "#;
    // Act
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(
        execution.is_ok(),
        "dup source overwrite must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "a by-value assignment of a Dup type must call dup once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        3,
        "the replaced holder, the Dup copy and the source must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "dup source overwrite must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final drop may destroy the payload"
    );
}

#[test]
fn test_native_overwrite_self_dup_reacquires_one_holder() {
    // Arrange: `resource = resource` 先读旧值执行一次 Dup（得到新持有者），再以守卫释放旧持有者，出口只释放新持有者一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { mut resource = ProbeHandle(1); resource = resource }
        main()
    "#;
    // Act
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(
        execution.is_ok(),
        "dup self overwrite must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "the self read must call dup once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the replaced holder and the replacement holder must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "dup self overwrite must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final drop may destroy the payload"
    );
}

#[test]
fn test_native_while_value_binding_drops_final_holder() {
    // Arrange: while 表达式体尾值作为绑定 last 的初值（单轮循环），
    // 该持有者须在作用域出口执行一次用户 Drop（RFC-009 §3.2「Drop 与释放」）。
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = {
            mut i = 0
            last = while i < 1 { i = i + 1; ProbeHandle(1) }
            return
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "while value binding must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "reading the loop value must not invent an extra Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "the while value holder must execute one typed user Drop at scope exit"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the while value holder must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the while value holder must destroy its resource once"
    );
}

#[test]
fn test_native_while_value_overwrite_drops_previous_holder() {
    // Arrange: 两轮 while 的体尾值各构造一个持有者；第二轮覆写结果槽前须经条件
    // Drop 释放第一轮的持有者（RFC-009 §3.2「Drop 与释放」与「循环」）。
    let _counter_guard = lock_counters(2);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = {
            mut i = 0
            last = while i < 2 { i = i + 1; ProbeHandle(1) }
            return
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "multi-iteration while value must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "the loop value must not be duplicated between iterations"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the overwritten holder and the final while value holder must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "multi-iteration while value must not leak a previous holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final holder drop may destroy the payload"
    );
}

#[test]
fn test_native_if_branch_tail_dup_read_balances_holders() {
    // Arrange: if 表达式在赋值右值中，分支尾读 Dup 契约绑定 source。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = {
            source = ProbeHandle(1)
            h = if true { source } else { source }
            return
        }
        main()
    "#;

    // Act
    assert_value_position_dup_balances(source);

    // Assert: 共享判据钉住 dups=1、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_block_tail_dup_read_balances_holders() {
    // Arrange: 块表达式在赋值右值中，块尾读 Dup 契约绑定 source。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = {
            source = ProbeHandle(1)
            h = { source }
            return
        }
        main()
    "#;

    // Act
    assert_value_position_dup_balances(source);

    // Assert: 共享判据钉住 dups=1、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_implicit_return_tail_dup_read_balances_holders() {
    // Arrange: 函数体尾表达式隐式返回，尾读 Dup 契约绑定 source。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        make: () -> ProbeHandle = { source = ProbeHandle(1); source }
        main: () -> Void = { h = make(); return }
        main()
    "#;

    // Act
    assert_value_position_dup_balances(source);

    // Assert: 共享判据钉住 dups=1、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_explicit_return_if_tail_dup_read_balances_holders() {
    // Arrange: 显式 return 一个 if 表达式，分支尾读 Dup 契约绑定 source。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        make: (c: Bool) -> ProbeHandle = { source = ProbeHandle(1); return if c { source } else { source } }
        main: () -> Void = { h = make(true); return }
        main()
    "#;

    // Act
    assert_value_position_dup_balances(source);

    // Assert: 共享判据钉住 dups=1、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_while_value_tail_dup_source_multiple_iterations_balances_holders() {
    // Arrange: 多轮 while 的体尾每轮读取 Dup 契约源变量，每轮产生一个副本并由下一轮覆写释放旧持有者。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = {
            source = ProbeHandle(1)
            mut i = 0
            last = while i < 2 { i = i + 1; source }
            return
        }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "multi-iteration while Dup tail source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        2,
        "each loop iteration must Dup the tail source exactly once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        3,
        "the overwritten first copy, final last binding, and source must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "multi-iteration while Dup tail must not leak or double drop"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final holder drop may destroy the payload"
    );
}

#[test]
fn test_native_while_value_zero_iterations_does_not_drop_void_as_resource() {
    // Arrange: 零轮 while 的结果槽只有既有 Void 初始值；不得把它当作已构造的 LinearHandle 调用户 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = {
            anchor = LinearHandle(0)
            mut i = 0
            last = while i < 0 { i = i + 1; LinearHandle(1) }
            return
        }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "zero-iteration while value source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "zero iterations must not Dup any body resource"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "only the constructed anchor may execute user Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "zero-iteration while residue must not consume the anchor holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "anchor payload must be destroyed exactly once"
    );
}

/// RFC-011 §2.4：构造表达式产生的临时所有者必须且只能结算一次。
fn assert_constructed_temporary_drops(source: &str) {
    let _counter_guard = lock_counters(2);
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "call-argument temporary source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "the temporary does not pass through an implicit Dup site"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the anchor holder and the constructed temporary must each drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "no temporary holder may leak or be dropped twice"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "destroy happens only after the final holder is dropped"
    );
}

#[test]
fn test_native_exit_path_calldyn_early_return_drops_once() {
    // Arrange: 外层局部 kept 由 CallDyn 结果绑定；内层 if side { return } 走提前返回路径，必须释放一次 kept（RFC-009 §3.2「显式返回」）。
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        abort_early: (side: Bool) -> Void = {
            make_fn = () => { return LinearHandle(1) }
            kept = make_fn()
            if side { return }
            return
        }
        main: () -> Void = { abort_early(true) }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let mut interpreter = native_interpreter();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "early-return bound CallDyn VM run must succeed: {execution:?}"
    );
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        dups,
        0,
        "LinearHandle has no Dup contract so passing its holder must not Dup (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        drops,
        1,
        "kept must execute one user Drop before early return (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        live,
        0,
        "kept must not leak on the early-return path (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
    assert_eq!(
        destroys,
        1,
        "kept holder must destroy its resource once before returning (dups={dups}, drops={drops}, live={live}, destroys={destroys})"
    );
}

#[test]
fn test_native_discarded_block_tail_local_keeps_named_owner() {
    // Arrange: 独立块尾读取线性局部变量，块结果作为语句被丢弃；动态持有者仍归同名绑定。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { h = LinearHandle(1); { h }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded block-tail local source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "only the named local owner may drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded block-tail local must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "named owner destroys payload once"
    );
}

#[test]
fn test_native_ctor_call_arg_temporary_drops_once() {
    // Arrange: 新建资源的调用结果直接作为按值实参，调用结束后须用户 Drop 一次。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        take: (p: ProbeHandle) -> Void = { return }
        main: () -> Void = { anchor = ProbeHandle(0); take(ProbeHandle(1)); return }
        main()
    "#;

    // Act
    assert_constructed_temporary_drops(source);

    // Assert: 共享判据钉住 dups=0、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_returned_move_param_drops_once() {
    // Arrange: 被调函数直接返回 Move 形参，所有权随返回值转交，调用方不得再释放实参临时值。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        pass: (h: LinearHandle) -> LinearHandle = (h) => { return h }
        main: () -> Void = { kept = pass(LinearHandle(1)); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "returned Move parameter source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "returned Move parameter must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "returned Move parameter must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "returned Move parameter must destroy its payload once"
    );
}

#[test]
fn test_native_move_param_embedded_in_returned_struct_drops_once() {
    // Arrange: Move 形参被构造成返回值字段，字段由返回聚合持有，实参临时值不得再次释放。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Holder: Type = { inner: LinearHandle, }
        make_holder: (h: LinearHandle) -> Holder = (h) => { return Holder(h) }
        main: () -> Void = { kept = make_holder(LinearHandle(1)); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "embedded Move parameter source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "embedded Move parameter must drop exactly once via the returned holder"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "embedded Move parameter must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "embedded Move parameter must destroy its payload once"
    );
}

#[test]
fn test_native_returned_move_param_from_variable_drops_once() {
    // Arrange: 块体函数直接返回 Move 形参；实参是具名变量时同样只剩返回值持有者。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        pass: (h: LinearHandle) -> LinearHandle = { return h }
        main: () -> Void = { source = LinearHandle(1); kept = pass(source); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "returned Move parameter from variable source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "returned Move parameter from variable must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "returned Move parameter from variable must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "returned Move parameter from variable must destroy its payload once"
    );
}

#[test]
fn test_native_field_read_temporary_drops_once() {
    // Arrange: 新建资源的调用结果只用于读取字段，没有局部绑定，仍须用户 Drop 一次。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { anchor = ProbeHandle(0); x = ProbeHandle(1).value; return }
        main()
    "#;

    // Act
    assert_constructed_temporary_drops(source);

    // Assert: 共享判据钉住 dups=0、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_tuple_from_dup_var_balances_holders() {
    // Arrange: 聚合类型的 Dup 字段从已有 Dup 变量构造时，必须复制句柄而不是与源共享同一持有者。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { source = ProbeHandle(1); h = (source, 1); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "tuple aggregate source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "tuple construction must execute the field Dup once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "source and tuple field must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "tuple construction must leave no leaked holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the last holder may destroy the payload"
    );
}

#[test]
fn test_native_tuple_new_field_drops_recursively_once() {
    // Arrange: RFC-009 §3.2 聚合值的 Drop 递归结算各字段（含嵌套元组）。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { h = ((ProbeHandle(1), 2), 3); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "nested tuple aggregate source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "fresh nested tuple fields must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "nested tuple Drop must reach its resource field once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "nested tuple Drop must leave no holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "nested tuple field Drop must destroy the payload once"
    );
}

#[test]
fn test_native_discarded_tuple_literal_drops_field() {
    let _counter_guard = lock_counters(2);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { anchor = ProbeHandle(0); (ProbeHandle(1), 2); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "discarded tuple literal source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "discarded tuple literal must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "anchor and discarded tuple field must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded tuple field must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "final holder drop must destroy payload once"
    );
}

#[test]
fn test_native_discarded_while_tuple_literal_drops_each_iteration() {
    // Arrange: 丢弃的 while 表达式每轮体尾新建含资源字段的元组；每个动态持有者各释放一次。
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { mut i = 0; while i < 2 { i = i + 1; (LinearHandle(i), 2) }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded while tuple literal source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "each iteration's discarded tuple resource field must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded while tuple literal must not leak an iteration holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the last iteration holder drop destroys the payload once"
    );
}

#[test]
fn test_native_discarded_tuple_field_read_keeps_tuple_owner() {
    // Arrange: 读取并丢弃元组资源字段结果，字段仍归元组所有者，不得因未绑定读取泄漏或二次 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { h = (LinearHandle(1), 2); h.0; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded tuple field source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "tuple owner must drop its field once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded tuple field must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "tuple field payload must be destroyed once"
    );
}

#[test]
fn test_native_discarded_if_tuple_literal_drops_selected_once() {
    // Arrange: 丢弃的 if 表达式两支都新建含资源字段的元组；只释放被选中分支的持有者，另有独立 anchor。
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { anchor = LinearHandle(0); if true { (LinearHandle(1), 2) } else { (LinearHandle(3), 4) }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded if tuple literal source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the anchor and only the selected branch tuple's resource field must drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded if tuple literal must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "selected tuple resource payload must be destroyed once"
    );
}

#[test]
fn test_native_discarded_match_tuple_literal_drops_selected_arm_once() {
    // Arrange: 丢弃的 match 结果由 arm 尾的新建元组提供；只释放选中 arm 的资源字段。
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { anchor = LinearHandle(0); match 1 { 1 -> (LinearHandle(1), 2), _ -> (LinearHandle(3), 4) }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded match tuple literal source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the anchor and selected match arm tuple resource field must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded match tuple literal must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "selected match tuple payload must be destroyed once"
    );
}

#[test]
fn test_native_discarded_for_tuple_literal_drops_each_iteration() {
    // Arrange: 丢弃的 for 体尾每轮新建含资源字段的元组；每个动态持有者各释放一次。
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { for i in [1, 2] { (LinearHandle(i), 2) }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded for tuple literal source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "each for iteration's discarded tuple resource field must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded for tuple literal must not leak an iteration holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the last iteration holder drop destroys the payload once"
    );
}

#[test]
fn test_discarded_branch_moves_release_each_taken_arm() {
    // Arrange
    let body = "(if side { make(1) } else { make(2) }); return";

    // Act & Assert
    for side in [true, false] {
        assert_branch_holders(body, side, 1);
    }
}

#[test]
fn test_discarded_branch_void_tail_releases_selected_holder() {
    // Arrange
    let body = "if side { make(1) } else { make(2) }";

    // Act & Assert
    for side in [true, false] {
        assert_branch_holders(body, side, 1);
    }
}

#[test]
fn test_discarded_branch_mixed_local_read_never_drops_twice() {
    // Arrange
    let body = "if side { make(1) } else { h }";

    // Act & Assert
    assert_branch_holders(body, false, 0);
    assert_branch_holders(body, true, 1);
}

#[test]
fn test_discarded_branch_nested_forwarding_releases_once() {
    // Arrange
    let body = "if side { if side { make(1) } else { make(2) } } else { make(3) }";

    // Act & Assert
    assert_branch_holders(body, true, 1);
}

#[test]
fn test_discarded_branch_bound_result_keeps_local_owner() {
    assert_branch_holders(
        "bound = if side { make(1) } else { make(2) }; bound.value",
        false,
        1,
    );
}

#[test]
fn test_discarded_branch_return_survives_borrow_until_owner_exit() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        pick: (side: Bool) -> LinearHandle = { if side { LinearHandle(1) } else { LinearHandle(2) } }
        read: (value: &LinearHandle) -> Int = { return value.value }
        main: () -> Void = { h = pick(false); probe_expect_two(read(h)) }
        main()
        "#,
        &[
            ("probe_drop", "(self: Self) -> Void"),
            ("probe_expect_two", "(value: Int) -> Void"),
        ],
    );

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "a returned holder must stay readable: {execution:?}"
    );
    assert_eq!(
        EXPECT_TWO_CALLS.load(Ordering::SeqCst),
        1,
        "the borrow must observe the selected holder"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "only the final owner drops the result"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the returned holder must not leak"
    );
}

#[test]
fn test_discarded_branch_without_else_skips_untaken_owner() {
    // Arrange
    let body = "if side { make(1) }";

    // Act & Assert
    assert_branch_holders(body, false, 0);
    assert_branch_holders(body, true, 1);
}

#[test]
fn test_native_bare_return_releases_live_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Drop(ProbeHandle), drop = probe_drop[0], }
        main: () -> Void = { resource = ProbeHandle(1); if true { return } }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    native_interpreter()
        .execute_module(&module)
        .expect("bare return must execute successfully");

    // Assert
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "bare return must release the holder"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "bare return must execute Drop before Ret"
    );
}

#[test]
fn test_native_nested_return_releases_outer_and_reassigned() {
    // Arrange
    let _counter_guard = lock_counters(2);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Drop(ProbeHandle), drop = probe_drop[0], }
        main: () -> Int = {
            mut resource = ProbeHandle(1)
            if true { resource = ProbeHandle(2); return 0 } else { 1 }
            return 1
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    native_interpreter()
        .execute_module(&module)
        .expect("nested return must execute successfully");

    // Assert
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "outer and inner holders must both be released"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "nested return must execute exactly two Drops"
    );
}

#[test]
fn test_native_try_after_consume_does_not_drop_moved_holder() {
    // Arrange
    let _counter_guard = lock_counters(2);
    let module = native_module(
        r#"
        use std.result
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        consume: (resource: LinearHandle, outcome: Result(Int, String)) -> Result(Int, String) = {
            return outcome
        }
        run: (outcome: Result(Int, String)) -> Result(Int, String) = {
            resource = LinearHandle(1)
            value = consume(resource, outcome)?
            return Result(Int, String).ok(value)
        }
        main: () -> Void = {
            run(Result(Int, String).ok(1))
            run(Result(Int, String).err("boom"))
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    native_interpreter()
        .execute_module(&module)
        .expect("success and failure ? paths must execute successfully");

    // Assert
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "Consume must own both holders on both paths"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "only the two explicit Consume Drops may execute"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the final transferred holder must destroy the payload once"
    );
}

#[test]
fn test_native_reassignment_releases_previous_holder_once() {
    // Arrange
    let _counter_guard = lock_counters(2);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Drop(ProbeHandle), drop = probe_drop[0], }
        main: () -> Void = { mut resource = ProbeHandle(1); resource = ProbeHandle(2) }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    native_interpreter()
        .execute_module(&module)
        .expect("reassignment must execute successfully");

    // Assert
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "both old and new holders must be released"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "reassignment must execute one old Drop and one scope Drop"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the final holder drop must destroy the payload once"
    );
}

#[test]
fn test_native_borrow_releases_only_source_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        read: (value: &ProbeHandle) -> Int = { return value.value }
        main: () -> Void = { source = ProbeHandle(1); read(source) }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    native_interpreter()
        .execute_module(&module)
        .expect("Borrow call must execute successfully");

    // Assert
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "Borrow must not create an owning Dup temporary"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "Borrow must drop only the source holder"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "Borrow must leave no live holder"
    );
}

#[test]
fn test_native_consume_releases_dup_temporary_and_source_once() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        consume: (value: ProbeHandle) -> Int = { return value.value }
        main: () -> Void = { source = ProbeHandle(1); consume(source) }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    native_interpreter()
        .execute_module(&module)
        .expect("Consume call must execute successfully");

    // Assert
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "Consume must create one owning Dup temporary"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "Consume temporary and source must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "Consume must leave no live holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final holder drop may destroy"
    );
}

#[test]
fn test_native_spawn_upvalue_consume_releases_dup_temporary() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        consume: (value: ProbeHandle) -> Int = { return value.value }
        noop: () -> Void = { return }
        main: () -> Void = { resource = ProbeHandle(1); result = spawn { consume(resource); noop() }; return }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "spawn upvalue Consume must execute successfully: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "the captured value must create one owning Consume temporary"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the Consume temporary and source local must each Drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the completed spawn must not leak its Consume temporary"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final source-holder Drop may destroy the payload"
    );
}

#[test]
fn test_native_global_consume_releases_only_dup_temporary() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        resource: ProbeHandle = ProbeHandle(1)
        consume: (value: ProbeHandle) -> Int = { return value.value }
        main: () -> Void = { observed = consume(resource); return }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "global Consume must execute successfully: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "the global value must create one owning Consume temporary"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "only the Consume temporary drops; the global root remains alive"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        1,
        "exactly the global root must remain after main returns"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        0,
        "releasing a global Consume temporary must not destroy the global payload"
    );
}

#[test]
fn test_native_branch_move_releases_alive_path() {
    // Arrange
    let _counter_guard = lock_counters(2);
    let module = native_module(
        r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        consume: (resource: LinearHandle) -> Void = { return }
        run: (move_it: Bool) -> Void = {
            resource = LinearHandle(1)
            if move_it { consume(resource) } else {}
        }
        main: () -> Void = { run(true); run(false) }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );

    // Act
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "both branch outcomes must execute successfully: {execution:?}; bytecode={module:#?}"
    );

    // Assert
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "Move and Alive branches must each release once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "normal exit must release the Alive branch holder"
    );
}

#[test]
fn test_native_branch_move_try_releases_alive_path() {
    // Arrange
    let _counter_guard = lock_counters(4);
    let ir = native_ir(
        r#"
        use std.result
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        consume: (resource: LinearHandle) -> Void = { return }
        noop: () -> Void = { return }
        run: (outcome: Result(Int, String), move_it: Bool) -> Result(Int, String) = {
            resource = LinearHandle(1)
            if move_it { consume(resource) } else { noop() }
            value = outcome?
            return Result(Int, String).ok(value)
        }
        main: () -> Void = {
            run(Result(Int, String).ok(1), false)
            run(Result(Int, String).ok(1), true)
            run(Result(Int, String).err("boom"), false)
            run(Result(Int, String).err("boom"), true)
        }
        main()
        "#,
        DUP_DROP_SIGNATURES,
    );
    let module = native_bytecode(ir.clone());

    // Act
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "branch and ? combinations must execute successfully: {execution:?}"
    );

    // Assert
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        4,
        "every branch and ? outcome must release exactly once; run_ir={:#?}",
        ir.functions
            .iter()
            .find(|function| function.name == "run")
            .expect("run bytecode must exist")
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "no branch or ? path may leak a holder"
    );
}

#[test]
fn test_for_normal_exit_drops_iteration_holder() {
    // Arrange
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { for resource in [LinearHandle(1), LinearHandle(2)] { resource.value } }
        main()
    "#;
    // Act
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(execution.is_ok(), "normal for must execute: {execution:?}");
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "each iteration must reset owning and Drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "normal for must not leak"
    );
}

#[test]
fn test_for_break_drops_iteration_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { for resource in [LinearHandle(1)] { break } }
        main()
    "#;
    // Act
    assert_single_holder_released(source);
    // Assert: the helper checks execution, one Drop and zero live holders.
}

#[test]
fn test_for_continue_drops_iteration_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { for resource in [LinearHandle(1)] { continue } }
        main()
    "#;
    // Act
    assert_single_holder_released(source);
    // Assert: the helper checks execution, one Drop and zero live holders.
}

#[test]
fn test_for_return_drops_iteration_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        run: () -> Int = { for resource in [LinearHandle(1)] { return 0 }; return 1 }
        main: () -> Void = { run() }
        main()
    "#;
    // Act
    assert_single_holder_released(source);
    // Assert: the helper checks execution, one Drop and zero live holders.
}

#[test]
fn test_for_try_failure_drops_iteration_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        use std.result
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        run: (outcome: Result(Int, String)) -> Result(Int, String) = {
            for resource in [LinearHandle(1)] { value = outcome? }
            return Result(Int, String).ok(0)
        }
        main: () -> Void = { run(Result(Int, String).err("boom")) }
        main()
    "#;
    // Act
    assert_single_holder_released(source);
    // Assert: the helper checks execution, one Drop and zero live holders.
}

#[test]
fn test_move_consume_empty_yx_body_drops_argument() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        consume: (resource: LinearHandle) -> Void = { return }
        main: () -> Void = { resource = LinearHandle(1); consume(resource) }
        main()
    "#;
    // Act
    assert_single_holder_released(source);
    // Assert: the helper checks the real user Drop, not a native self-count.
}

#[test]
fn test_overwrite_after_move_skips_old_and_drops_new() {
    // Arrange
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        take: (resource: LinearHandle) -> Void = { return }
        main: () -> Void = { mut resource = LinearHandle(1); take(resource); resource = LinearHandle(2) }
        main()
    "#;
    // Act
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(
        execution.is_ok(),
        "Move then overwrite must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "only consumed and replacement holders Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "Move then overwrite must not leak"
    );
}

#[test]
fn test_overwrite_self_move_reacquires_one_holder() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { mut resource = LinearHandle(1); resource = resource }
        main()
    "#;
    // Act
    assert_single_holder_released(source);
    // Assert: the helper checks exactly one final Drop.
}

#[test]
fn test_owning_rebase_phi_preserves_jump_and_value() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        run: (choose_left: Bool) -> Int = {
            resource = LinearHandle(1)
            value = if choose_left { 1 } else { 2 }
            probe_expect_two(value)
            return value
        }
        main: () -> Void = { run(false) }
        main()
    "#;
    let signatures = [
        ("probe_drop", "(self: Self) -> Void"),
        ("probe_expect_two", "(value: Int) -> Void"),
    ];
    // Act
    let module = native_module(source, &signatures);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(
        execution.is_ok(),
        "Phi and owning init must execute: {execution:?}"
    );
    assert_eq!(
        EXPECT_TWO_CALLS.load(Ordering::SeqCst),
        1,
        "Phi value must survive rebase"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "owning holder must Drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "Phi path must not leak"
    );
}

#[test]
fn test_owning_rebase_phi_true_branch_preserves_value() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        run: (choose_left: Bool) -> Int = {
            resource = LinearHandle(1)
            value = if choose_left { 2 } else { 1 }
            probe_expect_two(value)
            return value
        }
        main: () -> Void = { run(true) }
        main()
    "#;
    let signatures = [
        ("probe_drop", "(self: Self) -> Void"),
        ("probe_expect_two", "(value: Int) -> Void"),
    ];
    // Act
    let module = native_module(source, &signatures);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(
        execution.is_ok(),
        "true Phi branch must execute: {execution:?}"
    );
    assert_eq!(
        EXPECT_TWO_CALLS.load(Ordering::SeqCst),
        1,
        "true branch value must survive rebase"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "true branch holder must Drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "true branch must not leak"
    );
}

const VALUE_HANDLERS: &[(&str, &str)] = &[
    ("probe_dup_value", "(value: Int) -> Int"),
    ("probe_drop_value", "(value: Int) -> Void"),
];

/// RFC-011 §2.4：若取得持有权后还有可能溢出的运算，定义侧不能导出无补偿的调用。
#[test]
fn test_yx_lifecycle_rejects_retain_before_fallible_arithmetic() {
    // Arrange
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            probe_dup_value(self.value)
            return ProbeHandle(self.value + 1)
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
        "#;
    // Act
    let (result, _) = check_native_source(source, VALUE_HANDLERS);

    // Assert
    assert!(
        result
            .diagnostics
            .iter()
            .any(|d| d.code == "E4023" && d.span.is_some_and(|s| !s.is_dummy())),
        "retain preceding a possible overflow needs settlement: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_yx_lifecycle_methods_execute_bodies() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            return ProbeHandle(probe_dup_value(self.value + 1))
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
        "#,
        VALUE_HANDLERS,
    );

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "ordinary YX dup/drop bodies and their native assertions must pass: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "ordinary YX dup body must execute once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "ordinary YX drop body must execute twice"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "ordinary YX methods must leave no holder"
    );
}

#[test]
fn test_yx_generic_lifecycle_methods_execute_monomorphized_bodies() {
    // Arrange
    let source = r#"
        use std.assert
        mut dup_calls = 0
        mut drop_calls = 0
        ProbeHandle: (T: Type) -> Type = {
            value: Int,
            Dup(ProbeHandle(T)),
            Drop(ProbeHandle(T)),
        }
        ProbeHandle.dup: (T: Type) -> ((self: &ProbeHandle(T)) -> ProbeHandle(T)) = (self) => {
            dup_calls = dup_calls + 1
            return ProbeHandle(T)(self.value)
        }
        ProbeHandle.drop: (T: Type) -> ((self: ProbeHandle(T)) -> Void) = (self) => {
            drop_calls = drop_calls + 1
            return
        }
        main: () -> Void = {
            first = ProbeHandle(Int)(1)
            second = first
            assert.assert(second.value == 1, "generic Dup must preserve the payload")
        }
        main()
        assert.assert(dup_calls == 1, "generic Dup body must execute once")
        assert.assert(drop_calls == 2, "both generic holders must execute their Drop bodies")
    "#;
    let mut compiler = crate::frontend::Compiler::new();
    let ir = compiler
        .compile_with_source("generic_lifecycle.yx", source)
        .expect("generic lifecycle source must compile through monomorphization");
    let file = CodegenContext::new(ir)
        .generate()
        .expect("generic lifecycle IR must translate");
    let module = BytecodeModule::from(file);
    let mut interpreter = Interpreter::new();

    // Act
    let execution = interpreter.execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic YX Dup/Drop bodies and their count assertions must pass: {execution:?}"
    );
}

#[test]
fn test_dup_translation_zero_production_reports_source_span() {
    // Arrange
    let span = Span::new(
        Position {
            line: 3,
            column: 5,
            offset: 17,
        },
        Position {
            line: 3,
            column: 8,
            offset: 20,
        },
    );
    let module = ModuleIR {
        functions: vec![FunctionIR {
            name: "invalid_dup".to_string(),
            def: None,
            params: Vec::new(),
            return_type: MonoType::Void,
            generic_params: None,
            body: FunctionBody::Code {
                blocks: vec![BasicBlock {
                    label: 0,
                    instructions: vec![Instruction::Dup { span }],
                    successors: Vec::new(),
                }],
                entry: 0,
                locals: Vec::new(),
                values: Vec::new(),
                value_slots: Vec::new(),
            },
        }],
        ..ModuleIR::default()
    };

    // Act
    let result = CodegenContext::new(module).generate();

    // Assert
    let diagnostic = result.expect_err("zero-production IR Dup must be rejected");
    assert_eq!(
        diagnostic.span,
        Some(span),
        "the IR error must preserve its source position"
    );
    assert!(
        diagnostic.message.contains("IR Dup"),
        "the error must name the unlowered IR instruction: {}",
        diagnostic.message
    );
}

/// 断言无捕获动态调用的 YX Dup 方法体可被证明并执行：一次 Dup、两次 Drop、零泄漏。
fn assert_yx_calldyn_dup_body_executes(source: &str) {
    let _counter_guard = lock_counters(1);
    let module = native_module(source, VALUE_HANDLERS);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "dynamic-call Dup body must execute: {execution:?} for source: {source}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "dynamic-call Dup body must execute one Dup (source: {source})"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "both holders must execute their Drop bodies (source: {source})"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "dynamic-call Dup body must leave no live holder (source: {source})"
    );
}

#[test]
fn test_yx_lifecycle_dup_body_nested_calldyn_executes() {
    // Arrange: Dup 方法体调用函数值返回的闭包 `get_seven()()`（RFC-009 §1.2、RFC-011 §2.4）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        get_seven: () -> (() -> Int) = { return () => { return 7 } }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            return ProbeHandle(probe_dup_value(get_seven()()))
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
    "#;

    // Act
    assert_yx_calldyn_dup_body_executes(source);

    // Assert: helper checks execution, one Dup, two Drops, and zero live holders.
}

#[test]
fn test_yx_lifecycle_dup_body_alias_calldyn_executes() {
    // Arrange: 局部别名 `f = make_seven` 后经 `f()` 动态调用（RFC-009 §1.2、RFC-011 §2.4）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        make_seven: () -> Int = { return 7 }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            f = make_seven
            return ProbeHandle(probe_dup_value(f()))
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
    "#;

    // Act
    assert_yx_calldyn_dup_body_executes(source);

    // Assert: helper checks execution, one Dup, two Drops, and zero live holders.
}

#[test]
fn test_yx_lifecycle_dup_body_local_lambda_calldyn_executes() {
    // Arrange: 无捕获局部闭包 `f = () => { return 7 }` 后经 `f()` 动态调用（RFC-009 §1.2、RFC-011 §2.4）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            f = () => { return 7 }
            return ProbeHandle(probe_dup_value(f()))
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
    "#;

    // Act
    assert_yx_calldyn_dup_body_executes(source);

    // Assert: helper checks execution, one Dup, two Drops, and zero live holders.
}

#[test]
fn test_yx_lifecycle_dup_body_typed_local_lambda_calldyn_executes() {
    // Arrange: 带显式函数类型标注的无捕获局部闭包经 f() 动态调用（RFC-009 §1.2、RFC-011 §2.4）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            f: () -> Int = () => { return 7 }
            return ProbeHandle(probe_dup_value(f()))
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
    "#;

    // Act
    assert_yx_calldyn_dup_body_executes(source);

    // Assert: helper checks execution, one Dup, two Drops, and zero live holders.
}

#[test]
fn test_yx_lifecycle_dup_body_typed_parameter_lambda_calldyn_executes() {
    // Arrange: 带参数类型标注的无捕获局部闭包经 f(3) 动态调用（RFC-009 §1.2、RFC-011 §2.4）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            f: (x: Int) -> Int = (x) => x + 2
            return ProbeHandle(probe_dup_value(f(3)))
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
    "#;

    // Act
    assert_yx_calldyn_dup_body_executes(source);

    // Assert: helper checks execution, one Dup, two Drops, and zero live holders.
}

#[test]
fn test_yx_lifecycle_dup_body_capturing_calldyn_stays_unproven() {
    // Arrange: 捕获 `self` 的闭包不得被结构契约接受（RFC-009 §1.2、RFC-011 §2.4）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            f = () => { return self.value }
            return ProbeHandle(f())
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
    "#;

    // Act
    let (result, _) = check_native_source(source, VALUE_HANDLERS);

    // Assert
    assert!(
        result.diagnostics.iter().any(|d| d.code == "E4023"),
        "capturing closure in a lifecycle body must stay unproven: {:?}",
        result.diagnostics
    );
}

#[test]
fn test_yx_lifecycle_dup_body_typed_capturing_calldyn_stays_unproven() {
    // Arrange: 显式函数类型标注不能让捕获 self 的闭包绕过结构契约限制。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            f: () -> Int = () => { return self.value }
            return ProbeHandle(f())
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
    "#;

    // Act
    let (result, _) = check_native_source(source, VALUE_HANDLERS);

    // Assert
    assert!(
        result.diagnostics.iter().any(|d| d.code == "E4023"),
        "a typed capturing closure in a lifecycle body must stay unproven: {:?}",
        result.diagnostics
    );
}

/// 断言聚合字段读取的用户计数：文案包含源码，便于红测定位实际值。
fn assert_aggregate_field_read_counts(
    source: &str,
    expected_dups: usize,
    expected_drops: usize,
) {
    let module = native_module(source, DUP_DROP_SIGNATURES);
    assert_aggregate_field_read_counts_from_module(&module, source, expected_dups, expected_drops);
}

fn assert_aggregate_field_read_counts_from_module(
    module: &BytecodeModule,
    source: &str,
    expected_dups: usize,
    expected_drops: usize,
) {
    let _counter_guard = lock_counters(1);
    let execution = native_interpreter().execute_module(module);
    assert!(
        execution.is_ok(),
        "aggregate field read source must execute: {execution:?} for source: {source}"
    );
    let dups = DUP_CALLS.load(Ordering::SeqCst);
    let drops = DROP_CALLS.load(Ordering::SeqCst);
    let live = LIVE_HOLDERS.load(Ordering::SeqCst);
    let destroys = DESTROY_CALLS.load(Ordering::SeqCst);
    assert_eq!(
        dups,
        expected_dups,
        "field read must call Dup the expected number of times (dups={dups}, drops={drops}, live={live}, destroys={destroys}, source={source})"
    );
    assert_eq!(
        drops,
        expected_drops,
        "each holder must drop exactly once (dups={dups}, drops={drops}, live={live}, destroys={destroys}, source={source})"
    );
    assert_eq!(
        live,
        0,
        "field read must leave no live holder (dups={dups}, drops={drops}, live={live}, destroys={destroys}, source={source})"
    );
    assert_eq!(
        destroys,
        1,
        "only the final holder may destroy the payload (dups={dups}, drops={drops}, live={live}, destroys={destroys}, source={source})"
    );
}

#[test]
fn test_native_struct_field_read_dups_for_assignment() {
    // Arrange: 结构体字段读取赋给新绑定，Dup 契约字段必须隐式 Dup（RFC-009 §1.2）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Holder: Type = { inner: ProbeHandle, }
        main: () -> Void = { h = Holder(ProbeHandle(1)); x = h.inner; return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_struct_field_read_dups_for_call_argument() {
    // Arrange: 结构体字段读取按值传参，必须隐式 Dup 后再交给 callee（RFC-009 §1.2）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Holder: Type = { inner: ProbeHandle, }
        take: (p: ProbeHandle) -> Void = { return }
        main: () -> Void = { h = Holder(ProbeHandle(1)); take(h.inner); return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_tuple_field_read_dups_for_assignment() {
    // Arrange: 元组字段读取赋给新绑定，Dup 契约字段必须隐式 Dup（RFC-009 §1.2）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { t = (ProbeHandle(1), 2); x = t.0; return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_tuple_field_read_dups_for_call_argument() {
    // Arrange: 元组字段读取按值传参，必须隐式 Dup 后再交给 callee（RFC-009 §1.2）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        take: (p: ProbeHandle) -> Void = { return }
        main: () -> Void = { t = (ProbeHandle(1), 2); take(t.0); return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_struct_tuple_field_read_dups_for_assignment() {
    // Arrange: 结构体字段为含 Dup 字段的元组时，整体读取仍须隐式 Dup（RFC-009 §1.2/§1.3）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Outer: Type = { pair: (ProbeHandle, Int), }
        main: () -> Void = { o = Outer((ProbeHandle(1), 2)); x = o.pair; return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_tuple_index_read_dups_for_assignment() {
    // Arrange: 元组下标读取含 Dup 字段的元素时，与字段读取同样须隐式 Dup（RFC-009 §1.2/§1.3）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { t = (ProbeHandle(1), 2); x = t[0]; return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_tuple_index_read_dups_for_call_argument() {
    // Arrange: 元组下标读取按值传参，必须在交给 callee 前隐式 Dup（RFC-009 §1.2）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        take: (p: ProbeHandle) -> Void = { return }
        main: () -> Void = { t = (ProbeHandle(1), 2); take(t[0]); return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_call_result_field_read_dups_for_assignment() {
    // Arrange: 临时调用结果的字段读取没有变量根，仍须按字段契约隐式 Dup（RFC-009 §1.2/§1.3）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Holder: Type = { inner: ProbeHandle, }
        make: () -> Holder = { return Holder(ProbeHandle(1)) }
        main: () -> Void = { x = make().inner; return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 1, 2);
}

#[test]
fn test_native_call_result_field_read_dups_for_call_argument() {
    // Arrange: 临时调用结果的字段读取按值传参，Dup 必须早于临时基值的释放（RFC-009 §1.2）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Holder: Type = { inner: ProbeHandle, }
        make: () -> Holder = { return Holder(ProbeHandle(1)) }
        take: (p: ProbeHandle) -> Void = { return }
        main: () -> Void = { take(make().inner); return }
        main()
    "#;
    let module = native_module_without_scope_facts(source, DUP_DROP_SIGNATURES);

    // Act & Assert
    assert_aggregate_field_read_counts_from_module(&module, source, 1, 2);
}

#[test]
fn test_native_nested_named_struct_fields_drop_recursively_once() {
    // Arrange: 中间层 Holder 无显式 Drop，但字段 LinearHandle 有显式 Drop；Outer 字段为具名 Holder。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Holder: Type = { inner: LinearHandle, }
        Outer: Type = { holder: Holder, }
        main: () -> Void = { o = Outer(Holder(LinearHandle(1))); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "nested named struct source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "nested named struct fields must recursively drop LinearHandle once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "nested named struct fields must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "nested named struct fields must destroy payload once"
    );
}

#[test]
fn test_native_nested_generic_struct_fields_drop_recursively_once() {
    // Arrange: Holder(T) 的字段类型来自类型参数，Outer 字段为 Holder(LinearHandle)。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Holder: (T: Type) -> Type = { inner: T, }
        Outer: Type = { holder: Holder(LinearHandle), }
        main: () -> Void = { x: LinearHandle = LinearHandle(1); h = Holder(x); o = Outer(h); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "nested generic struct source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "nested generic struct fields must recursively drop LinearHandle once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "nested generic struct fields must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "nested generic struct fields must destroy payload once"
    );
}

#[test]
fn test_native_struct_field_read_borrow_argument_does_not_dup() {
    // Arrange: 字段读取按只读借用传参，不复制持有者（RFC-009 §2.1）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Holder: Type = { inner: ProbeHandle, }
        peek: (p: &ProbeHandle) -> Void = { return }
        main: () -> Void = { h = Holder(ProbeHandle(1)); peek(h.inner); return }
        main()
    "#;

    // Act & Assert
    assert_aggregate_field_read_counts(source, 0, 1);
}

#[test]
fn test_native_move_field_read_does_not_dup() {
    // Arrange: Move 契约（仅 Drop、无 Dup）字段读取不得盲目 Dup（RFC-009 §1.2/§1.3）。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        MoveHolder: Type = { inner: LinearHandle, }
        main: () -> Void = { h = MoveHolder(LinearHandle(1)); x = h.inner; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "Move field read source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "Move-contract field read must not execute Dup"
    );
}
