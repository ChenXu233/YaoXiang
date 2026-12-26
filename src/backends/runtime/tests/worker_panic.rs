//! 任务 panic 隔离（Standard worker / Embedded / spawn_coop）— RFC-024 §4.2「错误传播」/
//! §4.3「close 与借用恢复」、
//! #640 实施计划 §7（可信 ABI 与任务错误传递）。
//!
//! 病史：Standard worker 线程曾在任务 panic 时直接死亡，`msg_tx` 仍由运行时持有，
//! 导致 `drive_until`/`await_task` 的 `recv()` 永久等待、任务永不落终态；Embedded 与
//! `spawn_coop` 在调用线程同步执行，panic 曾直接逃出 `Runtime::spawn`/`await_task` 且不落终态。
//! 条款门：任务 panic 必须转为 `TaskOutcome::Err(TaskFailure)` 并发终态、唤醒等待者，
//! 不得伪造 `Ok`，也不得吞掉该任务之后的正常调度。

use crate::backends::common::value::TaskId;
use crate::backends::runtime::engine::{sv, TaskMeta, TaskOutcome, TaskPoll};
use crate::backends::runtime::facade::{Runtime, RuntimeConfig, RuntimeFacadeError, RuntimeMode};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

static PANIC_HOOK_LOCK: Mutex<()> = Mutex::new(());

