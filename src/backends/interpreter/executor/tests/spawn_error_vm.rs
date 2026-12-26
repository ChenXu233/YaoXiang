//! Standard VM 任务错误类型映射（Spawn / Scheduler / Cancelled）— RFC-011 §2.4「任务」、
//! RFC-024 §1.3/§4.2/§4.3、#640 实施计划 §7。
//!
//! 条款门：VM 调度层必须把任务创建失败保留为 typed `SpawnError`、调度等待错误保留为
//! `RuntimeError`、取消结果保留为 typed `TaskCancelReason`，不再字符串化成
//! `ExecutorError::Runtime`；任务体失败仍走 `TaskFailure`，运行时调用栈留作源码定位。

use crate::backends::common::value::{AsyncState, AsyncValue, TaskId, ValueType};
use crate::backends::common::RuntimeValue;
use crate::backends::interpreter::executor::Interpreter;
use crate::backends::runtime::engine::{
    sv, RuntimeError, TaskCancelReason, TaskFailure, TaskMeta, TaskOutcome,
};
use crate::backends::runtime::{RuntimeConfig, RuntimeMode, SpawnError};
use crate::backends::{Executor, ExecutorError, StackFrame};
use crate::frontend::core::sema::MonoType;
use crate::middle::bytecode::{BinaryOp, BytecodeFunction, BytecodeInstr, BytecodeModule, Reg};
use crate::util::diagnostic::render_runtime_error;
use std::collections::HashMap;
use std::sync::Arc;

fn standard_interpreter() -> Interpreter {
    let mut interp = Interpreter::new();
    interp.set_runtime_config(RuntimeConfig {
        mode: RuntimeMode::Standard,
        workers: 1,
    });
    interp.reset();
    interp
}

fn forged_pending(task_id: TaskId) -> RuntimeValue {
    RuntimeValue::Async(Box::new(AsyncValue {
        state: Box::new(AsyncState::Pending(task_id)),
        value_type: ValueType::Void,
    }))
}

/// `main(arg)` 把 `arg`（一个伪造 Pending 任务依赖）捕获进闭包，再执行 `Spawn`。
fn spawn_with_forged_environment_functions() -> (BytecodeFunction, BytecodeFunction) {
    let callee = BytecodeFunction {
        name: "callee".to_string(),
        params: vec![],
        return_type: MonoType::Void,
        local_count: 1,
        local_names: HashMap::new(),
        upvalue_count: 0,
        instructions: vec![BytecodeInstr::Return],
        labels: HashMap::new(),
        debug_map: HashMap::new(),
    };
    let main = BytecodeFunction {
        name: "main".to_string(),
        params: vec![],
        return_type: MonoType::Void,
        local_count: 4,
        local_names: HashMap::new(),
        upvalue_count: 0,
        instructions: vec![
            BytecodeInstr::LoadArg {
                dst: Reg(0),
                arg_idx: 0,
            },
            BytecodeInstr::MakeClosure {
                dst: Reg(1),
                func: 0,
                env: vec![Reg(0)],
            },
            BytecodeInstr::Spawn {
                dst: Reg(2),
                closures: vec![Reg(1)],
                task_deps: vec![vec![]],
                task_resources: vec![vec![]],
            },
            BytecodeInstr::Return,
        ],
        labels: HashMap::new(),
        debug_map: HashMap::new(),
    };
    (callee, main)
}

/// `main(arg)` 直接对 `arg` 做 `Add` 强制读取：未就绪 Pending 会驱动调度器等待。
fn force_pending_function() -> BytecodeFunction {
    BytecodeFunction {
        name: "main".to_string(),
        params: vec![],
        return_type: MonoType::Void,
        local_count: 2,
        local_names: HashMap::new(),
        upvalue_count: 0,
        instructions: vec![
            BytecodeInstr::BinaryOp {
                dst: Reg(1),
                lhs: Reg(0),
                rhs: Reg(0),
                op: BinaryOp::Add,
            },
            BytecodeInstr::Return,
        ],
        labels: HashMap::new(),
        debug_map: HashMap::new(),
    }
}

