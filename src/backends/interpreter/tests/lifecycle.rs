//! RFC-009 §1.2/§2.4/§3.2：普通/native Dup/Drop 的 VM 直驱与零生产 IR 负例。
//! RFC-009 §3.3：Weak.upgrade 返回的 Option(S) 的 Some 载荷持有一份强句柄，
//! 作用域出口的聚合 Drop 必须释放该句柄。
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

fn native_expect_live_two(
    _args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    assert_eq!(
        (
            DUP_CALLS.load(Ordering::SeqCst),
            DROP_CALLS.load(Ordering::SeqCst),
            LIVE_HOLDERS.load(Ordering::SeqCst)
        ),
        (1, 0, 2),
        "the duplicated if-result argument must stay alive until the callee runs"
    );
    Ok(RuntimeValue::Void)
}

const DUP_DROP_SIGNATURES: &[(&str, &str)] = &[
    ("probe_dup", "(self: &Self) -> Self"),
    ("probe_drop", "(self: Self) -> Void"),
];

fn native_ir(
    source: &str,
    signatures: &[(&str, &str)],
) -> ModuleIR {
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
    assert!(
        result.diagnostics.is_empty(),
        "native lifecycle source must typecheck: {:?}",
        result.diagnostics
    );
    assert!(
        !result.release_plan.drops.is_empty()
            || !result.release_plan.consume_value_moves.is_empty(),
        "native ProbeHandle scope must produce Drop facts: {:?}",
        result.release_plan
    );
    AstToIrGenerator::new_with_type_result(
        &result,
        ModuleRegistry::with_std(),
        None,
        TypeLevelNamespace::scan_one(&parsed.module),
    )
    .generate_module_ir(&parsed.module)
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
    signatures: &[(&str, &str)],
) -> BytecodeModule {
    native_bytecode(native_ir(source, signatures))
}

fn native_interpreter() -> Interpreter {
    let mut interpreter = Interpreter::new();
    interpreter
        .ffi_registry_mut()
        .register("probe_dup", native_dup);
    interpreter
        .ffi_registry_mut()
        .register("probe_drop", native_drop);
    interpreter
        .ffi_registry_mut()
        .register("probe_consume", native_consume);
    interpreter
        .ffi_registry_mut()
        .register("probe_dup_value", native_dup_value);
    interpreter
        .ffi_registry_mut()
        .register("probe_drop_value", native_drop_value);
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
        .ffi_registry_mut()
        .register("probe_expect_live_two", native_expect_live_two);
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
fn test_native_overwrite_in_branch_releases_old_holder() {
    // Arrange: 重赋值位于条件分支时，未走分支的旧持有者由出口 Drop 结算（RFC-009 §3.2「分支汇合」）。
    let _counter_guard = lock_counters(3);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        run: (side: Bool) -> Void = { mut resource = LinearHandle(1); if side { resource = LinearHandle(2) } }
        main: () -> Void = { run(true); run(false) }
        main()
    "#;
    // Act
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    // Assert
    assert!(
        execution.is_ok(),
        "branch overwrite must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        3,
        "branch overwrite must drop the old holder only when the branch is taken"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "branch overwrite must not leak"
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

#[test]
fn test_yx_lifecycle_methods_execute_bodies() {
    // Arrange
    let _counter_guard = lock_counters(1);
    let signatures = [
        ("probe_dup_value", "(value: Int) -> Int"),
        ("probe_drop_value", "(value: Int) -> Void"),
    ];
    let module = native_module(
        r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), }
        ProbeHandle.dup: (self: &ProbeHandle) -> ProbeHandle = {
            probe_dup_value(self.value)
            return ProbeHandle(self.value + 1)
        }
        ProbeHandle.drop: (self: ProbeHandle) -> Void = { probe_drop_value(self.value); return }
        main: () -> Void = { first = ProbeHandle(1); second = first }
        main()
        "#,
        &signatures,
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

fn assert_value_position_dup_balances(source: &str) {
    let _counter_guard = lock_counters(1);
    let signatures = [
        DUP_DROP_SIGNATURES,
        &[("probe_expect_live_two", "(marker: Int) -> Void")],
    ]
    .concat();
    let module = native_module(source, &signatures);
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
fn test_native_while_value_tail_dup_read_balances_holders() {
    // Arrange: while 体尾读 Dup 契约绑定 source，值绑定 last 每轮写入前先求值。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = {
            source = ProbeHandle(1)
            mut i = 0
            last = while i < 1 { i = i + 1; source }
            return
        }
        main()
    "#;

    // Act
    assert_value_position_dup_balances(source);

    // Assert: 共享判据钉住 dups=1、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_call_arg_if_tail_dup_read_balances_holders() {
    // Arrange: 按值实参的 if 分支尾读 Dup 契约绑定 source。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        take: (p: ProbeHandle) -> Void = { probe_expect_live_two(0); return }
        main: () -> Void = {
            source = ProbeHandle(1)
            take(if true { source } else { source })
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
fn test_native_implicit_return_if_tail_dup_read_balances_holders() {
    // Arrange: 函数体尾是 if 表达式，分支尾读 Dup 契约绑定 source。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        make: (c: Bool) -> ProbeHandle = { source = ProbeHandle(1); if c { source } else { source } }
        main: () -> Void = { h = make(true); return }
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
fn test_native_if_call_arg_temporary_drops_once() {
    // Arrange: if 表达式的新建结果经分支汇合后直接作为按值实参。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        take: (p: ProbeHandle) -> Void = { return }
        main: () -> Void = { anchor = ProbeHandle(0); take(if true { ProbeHandle(1) } else { ProbeHandle(2) }); return }
        main()
    "#;

    // Act
    assert_constructed_temporary_drops(source);

    // Assert: 共享判据钉住 dups=0、drops=2、live=0、destroys=1。
}

#[test]
fn test_native_block_call_arg_temporary_drops_once() {
    // Arrange: 块表达式的新建结果直接作为按值实参。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        take: (p: ProbeHandle) -> Void = { return }
        main: () -> Void = { anchor = ProbeHandle(0); take({ ProbeHandle(1) }); return }
        main()
    "#;

    // Act
    assert_constructed_temporary_drops(source);

    // Assert: 共享判据钉住 dups=0、drops=2、live=0、destroys=1。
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
fn test_native_match_arm_tail_dup_read_balances_holders() {
    // Arrange: match 表达式在赋值右值中，arm 尾读 Dup 契约绑定 source。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = {
            source = ProbeHandle(1)
            h = match 1 { 1 -> source, _ -> source }
            return
        }
        main()
    "#;

    // Act
    assert_value_position_dup_balances(source);

    // Assert: 共享判据钉住 dups=1、drops=2、live=0、destroys=1。
}

fn assert_linear_branch_tail_move_balances(source: &str) {
    let _counter_guard = lock_counters(1);
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "the linear branch-tail move source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "a linear Drop value has no implicit Dup site to call"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "the moved holder must be dropped exactly once, not also at original scope"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the moved holder must not leak or be dropped twice"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "destroy happens only after the final holder is dropped"
    );
}

#[test]
fn test_native_if_tail_move_linear_holder_balances() {
    // Arrange: if 赋值右值，两个分支尾都读取 Move 契约绑定 source。
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = {
            source = LinearHandle(1)
            h = if true { source } else { source }
            return
        }
        main()
    "#;

    // Act
    assert_linear_branch_tail_move_balances(source);

    // Assert: 共享判据钉住 dups=0、drops=1、live=0、destroys=1。
}

#[test]
fn test_native_match_tail_move_linear_holder_balances() {
    // Arrange: match 赋值右值，各 arm 尾都读取 Move 契约绑定 source。
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = {
            source = LinearHandle(1)
            h = match 1 { 1 -> source, _ -> source }
            return
        }
        main()
    "#;

    // Act
    assert_linear_branch_tail_move_balances(source);

    // Assert: 共享判据钉住 dups=0、drops=1、live=0、destroys=1。
}

fn assert_linear_tail_call_arg_drops(source: &str) {
    let _counter_guard = lock_counters(2);
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "the branch-tail linear call argument source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "a linear Drop value has no implicit Dup site to call"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "the anchor holder and the moved call argument must each drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "the moved call argument must not leak or be dropped twice"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "destroy happens only after the final holder is dropped"
    );
}

#[test]
fn test_native_if_tail_move_call_arg_drops_once() {
    // Arrange: if 分支尾读 Move 绑定 source，结果直接作为按值实参（callee 消费）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        take: (v: LinearHandle) -> Void = { return }
        main: () -> Void = {
            anchor = ProbeHandle(0)
            source = LinearHandle(1)
            take(if true { source } else { source })
            return
        }
        main()
    "#;

    // Act
    assert_linear_tail_call_arg_drops(source);

    // Assert: 共享判据钉住 dups=0、drops=2（anchor + source）、live=0、destroys=1。
}

#[test]
fn test_native_match_tail_move_call_arg_drops_once() {
    // Arrange: match arm 尾读 Move 绑定 source，结果直接作为按值实参（callee 消费）。
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        take: (v: LinearHandle) -> Void = { return }
        main: () -> Void = {
            anchor = ProbeHandle(0)
            source = LinearHandle(1)
            take(match 1 { 1 -> source, _ -> source })
            return
        }
        main()
    "#;

    // Act
    assert_linear_tail_call_arg_drops(source);

    // Assert: 共享判据钉住 dups=0、drops=2（anchor + source）、live=0、destroys=1。
}

#[test]
fn test_native_block_tail_move_assignment_balances() {
    // Arrange: 赋值右值 block 尾读 Move 绑定 source；Block 初始化器曾被 walk 两遍。
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = {
            source = LinearHandle(1)
            h = { source }
            return
        }
        main()
    "#;

    // Act
    assert_linear_branch_tail_move_balances(source);

    // Assert: 共享判据钉住 dups=0、drops=1、live=0、destroys=1。
}

#[test]
fn test_native_return_param_move_balances() {
    // Arrange: 按值实参被 callee 原样返回，实参 Drop 责任随返回值移交。
    let _counter_guard = lock_counters(2);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        take: (value: LinearHandle) -> LinearHandle = { return value }
        main: () -> Void = {
            anchor = ProbeHandle(0)
            source = LinearHandle(1)
            h = take(source)
            return
        }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "return-param source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "linear return path must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "anchor and final returned holder must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "returned parameter must not leak or double drop"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the final holder drop may destroy the payload"
    );
}

#[test]
fn test_native_local_lambda_annotated_move_param_drops_in_callee() {
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { consume = (value: LinearHandle) => { return }; resource = LinearHandle(1); consume(resource) }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);
    let execution = native_interpreter().execute_module(&module);
    assert!(
        execution.is_ok(),
        "annotated local lambda source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "the annotated local lambda parameter must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "annotated local lambda parameter must not leak"
    );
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
fn test_native_tuple_move_field_drops_in_callee_scope() {
    // Arrange: 含 Move 字段的元组派生 Move；构造时字段所有权转入元组，元组出口递归调用字段 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { h = (LinearHandle(1), 2); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "move-field tuple source must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "move-field tuple Drop must drop its resource once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "move-field tuple must not leak its resource"
    );
}

#[test]
fn test_native_tuple_copy_duplicates_each_dup_field() {
    // Arrange: RFC-009 §1.3 元组按字段派生 Dup；整体赋值复制元组时每个 Dup 字段各执行一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { source = ProbeHandle(1); h = (source, 1); h2 = h; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "copied tuple source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        2,
        "tuple construction and whole-tuple copy must each Dup the field"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        3,
        "source plus two tuple holders must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "copied tuple holders must all be balanced"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the final holder drop must destroy the payload once"
    );
}

#[test]
fn test_native_tuple_element_read_dups_dup_field() {
    // Arrange: RFC-009 §1.2/§1.3 读取元组的 Dup 字段作为新绑定时必须复制字段持有者。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { h = (ProbeHandle(1), 2); x = h.0; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "tuple element read source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "reading a Dup tuple field must execute its Dup once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "tuple field and copied binding must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "tuple field copy must not double-drop or leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the final copied holder may destroy the payload once"
    );
}

