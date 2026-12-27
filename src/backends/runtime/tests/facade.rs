//! 运行时门面测试
//!
//! 并发模型规范 §4.2、§7，RFC-008 §1、RFC-011 §2.4、RFC-024 §4.2/§6：
//! 创建失败不产生任务；任务体错误随已提交任务的结果传递。
//!
//! 测试覆盖内容：
//! - Runtime 的创建和配置
//! - 标准运行时的行为
//! - 任务的并行执行
//! - 资源序列化
//! - 协作式时间片

use crate::backends::common::value::TaskId;
use crate::backends::runtime::engine::{sv, TaskFailure, TaskMeta, TaskPoll, TaskResult};
use crate::backends::runtime::facade::{CoopTaskFn, Runtime, RuntimeConfig, RuntimeMode};
use crate::backends::runtime::{SpawnError, SpawnHandle, TaskOutcome};
use std::sync::{Arc, Mutex};

fn ok_i32(v: i32) -> TaskResult {
    Ok(sv(v))
}

fn embedded_runtime() -> Runtime {
    Runtime::new(RuntimeConfig::default()).expect("embedded runtime must build")
}

/// 标准模式运行时夹具（workers 个 worker 线程）。
fn standard_runtime(workers: usize) -> Runtime {
    Runtime::new(RuntimeConfig {
        mode: RuntimeMode::Standard,
        workers,
    })
    .unwrap_or_else(|e| panic!("standard runtime with {workers} workers should build: {e}"))
}

/// 构造「每轮记录一次 tag，第三轮完成」的协作任务体。
///
/// 有时间片时逐轮递减，独占时一次跑完——正是用例要观察的公平性差异。
fn coop_recorder(
    order: Arc<Mutex<Vec<&'static str>>>,
    tag: &'static str,
    value: i32,
) -> CoopTaskFn {
    let mut remaining = 3usize;
    Box::new(move |time_slice_enabled| {
        order
            .lock()
            .unwrap_or_else(|e| panic!("order lock poisoned: {e}"))
            .push(tag);
        if time_slice_enabled {
            remaining = remaining.saturating_sub(1);
            if remaining == 0 {
                TaskPoll::Ready(ok_i32(value))
            } else {
                TaskPoll::Pending
            }
        } else {
            remaining = 0;
            TaskPoll::Ready(ok_i32(value))
        }
    })
}

/// 在 rt 上挂一个带 tag 标签的协作任务，返回它的 id。
fn spawn_coop_recorder(
    rt: &mut Runtime,
    tag: &'static str,
    value: i32,
    order: Arc<Mutex<Vec<&'static str>>>,
) -> TaskId {
    let meta = TaskMeta {
        label: Some(tag.into()),
        ..TaskMeta::default()
    };
    rt.spawn_coop(meta, coop_recorder(order, tag, value))
        .unwrap_or_else(|e| panic!("spawn_coop({tag}) should succeed: {e}"))
}

fn missing_dependency() -> TaskMeta {
    TaskMeta {
        deps: vec![TaskId(99)],
        ..TaskMeta::default()
    }
}

/// 在只有拒绝记录的新运行时上验证状态，再提交一次以观察下一个 id 和结果。
fn assert_no_task_created(mut rt: Runtime) {
    assert_eq!(
        rt.stats(),
        Default::default(),
        "rejection changed statistics"
    );
    assert!(
        rt.outcome(TaskId(0)).is_none(),
        "rejection published an outcome"
    );
    let id = rt
        .spawn(TaskMeta::default(), Box::new(|_| ok_i32(42)))
        .expect("valid task after rejection");
    assert_eq!(id, TaskId(0), "rejection consumed a task id");
    let outcome = rt.await_task(id).expect("accepted task must be awaitable");
    assert!(
        matches!(outcome, TaskOutcome::Ok(v) if v.downcast_ref::<i32>() == Some(&42)),
        "a later submission must return its own value"
    );
}

#[test]
fn test_embedded_spawn_rejects_unsupported_tasks_without_creating_nodes() {
    // Arrange
    let mut rt = embedded_runtime();
    let deps = TaskMeta {
        deps: vec![TaskId(0)],
        ..TaskMeta::default()
    };
    let resources = TaskMeta {
        resources: vec!["io".into()],
        ..TaskMeta::default()
    };

    // Act
    let rejected =
        [deps, resources].map(|meta| rt.spawn(meta, Box::new(|_| panic!("rejected task ran"))));
    let coop = rt.spawn_coop(
        TaskMeta::default(),
        Box::new(|_| panic!("rejected task ran")),
    );

    // Assert
    for result in rejected {
        assert!(
            matches!(result, Err(SpawnError::UnsupportedMetadata)),
            "embedded runtime must reject DAG metadata: {result:?}"
        );
    }
    assert!(
        matches!(coop, Err(SpawnError::UnsupportedCooperativeTask)),
        "embedded mode has no cooperative scheduler"
    );
    assert_no_task_created(rt);
}