#[test]
fn test_standard_vm_cancelled_pending_task_returns_typed_cancelled_error() {
    // Arrange — runtime 记录显式取消的 pending 任务，VM 通过伪造 Pending 强制读取
    let mut interp = standard_interpreter();
    let main = force_pending_function();
    let cancelled_id = interp
        .rt
        .spawn(TaskMeta::default(), Box::new(|_| Ok(sv(0))))
        .expect("pending task should be accepted by standard runtime");
    interp
        .rt
        .cancel(cancelled_id)
        .expect("pending task should be cancellable before drive");
    assert!(
        matches!(
            interp.rt.outcome(cancelled_id),
            Some(TaskOutcome::Cancelled(TaskCancelReason::Explicit))
        ),
        "runtime cancel must record typed Explicit cancellation before VM force"
    );
    let forged = forged_pending(cancelled_id);

    // Act
    let error = interp
        .execute_function(&main, &[forged])
        .expect_err("forcing a cancelled pending task must fail");

    // Assert — typed Cancelled 保留 TaskCancelReason、任务 ID、旧消息与调用栈
    assert!(
        matches!(
            &error,
            ExecutorError::Cancelled {
                task_id,
                reason: TaskCancelReason::Explicit,
                message,
                stack,
            } if *task_id == cancelled_id
                && message.as_str() == "Task TaskId(0) cancelled"
                && matches!(stack, Some(frames) if frames.iter().any(|frame| frame.function_name == "main"))
        ),
        "cancelled task must carry typed Explicit reason, task ID, legacy message and stack, got {error:?}"
    );
    assert!(
        !matches!(&error, ExecutorError::Runtime(_, _)),
        "cancelled task must not regress to ExecutorError::Runtime string, got {error:?}"
    );
}

#[test]
fn test_standard_vm_dependency_failed_cancel_returns_typed_cancelled_error() {
    // Arrange — 失败任务 + 依赖它的任务；runtime 驱动后把依赖任务标成 Cancelled
    let mut interp = standard_interpreter();
    let main = force_pending_function();
    let failed_id = interp
        .rt
        .spawn(
            TaskMeta::default(),
            Box::new(|_| {
                Err(TaskFailure::from_error(ExecutorError::DivisionByZero(
                    "x / 0".to_string(),
                    None,
                )))
            }),
        )
        .expect("failing dependency should be accepted");
    let cancelled_id = interp
        .rt
        .spawn(
            TaskMeta {
                deps: vec![failed_id],
                ..TaskMeta::default()
            },
            Box::new(|_| Ok(sv(1))),
        )
        .expect("dependent task should be accepted");
    interp
        .rt
        .drive_until(Some(cancelled_id))
        .expect("driving failed dependency should terminate dependent task");
    assert!(
        matches!(
            interp.rt.outcome(cancelled_id),
            Some(TaskOutcome::Cancelled(TaskCancelReason::DependencyFailed { primary, .. }))
                if primary == failed_id
        ),
        "dependency failure must record typed DependencyFailed before VM force, got {:?}",
        interp.rt.outcome(cancelled_id)
    );
    let forged = forged_pending(cancelled_id);

    // Act
    let error = interp
        .execute_function(&main, &[forged])
        .expect_err("forcing a dependency-cancelled pending task must fail");

    // Assert — typed DependencyFailed 与旧诊断原因摘要都保留
    assert!(
        matches!(
            &error,
            ExecutorError::Cancelled {
                task_id,
                reason: TaskCancelReason::DependencyFailed { primary, others },
                message,
                stack,
            } if *task_id == cancelled_id
                && *primary == failed_id
                && others.is_empty()
                && message.as_str()
                    == "Task TaskId(1) cancelled: dependency failed; causes: TaskId(0): Division by zero: x / 0"
                && matches!(stack, Some(frames) if frames.iter().any(|frame| frame.function_name == "main"))
        ),
        "dependency-cancelled task must carry typed reason, task ID, legacy cause message and stack, got {error:?}"
    );
    assert!(
        !matches!(&error, ExecutorError::Runtime(_, _)),
        "dependency-cancelled task must not regress to ExecutorError::Runtime string, got {error:?}"
    );
}