#[test]
fn test_native_struct_ctor_takes_dup_field_ownership() {
    // Arrange: 构造器消费新建的 Dup 字段结果并把它放进结构体，不额外 Drop 字段持有者。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Wrapper: Type = { h: ProbeHandle }
        main: () -> Void = { w = Wrapper(ProbeHandle(1)); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "struct constructor source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "fresh constructor field must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "struct field must own exactly one drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "constructor field ownership must balance"
    );
}

#[test]
fn test_native_struct_with_dup_field_derives_dup() {
    // Arrange: RFC-009 §1.3 全部字段为 ValueCopy/Dup 的聚合派生 Dup（即使字段自身有 Drop）。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Wrapper: Type = { h: ProbeHandle }
        main: () -> Void = { w = Wrapper(ProbeHandle(1)); w2 = w; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "struct without explicit Drop must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "struct Dup derivation must Dup its Dup field"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "both struct copies must recursively drop the field once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "derived struct copies must stay balanced"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only final derived struct copy destroys the payload"
    );
}

#[test]
fn test_native_struct_ctor_dups_existing_source_field() {
    // Arrange: 构造器接收已存在的 Dup 字段值时隐式复制；复制出的持有者随字段进入结构体。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        Wrapper: Type = { h: ProbeHandle }
        main: () -> Void = { source = ProbeHandle(1); w = Wrapper(source); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "struct constructor from source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "constructor field must copy the source Dup handle once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "source and field holder must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "constructor Dup must balance source and field holders"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "last field holder drop must destroy payload once"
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
fn test_native_destructure_tuple_literal_drops_resource() {
    // Arrange: 元组字面量解构出的新绑定取得对应字段的所有权并参与作用域 Drop。
    let _counter_guard = lock_counters(2);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { anchor = ProbeHandle(0); (a, b) = (ProbeHandle(1), 2); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "destructure source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "fresh destructured field must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "anchor and destructured field must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "destructured field must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "last holder drop must destroy payload once"
    );
}

#[test]
fn test_native_destructure_dups_existing_dup_field() {
    // Arrange: 元组字面量解构读取已有 Dup 变量时按字段发生隐式 Dup，源保持可用。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { source = ProbeHandle(1); (a, b) = (source, 2); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "destructure Dup source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "destructuring must Dup the source field once"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "source and destructured field must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "destructure Dup must leave no holder"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only last holder drop destroys payload"
    );
}

#[test]
fn test_native_destructure_dup_tuple_var_dups_fields() {
    // Arrange: 解构一个仍存活的 Dup 元组变量时，绑定取得各字段的隐式 Dup。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { source = ProbeHandle(1); t = (source, 2); (a, b) = t; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "non-literal tuple destructure source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        2,
        "construction and destructuring must each Dup the resource field"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        3,
        "source, tuple field, and destructured field must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "non-literal destructure Dup must balance all holders"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only final holder drop destroys payload"
    );
}

#[test]
fn test_native_match_tuple_pattern_binding_drops_the_resource() {
    // Arrange: 新构造元组作为 match scrutinee 时，arm 模式绑定接管其资源字段并在臂出口 Drop。
    let _counter_guard = lock_counters(2);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { anchor = ProbeHandle(0); match (ProbeHandle(1), 2) { (a, b) -> a.value }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "match tuple pattern source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "fresh tuple bindings must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "anchor and match-bound field must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "match-bound field must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the match-bound owner drop destroys payload once"
    );
}

#[test]
fn test_native_match_pattern_var_scrutinee_keeps_single_owner() {
    // Arrange: 变量 scrutinee 的 match 模式绑定不能与源变量形成重复 Drop（未覆盖 Dup 前保持旧单持有者）。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { source = ProbeHandle(1); t = (source, 2); match t { (a, b) -> a.value }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "match variable scrutinee source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        1,
        "tuple construction still performs the only Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "source and tuple field must each drop once without binding overdrop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "variable scrutinee match must not double drop"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only final holder destroys payload once"
    );
}

#[test]
fn test_native_match_guard_failure_drops_pattern_binding() {
    // Arrange: 模式已绑定新构造的资源但守卫失败，绑定在转入下一臂前必须释放。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { match (ProbeHandle(1), 2) { (a, b) if a.value == 99 -> 1, _ -> 2 }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "match guard failure source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "guard evaluation and fallthrough must not Dup the fresh field"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "failed-guard binding must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "failed-guard binding must not leak its resource"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "failed-guard binding drop destroys payload once"
    );
}