type PanicHook = Box<dyn Fn(&std::panic::PanicHookInfo<'_>) + Sync + Send + 'static>;

struct SilentPanicHook {
    previous: Option<PanicHook>,
}

impl SilentPanicHook {
    fn install() -> Self {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        Self {
            previous: Some(previous),
        }
    }
}

impl Drop for SilentPanicHook {
    fn drop(&mut self) {
        if let Some(previous) = self.previous.take() {
            std::panic::set_hook(previous);
        }
    }
}

struct WorkerPanicRun {
    panicked: TaskId,
    outcome: Result<TaskOutcome, RuntimeFacadeError>,
    complete: bool,
    total_spawned: usize,
    failed_count: usize,
    pending_count: usize,
    next: TaskId,
    next_outcome: Result<TaskOutcome, RuntimeFacadeError>,
}

fn standard_runtime_with_one_worker() -> Runtime {
    Runtime::new(RuntimeConfig {
        mode: RuntimeMode::Standard,
        workers: 1,
    })
    .unwrap_or_else(|e| panic!("standard runtime with 1 worker should build: {e}"))
}

#[test]
fn test_standard_worker_panic_fails_task_with_readable_failure_and_recovers() {
    // Arrange — 静默 worker panic hook（测试主线程超时/断言失败前恢复），helper 线程跑 await_task
    let (tx, rx) = mpsc::channel();
    let worker = {
        let _hook_lock = PANIC_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let hook = SilentPanicHook::install();
        let worker = std::thread::spawn(move || {
            let mut rt = standard_runtime_with_one_worker();
            let panicked = rt
                .spawn(
                    TaskMeta::default(),
                    Box::new(|_| panic!("worker panic boom")),
                )
                .expect("spawn of a panicking task should still be accepted");
            let outcome = rt.await_task(panicked);
            let complete = rt.is_complete(panicked);
            let stats = rt.stats();
            let next = rt
                .spawn(TaskMeta::default(), Box::new(|_| Ok(sv(77))))
                .expect("valid task after panic should be accepted");
            let next_outcome = rt.await_task(next);
            let _ = tx.send(WorkerPanicRun {
                panicked,
                outcome,
                complete,
                total_spawned: stats.total_spawned,
                failed_count: stats.failed_count,
                pending_count: stats.pending_count,
                next,
                next_outcome,
            });
        });
        let received = rx.recv_timeout(Duration::from_secs(3));
        drop(hook);
        (worker, received)
    };
    let (worker, received) = worker;

    // Act/Assert — 超时只判失败不无限等待；旧实现会挂在这里
    let run = received.unwrap_or_else(|error| {
        panic!("standard worker panic path must finish within 3s, got {error:?}")
    });
    worker.join().expect("helper thread should finish cleanly");

    assert_eq!(
        run.panicked,
        TaskId(0),
        "panicking task should take the first TaskId"
    );
    assert!(run.complete, "panicking task must reach a terminal outcome");
    assert_eq!(run.total_spawned, 1, "panicking task must be counted once");
    assert_eq!(run.failed_count, 1, "panicking task must count as failed");
    assert_eq!(
        run.pending_count, 0,
        "panicking task must not remain pending"
    );
    assert!(
        matches!(
            &run.outcome,
            Ok(TaskOutcome::Err(failure))
                if matches!(
                    failure.downcast_ref::<String>(),
                    Some(message) if message.contains("task worker panicked")
                        && message.contains("worker panic boom")
                )
        ),
        "worker panic must become Ok(TaskOutcome::Err(TaskFailure(String))) with readable payload, got {:?}",
        run.outcome
    );
    assert_eq!(
        run.next,
        TaskId(1),
        "next valid task should take the next TaskId"
    );
    assert!(
        matches!(&run.next_outcome, Ok(TaskOutcome::Ok(payload)) if matches!(payload.downcast_ref::<i32>(), Some(77))),
        "worker must serve the next valid task after isolated panic, got {:?}",
        run.next_outcome
    );
}

#[test]
fn test_embedded_spawn_panic_becomes_task_failure_and_recovers() {
    // Arrange
    let _hook_lock = PANIC_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let hook = SilentPanicHook::install();
    let mut rt = Runtime::new(RuntimeConfig {
        mode: RuntimeMode::Embedded,
        workers: 1,
    })
    .unwrap_or_else(|e| panic!("embedded runtime should build: {e}"));

    // Act — 旧实现 panic 从 Runtime::spawn 外泄；修复后应返回 Ok(TaskId) + Err outcome
    let spawn_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rt.spawn(
            TaskMeta::default(),
            Box::new(|_| panic!("embedded panic boom")),
        )
    }));
    drop(hook);

    // Assert
    let task_id = match spawn_result {
        Ok(Ok(task_id)) => task_id,
        Ok(Err(error)) => {
            panic!("embedded task panic must not become spawn error: {error:?}")
        }
        Err(_) => panic!("embedded task panic must not escape Runtime::spawn"),
    };
    assert_eq!(
        task_id,
        TaskId(0),
        "panicking embedded task should take TaskId(0)"
    );
    assert!(
        rt.is_complete(task_id),
        "panicking embedded task must reach a terminal outcome"
    );
    let stats = rt.stats();
    assert_eq!(
        stats.total_spawned, 1,
        "panicking task must be counted once"
    );
    assert_eq!(stats.failed_count, 1, "panicking task must count as failed");
    assert_eq!(
        stats.pending_count, 0,
        "panicking task must not remain pending"
    );
    let outcome = rt
        .await_task(task_id)
        .expect("embedded await_task must return recorded outcome");
    assert!(
        matches!(
            &outcome,
            TaskOutcome::Err(failure)
                if matches!(
                    failure.downcast_ref::<String>(),
                    Some(message) if message.contains("task worker panicked")
                        && message.contains("embedded panic boom")
                )
        ),
        "embedded panic must become TaskOutcome::Err(TaskFailure(String)), got {outcome:?}"
    );
    let next = rt
        .spawn(TaskMeta::default(), Box::new(|_| Ok(sv(78))))
        .expect("valid embedded spawn after panic should succeed");
    assert_eq!(
        next,
        TaskId(1),
        "valid task after embedded panic must use the next TaskId"
    );
    assert!(
        matches!(rt.outcome(next), Some(TaskOutcome::Ok(_))),
        "embedded runtime must serve a valid task after panic"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_standard_spawn_coop_panic_becomes_task_failure_and_recovers() {
    // Arrange
    let _hook_lock = PANIC_HOOK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let hook = SilentPanicHook::install();
    let mut rt = standard_runtime_with_one_worker();
    let task_id = rt
        .spawn_coop(
            TaskMeta::default(),
            Box::new(|_| -> TaskPoll { panic!("coop panic boom") }),
        )
        .expect("spawn_coop should accept a panicking cooperative task");

    // Act — 旧实现 panic 从 await_task/drive_until 外泄；修复后应落 Err outcome
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rt.await_task(task_id)));
    drop(hook);

    // Assert
    let outcome = match caught {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(error)) => panic!(
            "cooperative await must return recorded outcome, got facade error: {error:?}"
        ),
        Err(_) => panic!(
            "cooperative task panic must not escape await_task; expected TaskOutcome::Err(TaskFailure)"
        ),
    };
    assert!(
        rt.is_complete(task_id),
        "panicking cooperative task must reach a terminal outcome"
    );
    let stats = rt.stats();
    assert_eq!(
        stats.total_spawned, 1,
        "panicking task must be counted once"
    );
    assert_eq!(stats.failed_count, 1, "panicking task must count as failed");
    assert_eq!(
        stats.pending_count, 0,
        "panicking cooperative task must not remain pending"
    );
    assert!(
        matches!(
            &outcome,
            TaskOutcome::Err(failure)
                if matches!(
                    failure.downcast_ref::<String>(),
                    Some(message) if message.contains("task worker panicked")
                        && message.contains("coop panic boom")
                )
        ),
        "cooperative panic must become TaskOutcome::Err(TaskFailure(String)), got {outcome:?}"
    );
    let next = rt
        .spawn(TaskMeta::default(), Box::new(|_| Ok(sv(79))))
        .expect("valid task after cooperative panic should succeed");
    assert_eq!(
        next,
        TaskId(1),
        "valid task after cooperative panic must use the next TaskId"
    );
    let next_outcome = rt
        .await_task(next)
        .expect("await valid task after cooperative panic should return outcome");
    assert!(
        matches!(&next_outcome, TaskOutcome::Ok(payload) if matches!(payload.downcast_ref::<i32>(), Some(79))),
        "standard runtime must serve a valid task after cooperative panic, got {next_outcome:?}"
    );
}