#[test]
fn test_executor_cancelled_error_with_stack_and_render_keeps_reason_and_message_once() {
    // Arrange — None 栈的 typed Cancelled 由 with_stack 补栈；渲染沿用 E6007 原正文
    let error = ExecutorError::Cancelled {
        task_id: TaskId(1),
        reason: TaskCancelReason::DependencyFailed {
            primary: TaskId(0),
            others: vec![TaskId(2)],
        },
        message: "Task TaskId(1) cancelled: dependency failed; causes: TaskId(0): Division by zero: x / 0; TaskId(2): cancelled (explicit)".to_string(),
        stack: None,
    };
    let stack = vec![StackFrame {
        function_name: "main".to_string(),
        ip: 0,
    }];
    let mut module = BytecodeModule::new("cancelled_error_vm".to_string());
    module.functions.push(force_pending_function());

    // Act
    let with_stack = error.with_stack(stack);
    let rendered = render_runtime_error(&with_stack, &module, None);

    // Assert
    assert!(
        matches!(
            &with_stack,
            ExecutorError::Cancelled {
                task_id,
                reason: TaskCancelReason::DependencyFailed { primary, others },
                message,
                stack: Some(frames),
            } if *task_id == TaskId(1)
                && *primary == TaskId(0)
                && others.len() == 1
                && others[0] == TaskId(2)
                && message.as_str()
                    == "Task TaskId(1) cancelled: dependency failed; causes: TaskId(0): Division by zero: x / 0; TaskId(2): cancelled (explicit)"
                && frames.len() == 1
                && frames[0].function_name == "main"
        ),
        "with_stack must keep typed Cancelled reason, task ID, message and attach first stack, got {with_stack:?}"
    );
    assert!(
        rendered.contains("E6007"),
        "typed Cancelled error must keep the existing generic runtime diagnostic code pending D1, got {rendered}"
    );
    assert!(
        rendered.contains("Task TaskId(1) cancelled: dependency failed; causes: TaskId(0): Division by zero: x / 0; TaskId(2): cancelled (explicit)"),
        "typed Cancelled diagnostic must retain the original cancel message, got {rendered}"
    );
    assert_eq!(
        rendered.matches("at main").count(),
        1,
        "Cancelled stack location must be rendered exactly once without duplicate stack lines, got {rendered}"
    );
}

#[test]
fn test_standard_vm_unknown_pending_task_returns_typed_scheduler_error() {
    // Arrange — Standard VM，参数是伪造的 Pending(TaskId(999))，Add 会强制读取它
    let mut interp = standard_interpreter();
    let main = force_pending_function();
    let forged = forged_pending(TaskId(999));

    // Act — 等待未知任务：Runtime::drive_until 返回 typed RuntimeError::DeadlockOrCycle
    let error = interp
        .execute_function(&main, &[forged])
        .expect_err("forcing an unknown pending task must fail");

    // Assert — 调度器 typed 错误必须保留 RuntimeError 变体、任务 ID 与调用栈
    assert!(
        matches!(
            &error,
            ExecutorError::Scheduler(RuntimeError::DeadlockOrCycle(task_id), stack)
                if *task_id == TaskId(999)
                    && matches!(stack, Some(frames) if frames.iter().any(|frame| frame.function_name == "main"))
        ),
        "unknown pending task must be ExecutorError::Scheduler(RuntimeError::DeadlockOrCycle(TaskId(999))) with caller stack, got {error:?}"
    );
    assert!(
        !matches!(&error, ExecutorError::Runtime(_, _)),
        "scheduler RuntimeError must not be flattened into ExecutorError::Runtime string, got {error:?}"
    );
}

#[test]
fn test_executor_scheduler_error_with_stack_and_render_keeps_variant_once() {
    // Arrange — None 栈的 Scheduler 错误由 with_stack 补栈；模块只用于函数名栈渲染
    let error = ExecutorError::Scheduler(RuntimeError::DeadlockOrCycle(TaskId(999)), None);
    let stack = vec![StackFrame {
        function_name: "main".to_string(),
        ip: 0,
    }];
    let mut module = BytecodeModule::new("scheduler_error_vm".to_string());
    module.functions.push(force_pending_function());

    // Act
    let with_stack = error.with_stack(stack);
    let rendered = render_runtime_error(&with_stack, &module, None);

    // Assert
    assert!(
        matches!(
            &with_stack,
            ExecutorError::Scheduler(RuntimeError::DeadlockOrCycle(TaskId(999)), Some(frames))
                if frames.len() == 1 && frames[0].function_name == "main"
        ),
        "with_stack must keep the typed RuntimeError and attach the first stack, got {with_stack:?}"
    );
    assert!(
        rendered.contains("E6007"),
        "typed Scheduler error must keep the existing generic runtime diagnostic code pending D1, got {rendered}"
    );
    assert!(
        rendered.contains("No ready tasks but target is not finished: TaskId(999)"),
        "typed Scheduler diagnostic must retain the original RuntimeError message, got {rendered}"
    );
    assert_eq!(
        rendered.matches("at main").count(),
        1,
        "Scheduler stack location must be rendered exactly once without duplicate stack lines, got {rendered}"
    );
}