#[test]
fn test_native_match_guard_success_drops_binding_at_arm_exit() {
    // Arrange: 守卫为真时越过失败清理段，资源绑定只在臂出口释放一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { match (ProbeHandle(1), 2) { (a, b) if a.value == 1 -> 0, _ -> 1 }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "passing match guard source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "passing guard must not Dup the fresh binding"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "passing-guard binding must drop exactly once at arm exit"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "passing-guard binding must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "passing-guard binding drop destroys payload once"
    );
}

#[test]
fn test_native_match_early_return_drops_pattern_binding() {
    // Arrange: 臂内显式 return 提前退出时，已绑定的新构造资源仍执行一次 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { match (ProbeHandle(1), 2) { (a, b) -> { return } }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "early return in match arm source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "early return must not Dup the fresh binding"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "early-return arm binding must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "early-return arm binding must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "early-return binding drop destroys payload once"
    );
}

#[test]
fn test_native_match_arm_value_dups_binding_and_drops_both_owners() {
    // Arrange: Dup 契约的模式绑定作为臂值返回时复制一份，臂出口与原结果各 Drop 一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { v = match (ProbeHandle(1), 2) { (a, b) -> a }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "match arm returning bound resource must execute: {execution:?}"
    );
    assert_eq!(
        (
            DUP_CALLS.load(Ordering::SeqCst),
            DROP_CALLS.load(Ordering::SeqCst),
            LIVE_HOLDERS.load(Ordering::SeqCst),
            DESTROY_CALLS.load(Ordering::SeqCst),
        ),
        (1, 2, 0, 1),
        "arm-returned Dup binding must copy once and drop original plus returned holder"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "arm binding and returned value must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "returned arm resource must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only final returned holder destroys payload once"
    );
}

#[test]
fn test_native_match_arm_value_moves_linear_binding_once() {
    // Arrange: 无 Dup 的 Drop 契约模式绑定作为臂值返回时转移所有权，臂出口不再重复释放。
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { h = match (LinearHandle(1), 2) { (a, b) -> a }; return }
        main()
    "#;

    // Act
    assert_linear_branch_tail_move_balances(source);

    // Assert: 共享判据钉住 dups=0、drops=1、live=0、destroys=1。
}

#[test]
fn test_native_match_statement_tail_binding_not_duplicated() {
    // Arrange: 语句位置的 match 结果被丢弃，Dup 契约模式绑定的尾读不再额外复制。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        main: () -> Void = { match (ProbeHandle(1), 2) { (a, b) -> a }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded match tail binding source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "discarded match result must not copy the bound handle"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "discarded match arm binding must drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "discarded match arm binding must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only arm binding owner destroys payload once"
    );
}

#[test]
fn test_native_destructure_call_result_drops_resource_fields() {
    // Arrange: 非字面量解构 RHS 是调用结果，绑定接管返回元组中的资源字段并在作用域出口 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        make_pair = () => (LinearHandle(1), 2)
        main: () -> Void = { (a, b) = make_pair(); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "destructure call result source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "Move-only destructured field must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "destructured field from call result must drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "destructured call result field must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "destructured call result field destroys payload once"
    );
}

#[test]
fn test_native_destructure_move_tuple_var_moves_fields_out() {
    // Arrange: Move 元组变量作为解构 RHS 时字段转移到绑定，内层作用域退出即释放，源元组不再二次 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        take: () -> LinearHandle = { t = (LinearHandle(1), 2); (a, b) = t; return a }
        main: () -> Void = { h = take(); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "destructure Move tuple variable source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "moved tuple fields must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "moved field must drop exactly once through its new binding"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "moved field must be released before leaving the binding scope"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the new binding drop destroys the moved payload once"
    );
}

#[test]
fn test_native_destructure_call_result_drops_dup_field_without_copy() {
    // Arrange: 调用结果元组里的 Dup 契约资源字段由解构绑定直接接管，不额外复制，临时元组不再整值释放。
    let _counter_guard = lock_counters(1);
    let source = r#"
        ProbeHandle: Type = { value: Int, Dup(ProbeHandle), Drop(ProbeHandle), dup = probe_dup[0], drop = probe_drop[0], }
        make_pair = () => (ProbeHandle(1), 2)
        main: () -> Void = { (a, b) = make_pair(); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "destructure call result Dup field source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "fresh call-result field must transfer to the binding without Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "fresh call-result field must drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "fresh call-result field must not leak or double drop"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "only the binding owner destroys the fresh payload"
    );
}

#[test]
fn test_native_destructure_nested_block_drops_literal_fields() {
    // Arrange: 独立块内解构新元组字面量，绑定在内层块退出时释放资源字段。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { { (a, b) = (LinearHandle(1), 2) }; return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "nested block literal destructure source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "literal destructured field must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "nested literal destructure binding must drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "nested literal destructure binding must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "nested literal destructure binding destroys payload once"
    );
}