#[test]
fn test_standard_spawn_rejects_unknown_dependency_without_creating_nodes() {
    // Arrange
    let mut rt = standard_runtime(1);

    // Act
    let regular = rt.spawn(missing_dependency(), Box::new(|_| ok_i32(1)));
    let coop = rt.spawn_coop(
        missing_dependency(),
        Box::new(|_| TaskPoll::Ready(ok_i32(2))),
    );

    // Assert
    for result in [regular, coop] {
        assert!(
            matches!(result, Err(SpawnError::DependencyNotFound(TaskId(99)))),
            "both submission paths must report the missing dependency: {result:?}"
        );
    }
    assert_no_task_created(rt);
}

#[test]
fn test_spawn_handle_unavailable_returns_submission_error() {
    let result = SpawnHandle::noop().spawn(TaskMeta::default(), Box::new(|_| ok_i32(1)));
    assert!(
        matches!(result, Err(SpawnError::SchedulerUnavailable)),
        "no scheduler accepted the child"
    );
}

#[test]
fn test_nested_spawn_rejection_returns_to_parent_without_stopping_drive() {
    // Arrange
    let mut rt = standard_runtime(1);
    let parent = rt
        .spawn(
            TaskMeta::default(),
            Box::new(|handle| {
                let child = handle.spawn(missing_dependency(), Box::new(|_| ok_i32(1)));
                Ok(sv(child))
            }),
        )
        .expect("parent must be accepted");

    // Act
    let outcome = rt
        .await_task(parent)
        .expect("child rejection must not interrupt the parent");

    // Assert
    assert!(
        matches!(outcome, TaskOutcome::Ok(value) if matches!(
            value.downcast_ref::<Result<TaskId, SpawnError>>(),
            Some(Err(SpawnError::DependencyNotFound(TaskId(99))))
        )),
        "the parent must receive the exact rejection and finish normally"
    );
    let stats = rt.stats();
    assert_eq!(stats.total_spawned, 1, "only the parent was accepted");
    assert_eq!(stats.completed_count, 1, "the parent completed normally");
    assert_eq!(stats.failed_count, 0, "the child never ran");
}

#[test]
fn test_spawn_body_failure_is_a_structured_task_outcome() {
    // Arrange
    let runtimes = [embedded_runtime(), standard_runtime(1)];

    for mut rt in runtimes {
        // Act
        let id = rt
            .spawn(
                TaskMeta::default(),
                Box::new(|_| Err(TaskFailure::from_error(42_u32))),
            )
            .expect("body failure must not reject the submission");
        let outcome = rt.await_task(id).expect("accepted task must be awaitable");

        // Assert
        assert!(
            matches!(outcome, TaskOutcome::Err(error) if error.downcast_ref::<u32>() == Some(&42)),
            "await must deliver the original typed error"
        );
        assert_eq!(rt.stats().total_spawned, 1, "exactly one task was accepted");
        assert_eq!(rt.stats().failed_count, 1, "exactly one task failed");
    }
}

#[test]
fn standard_runtime_coop_tasks_time_slice_fairly() {
    let mut rt = standard_runtime(1);
    let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));

    let a = spawn_coop_recorder(&mut rt, "a", 1, order.clone());
    let b = spawn_coop_recorder(&mut rt, "b", 2, order.clone());

    rt.drive_until(None).unwrap();

    assert_eq!(*order.lock().unwrap(), vec!["a", "b", "a", "b", "a", "b"]);
    assert!(matches!(rt.outcome(a), Some(TaskOutcome::Ok(_))));
    assert!(matches!(rt.outcome(b), Some(TaskOutcome::Ok(_))));
}

#[test]
fn standard_runtime_nested_spawn() {
    let mut rt = Runtime::new(RuntimeConfig {
        mode: RuntimeMode::Standard,
        workers: 2,
    })
    .unwrap();

    let a = rt
        .spawn(
            TaskMeta::default(),
            Box::new(|handle| {
                // Nested spawn: spawn a child task from within a task.
                let child_id = handle
                    .spawn(TaskMeta::default(), Box::new(|_h| ok_i32(42)))
                    .unwrap();
                // Note: In a real scenario, the child would be tracked and awaited.
                // For this test, we just verify the spawn succeeds.
                ok_i32(child_id.0 as i32)
            }),
        )
        .unwrap();

    rt.drive_until(Some(a)).unwrap();

    assert!(matches!(rt.outcome(a), Some(TaskOutcome::Ok(_))));
}