#[test]
fn test_standard_spawn_missing_dependency_returns_typed_spawn_error() {
    // Arrange — Standard VM，main 捕获伪造的 Pending(TaskId(99)) 后执行 Spawn
    let mut interp = standard_interpreter();
    let (callee, main) = spawn_with_forged_environment_functions();
    {
        let image = Arc::get_mut(&mut interp.image)
            .expect("image should be exclusively owned before task creation");
        image.functions_by_id.push(callee);
        image.functions_by_id.push(main.clone());
    }
    let forged = forged_pending(TaskId(99));

    // Act — 执行 Spawn 时依赖缺失，任务创建失败
    let error = interp
        .execute_function(&main, &[forged])
        .expect_err("missing task dependency must fail spawn");

    // Assert — 创建失败必须是 typed Spawn 错误，不被字符串化为 ExecutorError::Runtime
    assert!(
        matches!(
            &error,
            ExecutorError::Spawn(SpawnError::DependencyNotFound(missing), stack)
                if *missing == TaskId(99)
                    && matches!(stack, Some(frames) if frames.iter().any(|frame| frame.function_name == "main"))
        ),
        "missing dependency must be typed ExecutorError::Spawn(SpawnError::DependencyNotFound(TaskId(99))) with caller stack, got {error:?}"
    );
    assert!(
        !matches!(&error, ExecutorError::Runtime(_, _)),
        "typed SpawnError must not be flattened into ExecutorError::Runtime string, got {error:?}"
    );
    assert_eq!(
        interp.rt.stats().total_spawned,
        0,
        "failed task creation must not add any task to runtime stats"
    );
}

#[test]
fn test_executor_spawn_error_with_stack_keeps_variant_and_first_stack() {
    // Arrange
    let error = ExecutorError::Spawn(SpawnError::UnsupportedCooperative, None);
    let first_stack = vec![StackFrame {
        function_name: "first".to_string(),
        ip: 3,
    }];
    let second_stack = vec![StackFrame {
        function_name: "second".to_string(),
        ip: 9,
    }];

    // Act
    let with_first = error.with_stack(first_stack);
    let with_second = with_first.clone().with_stack(second_stack);

    // Assert
    assert!(
        matches!(
            &with_second,
            ExecutorError::Spawn(SpawnError::UnsupportedCooperative, Some(stack))
                if stack.len() == 1
                    && stack[0].function_name == "first"
                    && stack[0].ip == 3
        ),
        "with_stack must attach to None and preserve the first stack on Spawn errors, got {with_second:?}"
    );
    assert_eq!(
        with_second.stack_trace().map(|frames| frames.len()),
        Some(1),
        "stack_trace must expose Spawn's structured stack frames"
    );
}

#[test]
fn test_executor_spawn_error_render_keeps_runtime_code_and_location_once() {
    // Arrange — 最小模块仅用于栈帧函数名解析；无 debug_map 时位置渲染为函数名
    let (callee, main) = spawn_with_forged_environment_functions();
    let mut module = BytecodeModule::new("spawn_error_vm".to_string());
    module.functions.push(callee);
    module.functions.push(main);
    let error = ExecutorError::Spawn(
        SpawnError::DependencyNotFound(TaskId(99)),
        Some(vec![StackFrame {
            function_name: "main".to_string(),
            ip: 2,
        }]),
    );

    // Act
    let rendered = render_runtime_error(&error, &module, None);

    // Assert
    assert!(
        rendered.contains("E6007"),
        "typed SpawnError must keep the existing generic runtime diagnostic code pending D1, got {rendered}"
    );
    assert!(
        rendered.contains("Dependency not found: TaskId(99)"),
        "typed SpawnError diagnostic must retain the original error message, got {rendered}"
    );
    assert_eq!(
        rendered.matches("at main").count(),
        1,
        "SpawnError stack location must be rendered exactly once without duplicate stack lines, got {rendered}"
    );
}