#[test]
fn test_native_destructure_nested_block_drops_move_var_fields() {
    // Arrange: 独立块内解构 Move 元组变量，绑定接管字段并在内层块退出时释放；
    // 块后的外层资源仍按自己的声明语句键记账，退出函数时也必须释放。
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        main: () -> Void = { t = (LinearHandle(1), 2); { (a, b) = t }; h = LinearHandle(3); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "nested block Move tuple destructure source must execute: {execution:?}"
    );
    assert_eq!(
        DUP_CALLS.load(Ordering::SeqCst),
        0,
        "nested Move destructured field must not Dup"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "nested Move binding and following outer binding must each drop once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "nested Move field and following outer resource must not leak"
    );
    assert_eq!(
        DESTROY_CALLS.load(Ordering::SeqCst),
        1,
        "the final drop must destroy the remaining payload owner exactly once"
    );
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

#[test]
fn test_yx_local_shared_scope_exit_calls_native_drop() {
    // Arrange: a canonical qualified annotation must keep the owner typed while lowering to the exported native Drop.
    let source = "use std.ownership\nmain: () -> Void = { shared: std.ownership.LocalShared(Int) = ownership.LocalShared.new(1); return }\nmain()\n";

    // Act
    let ir = native_ir(source, &[]);
    let execution = native_interpreter().execute_module(&native_bytecode(ir.clone()));

    // Assert
    assert_direct_calls(&ir, "std.ownership.LocalShared.drop", 1);
    assert!(
        execution.is_ok(),
        "the native shared owner must drop at scope exit: {execution:?}"
    );
}

#[test]
fn test_yx_atomic_shared_scope_exit_calls_native_drop() {
    // Arrange: AtomicShared is a distinct native nominal header and must get its own exported Drop target.
    let source = "use std.ownership\nmain: () -> Void = { shared = ownership.AtomicShared.new(7); return }\nmain()\n";

    // Act
    let ir = native_ir(source, &[]);
    let execution = native_interpreter().execute_module(&native_bytecode(ir.clone()));

    // Assert
    assert_direct_calls(&ir, "std.ownership.AtomicShared.drop", 1);
    assert!(
        execution.is_ok(),
        "the atomic shared owner must drop at scope exit: {execution:?}"
    );
}

#[test]
fn test_yx_ownership_weak_scope_exit_calls_native_drop_for_each_holder() {
    // Arrange: a downgraded ownership weak handle plus a Dup-read copy must use ownership's targets, never legacy std.weak targets.
    let source = "use std.ownership\nmain: () -> Void = { shared = ownership.LocalShared.new(7); weak = ownership.LocalShared.downgrade(shared); copy = weak; return }\nmain()\n";

    // Act
    let ir = native_ir(source, &[]);
    let execution = native_interpreter().execute_module(&native_bytecode(ir.clone()));

    // Assert
    assert_direct_calls(&ir, "std.ownership.Weak.dup", 1);
    assert_direct_calls(&ir, "std.ownership.Weak.drop", 2);
    assert_direct_calls(&ir, "std.ownership.LocalShared.drop", 1);
    assert!(
        execution.is_ok(),
        "each ownership weak holder and its strong source must drop: {execution:?}"
    );
}

#[test]
fn test_yx_atomic_shared_typed_annotation_scope_exit_calls_native_drop() {
    // Arrange: canonical qualified annotations must preserve AtomicShared ownership through lowering.
    let source = "use std.ownership\nmain: () -> Void = { shared: std.ownership.AtomicShared(Int) = ownership.AtomicShared.new(7); return }\nmain()\n";

    // Act
    let ir = native_ir(source, &[]);
    let execution = native_interpreter().execute_module(&native_bytecode(ir.clone()));

    // Assert
    assert_direct_calls(&ir, "std.ownership.AtomicShared.drop", 1);
    assert!(
        execution.is_ok(),
        "the annotated atomic owner must drop: {execution:?}"
    );
}

#[test]
fn test_yx_ownership_weak_typed_annotations_scope_exit_call_native_drop() {
    // Arrange: nested qualified Weak and LocalShared annotations must retain native Dup/Drop targets.
    let source = "use std.ownership\nmain: () -> Void = { shared = ownership.LocalShared.new(7); weak: std.ownership.Weak(std.ownership.LocalShared(Int)) = ownership.LocalShared.downgrade(shared); copy: std.ownership.Weak(std.ownership.LocalShared(Int)) = weak; return }\nmain()\n";

    // Act
    let ir = native_ir(source, &[]);
    let execution = native_interpreter().execute_module(&native_bytecode(ir.clone()));

    // Assert
    assert_direct_calls(&ir, "std.ownership.Weak.dup", 1);
    assert_direct_calls(&ir, "std.ownership.Weak.drop", 2);
    assert_direct_calls(&ir, "std.ownership.LocalShared.drop", 1);
    assert!(
        execution.is_ok(),
        "annotated weak holders and source must drop: {execution:?}"
    );
}

#[test]
fn test_yx_local_shared_dup_read_allocates_holders_and_drops_each_once() {
    // Arrange: each read of a still-live shared owner creates a new logical holder through the exported native Dup target.
    let source = "use std.ownership\nmain: () -> Void = { first = ownership.LocalShared.new(1); second = first; third = first; return }\nmain()\n";

    // Act
    let ir = native_ir(source, &[]);
    let execution = native_interpreter().execute_module(&native_bytecode(ir.clone()));

    // Assert
    assert_direct_calls(&ir, "std.ownership.LocalShared.dup", 2);
    assert_direct_calls(&ir, "std.ownership.LocalShared.drop", 3);
    assert!(
        execution.is_ok(),
        "two dup holders and the original must all drop: {execution:?}"
    );
}

#[test]
fn test_yx_discarded_local_shared_temporary_calls_native_drop() {
    // Arrange: an unbound constructor result is still a native owner; an independent named owner supplies the plan anchor.
    let source = "use std.ownership\nmain: () -> Void = { anchor = ownership.LocalShared.new(8); ownership.LocalShared.new(9); return }\nmain()\n";

    // Act
    let ir = native_ir(source, &[]);
    let execution = native_interpreter().execute_module(&native_bytecode(ir.clone()));

    // Assert
    assert_direct_calls(&ir, "std.ownership.LocalShared.drop", 2);
    assert!(
        execution.is_ok(),
        "both the anchor and discarded native owner must release their handles: {execution:?}"
    );
}

#[test]
fn test_yx_weak_upgrade_option_scope_exit_releases_strong_handle() {
    // Arrange: Weak.upgrade 的 Some 载荷持有一份 native strong handle，Option 的作用域出口必须递归释放它。
    let source = "use std.ownership\nmain: () -> Void = { shared = ownership.LocalShared.new(7); weak = ownership.LocalShared.downgrade(shared); upgraded = ownership.Weak.upgrade(weak); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "Weak.upgrade Option holder must drop cleanly: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "Option(Some(Shared)) scope exit must release the upgraded strong handle"
    );
}

#[test]
fn test_yx_weak_upgrade_option_none_scope_exit_skips_payload_drop() {
    // Arrange: 掌控 strong 的局部在返回时结算，令 upgrade 返回 None；Option(None) 出口不得对 Void 调强句柄 Drop。
    let source = "use std.ownership\nmake_weak: () -> ownership.Weak(ownership.LocalShared(Int)) = { shared = ownership.LocalShared.new(7); return ownership.LocalShared.downgrade(shared) }\nmain: () -> Void = { weak = make_weak(); upgraded = ownership.Weak.upgrade(weak); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "Option(None) scope exit must not invoke the payload Drop: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "None carries no strong handle and must leave the local handle store unchanged"
    );
}

#[test]
fn test_yx_discarded_weak_upgrade_option_releases_strong_handle() {
    // Arrange: 未绑定的 Weak.upgrade 结果同样是 owning Option，丢弃路径必须释放 Some 的强句柄。
    let source = "use std.ownership\nmain: () -> Void = { shared = ownership.LocalShared.new(7); weak = ownership.LocalShared.downgrade(shared); ownership.Weak.upgrade(weak); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "discarded Weak.upgrade Option must drop cleanly: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "discarded Option(Some(Shared)) must release the upgraded strong handle"
    );
}

#[test]
fn test_yx_option_alias_none_declaration_initializes_owning_flag() {
    // Arrange: alias payload makes the declared type differ syntactically from the proven Option(LocalShared(Int)).
    let source = "use std.option\nuse std.ownership\nOwned: Type = ownership.LocalShared(Int)\nmain: () -> Void = { holder = Option(Owned).none(); return }\nmain()\n";

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "Option(Owned).none() declaration must initialize its owning flag: {execution:?}"
    );
}

#[test]
fn test_yx_option_alias_some_scope_exit_releases_strong_handle() {
    // Arrange: the alias payload holds one duplicated strong handle that must be released with the Option container.
    let source = "use std.option\nuse std.ownership\nOwned: Type = ownership.LocalShared(Int)\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = Option(Owned).some(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "Option(Owned).some(shared) must drop cleanly: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "Option(Owned).some must release the payload strong handle at scope exit"
    );
}

#[test]
fn test_yx_option_alias_function_return_initializes_owning_flag() {
    // Arrange: a user function returning Option(Owned) gives the caller an owned binding with a typed Drop plan.
    let source = "use std.option\nuse std.ownership\nOwned: Type = ownership.LocalShared(Int)\nmake: () -> Option(Owned) = () => Option(Owned).none()\nmain: () -> Void = { holder = make(); return }\nmain()\n";

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "function-returned Option(Owned) binding must initialize its owning flag: {execution:?}"
    );
}

#[test]
fn test_yx_user_option_reversed_variant_names_skip_empty_drop() {
    // Arrange: user-defined Option declares empty first (tag 0) and full second (tag 1); an empty value has no payload to drop.
    let source = "use std.ownership\nOwned: Type = ownership.LocalShared(Int)\nOption: (T: Type) -> Type = { empty: () -> Option(T), full: (T) -> Option(T) }\nmain: () -> Void = { held = Option(Owned).empty(); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "empty user Option variant must not drop a Void payload: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "empty user Option variant must leave the handle store unchanged"
    );
}

#[test]
fn test_yx_user_option_reversed_variant_names_release_full_payload() {
    // Arrange: user-defined Option declares full at tag 1; its strong payload must be released exactly once.
    let source = "use std.ownership\nOwned: Type = ownership.LocalShared(Int)\nOption: (T: Type) -> Type = { empty: () -> Option(T), full: (T) -> Option(T) }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); held = Option(Owned).full(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "full user Option variant must release its payload: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "full user Option variant must release the payload strong handle exactly once"
    );
}

#[test]
fn test_yx_non_generic_sum_variant_alias_payload_releases_strong_handle() {
    // Arrange: 非泛型和类型的变体载荷模板引用类型别名 Owned；Some 载荷的强句柄必须随作用域出口释放。
    let source = "use std.ownership\nOwned: Type = ownership.LocalShared(Int)\nTicket: Type = { owned: (Owned) -> Ticket }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = Ticket.owned(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "non-generic sum variant alias payload must drop cleanly: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "Ticket.owned(shared) scope exit must release the payload strong handle"
    );
}

#[test]
fn test_yx_fixed_generic_sum_variant_alias_payload_releases_strong_handle() {
    // Arrange: 固定泛型模板 Fixed(T) 的变体载荷模板直接引用别名 Owned（非 T 实参替身）。
    let source = "use std.ownership\nOwned: Type = ownership.LocalShared(Int)\nFixed: (T: Type) -> Type = { owned: (Owned) -> Fixed(T) }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = Fixed(Int).owned(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "fixed generic template alias payload must drop cleanly: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "Fixed(Int).owned(shared) scope exit must release the payload strong handle"
    );
}

#[test]
fn test_yx_multi_payload_sum_variant_alias_releases_strong_handles() {
    // Arrange: 多载荷变体的两个 Owned 字段都必须按聚合 Drop 递归释放。
    let source = "use std.ownership\nOwned: Type = ownership.LocalShared(Int)\nPair: Type = { both: (Owned, Owned) -> Pair }\nmain: () -> Void = { first = ownership.LocalShared.new(1); second = ownership.LocalShared.new(2); holder = Pair.both(first, second); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "multi-payload sum variant alias fields must drop cleanly: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "Pair.both(first, second) scope exit must release both payload strong handles"
    );
}

#[test]
fn test_yx_generic_identity_return_local_shared_releases_once() {
    // Arrange: 泛型恒等函数把 LocalShared 按值传入再原样返回；所有权转移必须只释放一次。
    let source = "use std.ownership\nid: (T: Type) -> (x: T) -> T = x\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = id(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic identity LocalShared call must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic identity returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_nested_generic_identity_return_local_shared_releases_once() {
    // Arrange: 连续两次泛型恒等调用不能把同一个强句柄重复 Drop。
    let source = "use std.ownership\nid: (T: Type) -> (x: T) -> T = x\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = id(id(shared)); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "nested generic identity LocalShared call must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "nested generic identity returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_identity_return_atomic_shared_drops_without_release_error() {
    // Arrange: AtomicShared 走同一泛型路径，句柄释放错误会直接让执行失败。
    let source = "use std.ownership\nid: (T: Type) -> (x: T) -> T = x\nmain: () -> Void = { shared = ownership.AtomicShared.new(7); holder = id(shared); return }\nmain()\n";

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic identity returning AtomicShared must drop its handle cleanly: {execution:?}"
    );
}

#[test]
fn test_yx_generic_identity_return_weak_releases_once() {
    // Arrange: Weak 也有 native Dup/Drop 契约，泛型恒等返回后不得重复释放。
    let source = "use std.ownership\nid: (T: Type) -> (x: T) -> T = x\nmain: () -> Void = { shared = ownership.LocalShared.new(7); weak = ownership.LocalShared.downgrade(shared); copy = id(weak); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic identity returning Weak must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic identity returning Weak must release weak/strong handles exactly once"
    );
}

#[test]
fn test_yx_generic_identity_return_int_positive_control() {
    // Arrange: 无 Drop 契约的普通值经过同一泛型恒等函数必须正常通过。
    let source = "use std.ownership\nid: (T: Type) -> (x: T) -> T = x\nmain: () -> Void = { value = id(7); return }\nmain()\n";

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic identity returning Int must stay a positive control: {execution:?}"
    );
}

#[test]
fn test_yx_generic_wrap_block_return_local_shared_releases_once() {
    // Arrange: 块体泛型函数原样返回形参 x（wrap(x)=x），所有权只能释放一次。
    let source = "use std.ownership\nwrap: (T: Type) -> (x: T) -> T = (x) => { return x }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = wrap(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic wrap block return must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic wrap returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_first_two_params_local_shared_releases_once() {
    // Arrange: 两形参泛型函数返回第一个形参；未返回的第二个实参临时值仍必须释放。
    let source = "use std.ownership\npick: (T: Type) -> (a: T, b: T) -> T = (a, b) => a\nmain: () -> Void = { first = ownership.LocalShared.new(1); second = ownership.LocalShared.new(2); holder = pick(first, second); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic pick(first, second) must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "pick(first, second) must release both returned and non-returned holders exactly once"
    );
}

#[test]
fn test_yx_generic_second_two_params_local_shared_releases_once() {
    // Arrange: 返回第二个形参时同样只补偿被返回实参；未返回的第一个仍按值释放。
    let source = "use std.ownership\nsecond_of: (T: Type) -> (a: T, b: T) -> T = (a, b) => b\nmain: () -> Void = { first = ownership.LocalShared.new(1); second = ownership.LocalShared.new(2); holder = second_of(first, second); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic second_of(first, second) must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "second_of(first, second) must release both returned and non-returned holders exactly once"
    );
}

#[test]
fn test_yx_generic_consume_void_still_releases_argument_local_shared() {
    // Arrange: 返回 Void 的泛型 consume 不做恒等补偿；实参临时值仍按值释放且源值作用域释放。
    let source = "use std.ownership\nconsume: (T: Type) -> (x: T) -> Void = (x) => { return }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); consume(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic consume returning Void must keep releasing its argument: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic consume must release the argument temporary and source strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_alias_local_return_local_shared_releases_once() {
    // Arrange: 泛型函数先把形参赋给具名局部别名 y，再原样 return y；所有权只能释放一次。
    let source = "use std.ownership\nvia_alias: (T: Type) -> (x: T) -> T = (x) => { y = x; return y }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = via_alias(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic named-local alias return must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic alias returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_alias_second_param_local_shared_releases_once() {
    // Arrange: 两形参泛型函数经具名局部别名返回第二个形参；未返回的第一个实参仍须释放。
    let source = "use std.ownership\nalias_second: (T: Type) -> (a: T, b: T) -> T = (a, b) => { keep = b; return keep }\nmain: () -> Void = { first = ownership.LocalShared.new(1); second = ownership.LocalShared.new(2); holder = alias_second(first, second); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic named-local alias returning second param must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "alias_second must release both returned and non-returned holders exactly once"
    );
}

#[test]
fn test_yx_generic_indirect_function_value_return_local_shared_releases_once() {
    // Arrange: 泛型恒等函数先绑定到本地函数值 g，再通过 g(shared) 间接调用；只能释放一次。
    let source = "use std.ownership\nid: (T: Type) -> (x: T) -> T = x\nmain: () -> Void = { g = id; shared = ownership.LocalShared.new(7); holder = g(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic function value indirect call must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic function value returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_match_multi_return_same_param_local_shared_releases_once() {
    // Arrange: match 的两个可达返回块都原样返回同一形参 x；多 Ret/多块不得让补偿放弃。
    let source = "use std.ownership\npick: (T: Type) -> (x: T) -> T = (x) => { match true { true -> { return x }, false -> { return x } } }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = pick(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic match with all returns from the same param must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic match returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_consume_void_t_move_linear_handle_releases_once() {
    // Arrange: 泛型 consume 的 T 实例化为只 Drop 不 Dup 的 Move 类型 LinearHandle。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        consume: (T: Type) -> (x: T) -> Void = (x) => { return }
        main: () -> Void = { resource = LinearHandle(1); consume(resource); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic consume of a Move LinearHandle must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "Move LinearHandle consumed by a generic Void function must execute exactly one user Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "Move LinearHandle consumed by a generic Void function must not leak"
    );
}

#[test]
fn test_yx_generic_discard_returns_int_t_move_linear_handle_releases_once() {
    // Arrange: 泛型 discard 不返回形参、只返回 Int；T 为 Move LinearHandle，形参必须被消费释放。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        discard: (T: Type) -> (x: T) -> Int = (x) => { return 1 }
        main: () -> Void = { resource = LinearHandle(1); result = discard(resource); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic discard of a Move LinearHandle must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "Move LinearHandle consumed by a generic non-returning-param function must execute exactly one user Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "Move LinearHandle consumed by a generic non-returning-param function must not leak"
    );
}

#[test]
fn test_yx_generic_consume_t_move_linear_handle_temporary_releases_once() {
    // Arrange: 直接作为临时实参的 LinearHandle 经过返回 Void 的泛型 consume。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        consume: (T: Type) -> (x: T) -> Void = (x) => { return }
        main: () -> Void = { consume(LinearHandle(1)); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic consume of a temporary LinearHandle must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "temporary Move LinearHandle argument of generic consume must execute exactly one user Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "temporary Move LinearHandle argument of generic consume must not leak"
    );
}

#[test]
fn test_yx_generic_nested_consume_t_move_linear_handle_releases_once() {
    // Arrange: 外层泛型把形参原样传给内层泛型 consume；最终 T=LinearHandle 为 Move 类型。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        consume: (T: Type) -> (x: T) -> Void = (x) => { return }
        nested_consume: (T: Type) -> (x: T) -> Void = (x) => { consume(x); return }
        main: () -> Void = { resource = LinearHandle(1); nested_consume(resource); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "nested generic consume of a Move LinearHandle must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "nested generic consume must execute exactly one user Drop for a Move LinearHandle"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "nested generic consume must not leak a Move LinearHandle"
    );
}

#[test]
fn test_yx_generic_consume_void_atomic_shared_releases_once() {
    // Arrange: AtomicShared 具 Dup+Drop；返回 Void 的泛型 consume 不得泄漏或重复释放。
    let source = "use std.ownership\nconsume: (T: Type) -> (x: T) -> Void = (x) => { return }\nmain: () -> Void = { shared = ownership.AtomicShared.new(7); consume(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic consume of AtomicShared must not error: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic consume of AtomicShared must release its handle exactly once"
    );
}

#[test]
fn test_yx_generic_consume_void_weak_releases_once() {
    // Arrange: Weak 具 Dup+Drop；返回 Void 的泛型 consume 不得泄漏或重复释放。
    let source = "use std.ownership\nconsume: (T: Type) -> (x: T) -> Void = (x) => { return }\nmain: () -> Void = { shared = ownership.LocalShared.new(7); weak = ownership.LocalShared.downgrade(shared); consume(weak); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic consume of Weak must not error: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic consume of Weak must release its handle exactly once"
    );
}

#[test]
fn test_yx_generic_identity_return_t_move_linear_handle_releases_once() {
    // Arrange: 泛型恒等函数返回形参；T=LinearHandle 为 Move+Drop，返回值仍归 holder 持有。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        id: (T: Type) -> (x: T) -> T = x
        main: () -> Void = { resource = LinearHandle(1); holder = id(resource); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic identity of a Move LinearHandle must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "generic identity must not cancel the returned Move holder's Drop (exactly one Drop)"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "generic identity must release the returned Move LinearHandle exactly once"
    );
}

fn native_multifile_bytecode(
    files: &[(&str, &str)],
    entry: &str,
) -> BytecodeModule {
    let dir = tempfile::tempdir().expect("cross-module test tempdir");
    std::fs::write(
        dir.path().join("yaoxiang.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\n",
    )
    .expect("write cross-module manifest");
    for (name, content) in files {
        std::fs::write(dir.path().join(name), content).expect("write cross-module source");
    }
    let (ir, _warnings) = crate::frontend::module::orchestrator::compile_project(
        &dir.path().join(entry),
        crate::frontend::CompileConfig::default(),
    )
    .expect("cross-module project must compile");
    native_bytecode(ir)
}

#[test]
fn test_yx_crossmodule_generic_consume_void_t_move_linear_handle_drops_once() {
    // Arrange：库模块定义 Drop-only/Move 的 LinearHandle 与泛型 consume，入口模块跨模块调用。
    let _counter_guard = lock_counters(0);
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
consume: (T: Type) -> (x: T) -> Void = (x) => { return }
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, consume, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    consume(resource)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module generic consume must drop its Move LinearHandle exactly once")
}
"#;
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module generic consume must execute without leaking: {execution:?}"
    );
}

#[test]
fn test_yx_crossmodule_generic_discard_returns_int_t_move_linear_handle_drops_once() {
    // Arrange：库模块的泛型 discard 不返回形参、只返回 Int；T=LinearHandle 为 Move+Drop。
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
discard: (T: Type) -> (x: T) -> Int = (x) => { return 1 }
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, discard, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    result = discard(resource)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module generic discard must drop its Move LinearHandle exactly once")
}
"#;
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module generic discard(Int) must release the consumed Move LinearHandle: {execution:?}"
    );
}

#[test]
fn test_yx_crossmodule_nested_generic_consume_t_move_linear_handle_drops_once() {
    // Arrange：库模块 nested_consume<T> 把形参传给同库的泛型 consume<T>；T=LinearHandle 为 Move+Drop。
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
consume: (T: Type) -> (x: T) -> Void = (x) => { return }
nested_consume: (T: Type) -> (x: T) -> Void = (x) => { consume(x); return }
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, nested_consume, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    nested_consume(resource)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module nested generic consume must drop its Move LinearHandle exactly once")
}
"#;
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module nested generic consume must release the Move LinearHandle exactly once: {execution:?}"
    );
}

#[test]
fn test_yx_crossmodule_generic_identity_return_t_move_linear_handle_not_over_dropped() {
    // Arrange：跨模块泛型 identity 返回形参 T=LinearHandle；返回值由 holder 拥有并只 Drop 一次。
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
id: (T: Type) -> (x: T) -> T = x
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, id, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    holder = id(resource)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module generic identity must keep exactly one Drop for the returned Move holder")
}
"#;
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module generic identity must not over-drop a returned Move LinearHandle: {execution:?}"
    );
}

#[test]
fn test_yx_generic_tuple_wrap_local_shared_releases_once() {
    // Arrange：泛型 wrap 把形参 x 放进返回元组的第 0 槽；LocalShared 参数是 Dup 类型。
    let source = "use std.ownership\nwrap: (T: Type) -> (x: T) -> (T, Int) = (x) => (x, 1)\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = wrap(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic tuple wrapper returning LocalShared must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic tuple wrapper returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_tuple_wrap_t_move_linear_handle_releases_once() {
    // Arrange：泛型 wrap 返回 (T, Int)；T 实例化为 Move+Drop 的 LinearHandle。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        wrap: (T: Type) -> (x: T) -> (T, Int) = (x) => (x, 1)
        main: () -> Void = { resource = LinearHandle(1); holder = wrap(resource); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic tuple wrapper returning Move LinearHandle must execute: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "generic tuple wrapper returning Move LinearHandle must execute exactly one Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "generic tuple wrapper returning Move LinearHandle must not leak"
    );
}

#[test]
fn test_yx_generic_record_wrap_local_shared_releases_once() {
    // Arrange：泛型函数把形参装入单字段记录 Box(T) 并返回；LocalShared 为 Dup 类型。
    let source = "use std.ownership\nBox: (T: Type) -> Type = { value: T }\nwrap_box: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = wrap_box(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic record wrapper returning LocalShared must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic record wrapper returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_generic_enum_wrap_local_shared_releases_once() {
    // Arrange：泛型函数把形参装入单参构造的枚举变体 WrapEnum(T).only 并返回。
    let source = "use std.ownership\nWrapEnum: (T: Type) -> Type = { only: (T) -> WrapEnum(T) }\nwrap_enum: (T: Type) -> (x: T) -> WrapEnum(T) = (x) => WrapEnum(T).only(x)\nmain: () -> Void = { shared = ownership.LocalShared.new(7); holder = wrap_enum(shared); return }\nmain()\n";
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic enum wrapper returning LocalShared must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "generic enum wrapper returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_crossmodule_generic_tuple_wrap_local_shared_releases_once() {
    // Arrange：库模块的泛型 wrap 把形参放进返回元组第 0 槽；入口模块以 LocalShared（Dup）调用。
    let lib = r#"
wrap: (T: Type) -> (x: T) -> (T, Int) = (x) => (x, 1)
"#;
    let main = r#"
use std.ownership
use lib.{wrap}

run_case: () -> Void = () => {
    shared = ownership.LocalShared.new(7)
    holder = wrap(shared)
    return
}
main = () => { run_case() }
"#;
    let before = crate::backends::common::ownership::local_handle_counts();

    // Act
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module generic tuple wrapper returning LocalShared must not double-release: {execution:?}"
    );
    assert_eq!(
        crate::backends::common::ownership::local_handle_counts(),
        before,
        "cross-module generic tuple wrapper returning LocalShared must release the strong handle exactly once"
    );
}

#[test]
fn test_yx_crossmodule_generic_tuple_wrap_t_move_linear_handle_drops_once() {
    // Arrange：库模块的泛型 wrap 返回 (T, Int)，入口模块传 Move+Drop 的 LinearHandle；YX 计数器观测 Drop。
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
wrap: (T: Type) -> (x: T) -> (T, Int) = (x) => (x, 1)
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, wrap, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    holder = wrap(resource)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module generic tuple wrapper must drop its Move LinearHandle exactly once")
}
"#;

    // Act
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module generic tuple wrapper returning Move LinearHandle must execute without double drop or leak: {execution:?}"
    );
}

#[test]
fn test_yx_move_param_ticket_drop_at_callee_exit() {
    // Arrange：Ticket 含 String 字段和用户 Drop 探针；take 按值 Move 接收形参，须在 callee 出口 Drop。
    let _counter_guard = lock_counters(2);
    let source = r#"
        Ticket: Type = { label: String, Drop(Ticket), drop = probe_drop[0], }
        take: (t: Ticket) -> Void = (t) => { }
        main: () -> Void = {
            other = Ticket("keep")
            take(Ticket("send"))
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
        "by-value Move Ticket parameter must execute with callee-exit Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "both the unmoved local Ticket and the by-value Move parameter must run user Drop"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "by-value Move Ticket parameter must not leak when take returns"
    );
}

#[test]
fn test_yx_block_body_move_param_ticket_drops_before_callee_return() {
    // Arrange：块体 take 的按值 Move 形参 Ticket 必须在 callee 出口前执行一次用户 Drop；在 caller 离开作用域前观测 YX 计数。
    let source = r#"
        use std.assert
        mut drop_count: Int = 0
        Ticket: Type = { label: String, Drop(Ticket) }
        Ticket.drop: (self: Ticket) -> Void = (self) => {
            drop_count = drop_count + 1
            return
        }
        drop_count_value: () -> Int = () => drop_count
        take: (t: Ticket) -> Void = { label = t.label }
        run_case: () -> Void = () => {
            ticket = Ticket("send")
            take(ticket)
            assert.assert(drop_count_value() == 1, "block-bodied take must Drop its by-value Move Ticket before returning")
            return
        }
        main = () => {
            run_case()
            assert.assert(drop_count_value() == 1, "caller must not Drop the by-value Move Ticket a second time")
            return
        }
        main()
    "#;

    // Act
    let module = native_module(source, &[]);
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "block-bodied take must execute its parameter Drop at callee exit: {execution:?}"
    );
}

#[test]
fn test_yx_crossmodule_generic_consume_aggregate_field_linear_handle_drops_once() {
    // Arrange：lib 本地 Payload 含 String + LinearHandle 字段（无显式 Drop，需聚合 helper）；入口用泛型 consume 消费。
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
Payload: Type = { label: String, handle: LinearHandle }
consume: (T: Type) -> (x: T) -> Void = (x) => { return }
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, Payload, consume, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    payload = Payload("tag", resource)
    consume(payload)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module aggregate consume must drop its LinearHandle field exactly once")
}
"#;

    // Act
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module aggregate consume must not leak or double drop: {execution:?}"
    );
}

#[test]
fn test_yx_crossmodule_generic_discard_aggregate_field_linear_handle_drops_once() {
    // Arrange：lib 本地 Payload 含 String + LinearHandle；入口用泛型 discard(返回 Int) 消费聚合值。
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
Payload: Type = { label: String, handle: LinearHandle }
discard: (T: Type) -> (x: T) -> Int = (x) => { return 1 }
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, Payload, discard, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    payload = Payload("tag", resource)
    result = discard(payload)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module aggregate discard must drop its LinearHandle field exactly once")
}
"#;

    // Act
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module aggregate discard must not leak or double drop: {execution:?}"
    );
}

#[test]
fn test_yx_crossmodule_generic_consume_nested_aggregate_linear_handle_drops_once() {
    // Arrange：Outer 嵌套 Payload，Payload 再含 LinearHandle；linked 泛型 consume 需递归聚合 Drop。
    let lib = r#"
mut drop_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
Payload: Type = { label: String, handle: LinearHandle }
Outer: Type = { payload: Payload, count: Int }
consume: (T: Type) -> (x: T) -> Void = (x) => { return }
drop_count_value: () -> Int = () => drop_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, Payload, Outer, consume, drop_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    outer = Outer(Payload("tag", resource), 1)
    consume(outer)
    return
}
main = () => {
    run_case()
    assert.assert(drop_count_value() == 1, "cross-module nested aggregate consume must drop its LinearHandle once")
}
"#;

    // Act
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module nested aggregate consume must not leak or double drop: {execution:?}"
    );
}

#[test]
fn test_yx_crossmodule_generic_consume_explicit_drop_aggregate_drops_field_once() {
    // Arrange：Explicit 同时有用户 Drop 钩子与 LinearHandle 字段；linked consume 需生成带显式钩子的聚合 helper，先钩子后字段。
    let lib = r#"
mut drop_count: Int = 0
mut hook_count: Int = 0
LinearHandle: Type = { value: Int, Drop(LinearHandle) }
LinearHandle.drop: (self: LinearHandle) -> Void = (self) => {
    drop_count = drop_count + 1
    return
}
Explicit: Type = { label: String, handle: LinearHandle, Drop(Explicit) }
Explicit.drop: (self: Explicit) -> Void = (self) => {
    hook_count = hook_count + 1
    return
}
consume: (T: Type) -> (x: T) -> Void = (x) => { return }
drop_count_value: () -> Int = () => drop_count
hook_count_value: () -> Int = () => hook_count
"#;
    let main = r#"
use std.assert
use lib
use lib.{LinearHandle, Explicit, consume, drop_count_value, hook_count_value}

run_case: () -> Void = () => {
    resource = LinearHandle(1)
    wrapper = Explicit("tag", resource)
    consume(wrapper)
    return
}
main = () => {
    run_case()
    assert.assert(hook_count_value() == 1, "explicit Drop aggregate must run its user hook exactly once")
    assert.assert(drop_count_value() == 1, "explicit Drop aggregate must also drop its LinearHandle field exactly once")
}
"#;

    // Act
    let module = native_multifile_bytecode(&[("lib.yx", lib), ("main.yx", main)], "main.yx");
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "cross-module explicit-Drop aggregate consume must not leak or double drop: {execution:?}"
    );
}

#[test]
fn test_yx_record_local_field_linear_handle_drops_once() {
    // Arrange：无显式 Drop 的简单 record 含一个 LinearHandle 字段，具名局部离开作用域须递归释放字段。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        BoxLocal: Type = { handle: LinearHandle }
        main: () -> Void = { box = BoxLocal(LinearHandle(1)); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "record holder must execute its field Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "record holder must run its LinearHandle field Drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "record holder must release its LinearHandle field at scope exit"
    );
}

#[test]
fn test_yx_record_temporary_field_linear_handle_drops_once() {
    // Arrange：临时构造的 record 值同样须递归释放字段（临时 Drop R4 路径）。
    let _counter_guard = lock_counters(2);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        BoxLocal: Type = { handle: LinearHandle }
        main: () -> Void = { anchor = LinearHandle(2); BoxLocal(LinearHandle(1)); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "temporary record argument must execute its field Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        2,
        "temporary record and anchor must each drop their LinearHandle field exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "temporary record must not leak its LinearHandle field"
    );
}

#[test]
fn test_yx_generic_record_holder_t_move_linear_handle_releases_once() {
    // Arrange：直接持有泛型记录 Box(T) 的具名局部，T=LinearHandle 为 Move+Drop；holder 聚合 Drop 须递归字段。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Box: (T: Type) -> Type = { value: T }
        main: () -> Void = { holder = Box(LinearHandle(1)); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic record holder must execute its field Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "generic record holder must run its LinearHandle field Drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "generic record holder must release its LinearHandle field"
    );
}

#[test]
fn test_yx_generic_record_wrap_t_move_linear_handle_releases_once() {
    // Arrange：泛型 wrap 通过构造器 Box(T)(x) 返回记录；T=LinearHandle，holder 应承接一次字段 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Box: (T: Type) -> Type = { value: T }
        wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)
        main: () -> Void = { resource = LinearHandle(1); holder = wrap(resource); return }
        main()
    "#;
    let module = native_module(source, DUP_DROP_SIGNATURES);

    // Act
    let execution = native_interpreter().execute_module(&module);

    // Assert
    assert!(
        execution.is_ok(),
        "generic record wrapper must execute its field Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "generic record wrapper must run its LinearHandle field Drop exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "generic record wrapper must release its LinearHandle field"
    );
}

#[test]
fn test_yx_generic_record_field_projection_local_box_t_move_linear_handle_releases_once() {
    // Arrange：按值消费 Box(LinearHandle) 后字段投影返回 T；返回值成为唯一持有者，应恰 Drop 一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Box: (T: Type) -> Type = { value: T }
        wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)
        unwrap: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.value }
        main: () -> Void = {
            resource = LinearHandle(1)
            box = wrap(resource)
            extracted = unwrap(box)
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
        "generic field projection from a local Box must execute without double drop or leak: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "field projected from a consumed Box must Drop its LinearHandle exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "field projected from a consumed Box must not leak"
    );
}

#[test]
fn test_yx_generic_record_field_projection_temporary_box_t_move_linear_handle_releases_once() {
    // Arrange：临时 Box(LinearHandle) 直接传给 generic unwrap，返回字段 T 后应恰 Drop 一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Box: (T: Type) -> Type = { value: T }
        wrap: (T: Type) -> (x: T) -> Box(T) = (x) => Box(T)(x)
        unwrap: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.value }
        main: () -> Void = {
            extracted = unwrap(wrap(LinearHandle(1)))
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
        "generic field projection from a temporary Box must execute without double drop or leak: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "field projected from a temporary consumed Box must Drop its LinearHandle exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "field projected from a temporary consumed Box must not leak"
    );
}

#[test]
fn test_yx_generic_record_projection_local_multi_field_t_move_linear_handle_releases_once() {
    // Arrange：Box<T>{x:Int,v:T} 的 local 记录按值消费后投影 v；唯一 Drop 字段应释放一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Box: (T: Type) -> Type = { x: Int, v: T }
        wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(0, v)
        unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }
        main: () -> Void = {
            resource = LinearHandle(1)
            box = wrap(resource)
            extracted = unwrap_v(box)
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
        "multi-field generic projection from local Box must execute without leak or double drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "multi-field local projection must Drop its LinearHandle field exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "multi-field local projection must not leak its LinearHandle field"
    );
}

#[test]
fn test_yx_generic_record_projection_temporary_multi_field_t_move_linear_handle_releases_once() {
    // Arrange：临时 wrap(LinearHandle)→Box<T>{x:Int,v:T}→unwrap_v 返回 v；临时 Box 整值不得再 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Box: (T: Type) -> Type = { x: Int, v: T }
        wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(0, v)
        unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }
        main: () -> Void = {
            extracted = unwrap_v(wrap(LinearHandle(2)))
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
        "multi-field generic projection from temporary Box must execute without leak or double drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "multi-field temporary projection must Drop its LinearHandle field exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "multi-field temporary projection must not leak its LinearHandle field"
    );
}

#[test]
fn test_yx_generic_record_projection_local_resource_siblings_drops_once() {
    // Arrange：Box<T>{prefix:String,marker:Prefix,v:T} 的 local 投影返回 v；String/Prefix 只为清理同侪各一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        use std.assert
        mut sibling_drops: Int = 0
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Prefix: Type = { value: Int, Drop(Prefix) }
        Prefix.drop: (self: Prefix) -> Void = (self) => {
            sibling_drops = sibling_drops + 1
            return
        }
        sibling_drops_value: () -> Int = () => sibling_drops
        Box: (T: Type) -> Type = { prefix: String, marker: Prefix, v: T }
        wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box("prefix", Prefix(0), v)
        unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }
        main: () -> Void = {
            resource = LinearHandle(1)
            box = wrap(resource)
            extracted = unwrap_v(box)
            assert.assert(sibling_drops_value() == 1, "local projection must Drop its resource sibling exactly once")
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
        "local resource-sibling projection must execute without leak, double drop or missing sibling Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "local resource-sibling projection must Drop its LinearHandle value exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "local resource-sibling projection must not leak its LinearHandle value"
    );
}

#[test]
fn test_yx_generic_record_projection_temporary_resource_siblings_drops_once() {
    // Arrange：临时 wrap(LinearHandle)→resource-sibling box→unwrap_v；返回 v 与其它资源同侪各一次，整 Box 不再 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        use std.assert
        mut sibling_drops: Int = 0
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Prefix: Type = { value: Int, Drop(Prefix) }
        Prefix.drop: (self: Prefix) -> Void = (self) => {
            sibling_drops = sibling_drops + 1
            return
        }
        sibling_drops_value: () -> Int = () => sibling_drops
        Box: (T: Type) -> Type = { prefix: String, marker: Prefix, v: T }
        wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box("prefix", Prefix(0), v)
        unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }
        main: () -> Void = {
            extracted = unwrap_v(wrap(LinearHandle(2)))
            assert.assert(sibling_drops_value() == 1, "temporary projection must Drop its resource sibling exactly once")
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
        "temporary resource-sibling projection must execute without leak, double drop or missing sibling Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "temporary resource-sibling projection must Drop its LinearHandle value exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "temporary resource-sibling projection must not leak its LinearHandle value"
    );
}

#[test]
fn test_yx_generic_record_projection_local_complex_custom_drop_sibling_drops_once() {
    // Arrange：Prefix{value:Int,label:String} 自带显式 Drop；Box<T>{prefix:Prefix,v:T} 的 local 投影须释放整个 sibling 一次。
    let _counter_guard = lock_counters(1);
    let source = r#"
        use std.assert
        mut prefix_drops: Int = 0
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Prefix: Type = { value: Int, label: String, Drop(Prefix) }
        Prefix.drop: (self: Prefix) -> Void = (self) => {
            prefix_drops = prefix_drops + 1
            return
        }
        prefix_drops_value: () -> Int = () => prefix_drops
        Box: (T: Type) -> Type = { prefix: Prefix, v: T }
        wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(Prefix(0, "label"), v)
        unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }
        main: () -> Void = {
            resource = LinearHandle(1)
            box = wrap(resource)
            extracted = unwrap_v(box)
            assert.assert(prefix_drops_value() == 1, "local projection must Drop its complex Prefix sibling exactly once")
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
        "local complex custom-Drop sibling projection must execute without leak, double drop or missing sibling Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "local complex custom-Drop sibling projection must Drop its LinearHandle value exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "local complex custom-Drop sibling projection must not leak its LinearHandle value"
    );
}

#[test]
fn test_yx_generic_record_projection_temporary_complex_custom_drop_sibling_drops_once() {
    // Arrange：临时 wrap(LinearHandle)→Box<T>{prefix:Prefix,v:T}→unwrap_v；Prefix helper 与返回 v 各一次，不得整 Box 再 Drop。
    let _counter_guard = lock_counters(1);
    let source = r#"
        use std.assert
        mut prefix_drops: Int = 0
        LinearHandle: Type = { value: Int, Drop(LinearHandle), drop = probe_drop[0], }
        Prefix: Type = { value: Int, label: String, Drop(Prefix) }
        Prefix.drop: (self: Prefix) -> Void = (self) => {
            prefix_drops = prefix_drops + 1
            return
        }
        prefix_drops_value: () -> Int = () => prefix_drops
        Box: (T: Type) -> Type = { prefix: Prefix, v: T }
        wrap: (T: Type) -> (v: T) -> Box(T) = (v) => Box(Prefix(0, "label"), v)
        unwrap_v: (T: Type) -> (b: Box(T)) -> T = (b) => { return b.v }
        main: () -> Void = {
            extracted = unwrap_v(wrap(LinearHandle(2)))
            assert.assert(prefix_drops_value() == 1, "temporary projection must Drop its complex Prefix sibling exactly once")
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
        "temporary complex custom-Drop sibling projection must execute without leak, double drop or missing sibling Drop: {execution:?}"
    );
    assert_eq!(
        DROP_CALLS.load(Ordering::SeqCst),
        1,
        "temporary complex custom-Drop sibling projection must Drop its LinearHandle value exactly once"
    );
    assert_eq!(
        LIVE_HOLDERS.load(Ordering::SeqCst),
        0,
        "temporary complex custom-Drop sibling projection must not leak its LinearHandle value"
    );
}
