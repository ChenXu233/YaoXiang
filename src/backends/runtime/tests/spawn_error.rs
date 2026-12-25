//! 任务创建 ABI 与独立 `SpawnError` — RFC-011 §2.4「任务」、RFC-024 §1.3/§4.2、#640 实施计划 §7。
//!
//! 条款门：任务创建或提交失败使用独立 `SpawnError`；普通任务体失败仍走
//! `TaskOutcome::Err(TaskFailure)`，业务 `std.result.Result`/`Error` 仍为普通结果载荷。

use crate::backends::common::value::{TaskId, TypeId};
use crate::backends::common::{Heap, RuntimeValue};
use crate::backends::runtime::engine::{
    sv, LocalRuntime, ResourceKey, RuntimeStats, SpawnError, TaskFailure, TaskMeta, TaskOutcome,
    TaskPoll,
};
use crate::backends::runtime::facade::{Runtime, RuntimeConfig, RuntimeMode, SpawnHandle};
use crate::backends::ExecutorError;
use crate::std::result::{error_new, result_err};
use crate::std::NativeContext;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn embedded_runtime() -> Runtime {
    Runtime::new(RuntimeConfig {
        mode: RuntimeMode::Embedded,
        workers: 1,
    })
    .unwrap_or_else(|e| panic!("embedded runtime should build: {e}"))
}

fn standard_runtime(workers: usize) -> Runtime {
    Runtime::new(RuntimeConfig {
        mode: RuntimeMode::Standard,
        workers,
    })
    .unwrap_or_else(|e| panic!("standard runtime with {workers} workers should build: {e}"))
}

/// 失败创建不得改变任何任务统计字段。
fn assert_stats_unchanged(
    before: &RuntimeStats,
    after: &RuntimeStats,
    scenario: &str,
) {
    assert_eq!(
        after.total_spawned, before.total_spawned,
        "{scenario}: total_spawned must not change"
    );
    assert_eq!(
        after.pending_count, before.pending_count,
        "{scenario}: pending_count must not change"
    );
    assert_eq!(
        after.running_count, before.running_count,
        "{scenario}: running_count must not change"
    );
    assert_eq!(
        after.completed_count, before.completed_count,
        "{scenario}: completed_count must not change"
    );
    assert_eq!(
        after.failed_count, before.failed_count,
        "{scenario}: failed_count must not change"
    );
    assert_eq!(
        after.cancelled_count, before.cancelled_count,
        "{scenario}: cancelled_count must not change"
    );
    assert_eq!(
        after.avg_execution_time, before.avg_execution_time,
        "{scenario}: avg_execution_time must not change"
    );
}

#[test]
fn test_runtime_spawn_embedded_dependency_returns_spawn_error_without_task() {
    // Arrange
    let mut rt = embedded_runtime();
    let before = rt.stats();
    let ran = Arc::new(AtomicBool::new(false));
    let ran_in_task = Arc::clone(&ran);

    // Act
    let result = rt.spawn(
        TaskMeta {
            deps: vec![TaskId(0)],
            ..TaskMeta::default()
        },
        Box::new(move |_| {
            ran_in_task.store(true, Ordering::SeqCst);
            Ok(sv(7))
        }),
    );

    // Assert
    assert!(
        matches!(&result, Err(SpawnError::UnsupportedDependencies)),
        "embedded dependency rejection must be SpawnError::UnsupportedDependencies, got {result:?}"
    );
    assert_stats_unchanged(&before, &rt.stats(), "embedded dependency rejection");
    assert!(
        !ran.load(Ordering::SeqCst),
        "rejected task body must not run"
    );
    let next = rt
        .spawn(TaskMeta::default(), Box::new(|_| Ok(sv(9))))
        .expect("valid embedded spawn after rejection should succeed");
    assert_eq!(next, TaskId(0), "failed creation must not consume a TaskId");
    assert!(
        matches!(rt.outcome(next), Some(TaskOutcome::Ok(_))),
        "valid embedded task after rejection must complete normally"
    );
    assert_eq!(
        rt.stats().total_spawned,
        1,
        "only the later valid spawn may be counted"
    );
}

#[test]
fn test_runtime_spawn_embedded_resource_returns_spawn_error_without_task() {
    // Arrange
    let mut rt = embedded_runtime();
    let before = rt.stats();

    // Act
    let result = rt.spawn(
        TaskMeta {
            resources: vec![ResourceKey::from("io")],
            ..TaskMeta::default()
        },
        Box::new(|_| Ok(sv(8))),
    );

    // Assert
    assert!(
        matches!(&result, Err(SpawnError::UnsupportedResources)),
        "embedded resource rejection must be SpawnError::UnsupportedResources, got {result:?}"
    );
    assert_stats_unchanged(&before, &rt.stats(), "embedded resource rejection");
    let next = rt
        .spawn(TaskMeta::default(), Box::new(|_| Ok(sv(9))))
        .expect("valid embedded spawn after rejection should succeed");
    assert_eq!(next, TaskId(0), "failed creation must not consume a TaskId");
}

#[test]
fn test_local_runtime_spawn_missing_dependency_returns_spawn_error_without_id_or_resource() {
    // Arrange
    let mut rt = LocalRuntime::new();
    let before = rt.stats();
    let resource = ResourceKey::from("io");

    // Act
    let failed = rt.spawn(TaskMeta {
        deps: vec![TaskId(7)],
        resources: vec![resource.clone()],
        ..TaskMeta::default()
    });

    // Assert
    assert!(
        matches!(&failed, Err(SpawnError::DependencyNotFound(missing)) if *missing == TaskId(7)),
        "missing dependency must be SpawnError::DependencyNotFound(TaskId(7)), got {failed:?}"
    );
    assert_stats_unchanged(&before, &rt.stats(), "missing dependency rejection");
    let next = rt
        .spawn(TaskMeta {
            resources: vec![resource],
            ..TaskMeta::default()
        })
        .expect("valid spawn after failed creation should succeed");
    assert_eq!(next, TaskId(0), "failed creation must not consume a TaskId");
    assert_eq!(
        rt.next_ready(),
        Some(next),
        "failed creation must not reserve its resource key"
    );
}

#[test]
fn test_runtime_spawn_standard_missing_dependency_returns_spawn_error_without_id_or_stats() {
    // Arrange
    let mut rt = standard_runtime(1);
    let before = rt.stats();

    // Act
    let failed = rt.spawn(
        TaskMeta {
            deps: vec![TaskId(0)],
            ..TaskMeta::default()
        },
        Box::new(|_| Ok(sv(1))),
    );

    // Assert
    assert!(
        matches!(&failed, Err(SpawnError::DependencyNotFound(missing)) if *missing == TaskId(0)),
        "Standard missing dependency must be SpawnError::DependencyNotFound(TaskId(0)), got {failed:?}"
    );
    assert_stats_unchanged(
        &before,
        &rt.stats(),
        "standard missing dependency rejection",
    );
    let valid_id = rt
        .spawn(TaskMeta::default(), Box::new(|_| Ok(sv(12))))
        .expect("valid Standard spawn after rejection should succeed");
    assert_eq!(
        valid_id,
        TaskId(0),
        "failed creation must not consume a TaskId"
    );
    let outcome = rt
        .await_task(valid_id)
        .expect("await must return recorded outcome");
    assert!(
        matches!(&outcome, TaskOutcome::Ok(payload) if matches!(payload.downcast_ref::<i32>(), Some(12))),
        "valid Standard task after rejection must complete normally, got {outcome:?}"
    );
}

#[test]
fn test_runtime_spawn_missing_dependency_mapping_differs_between_standard_and_embedded() {
    // Arrange
    let mut standard = standard_runtime(1);
    let mut embedded = embedded_runtime();
    let meta = || TaskMeta {
        deps: vec![TaskId(0)],
        ..TaskMeta::default()
    };

    // Act
    let standard_error = standard
        .spawn(meta(), Box::new(|_| Ok(sv(1))))
        .expect_err("Standard must reject missing dependency");
    let embedded_error = embedded
        .spawn(meta(), Box::new(|_| Ok(sv(1))))
        .expect_err("Embedded must reject unsupported dependency");

    // Assert
    assert!(
        matches!(&standard_error, SpawnError::DependencyNotFound(id) if *id == TaskId(0)),
        "Standard missing TaskId(0) must map to DependencyNotFound(0), got {standard_error:?}"
    );
    assert!(
        matches!(&embedded_error, SpawnError::UnsupportedDependencies),
        "Embedded dependency must map to UnsupportedDependencies, got {embedded_error:?}"
    );
}

#[test]
fn test_runtime_spawn_task_body_failure_remains_task_outcome_error() {
    // Arrange
    let mut rt = standard_runtime(1);

    // Act
    let task_id = rt
        .spawn(
            TaskMeta::default(),
            Box::new(|_| {
                Err(TaskFailure::from_error(ExecutorError::runtime_only(
                    "task body failed",
                )))
            }),
        )
        .expect("valid task spawn must succeed");
    let outcome = rt
        .await_task(task_id)
        .expect("await must return recorded outcome");

    // Assert
    assert!(
        matches!(
            &outcome,
            TaskOutcome::Err(failure)
                if matches!(failure.downcast_ref::<ExecutorError>(), Some(ExecutorError::Runtime(message, _)) if message == "task body failed")
        ),
        "task body failure must remain TaskOutcome::Err(TaskFailure(ExecutorError)), got {outcome:?}"
    );
}

#[test]
fn test_runtime_spawn_embedded_task_body_failure_remains_task_outcome_error() {
    // Arrange
    let mut rt = embedded_runtime();

    // Act
    let task_id = rt
        .spawn(
            TaskMeta::default(),
            Box::new(|_| {
                Err(TaskFailure::from_error(ExecutorError::runtime_only(
                    "embedded body failed",
                )))
            }),
        )
        .expect("task body failure must not fail embedded spawn");
    rt.drive_until(Some(task_id))
        .expect("drive_until must return Ok for a recorded body failure");
    let outcome = rt
        .await_task(task_id)
        .expect("await must return recorded outcome");

    // Assert
    assert_eq!(
        task_id,
        TaskId(0),
        "accepted embedded task must consume a TaskId"
    );
    assert!(
        matches!(
            &outcome,
            TaskOutcome::Err(failure)
                if matches!(failure.downcast_ref::<ExecutorError>(), Some(ExecutorError::Runtime(message, _)) if message == "embedded body failed")
                    && failure.downcast_ref::<SpawnError>().is_none()
        ),
        "embedded task body failure must remain TaskOutcome::Err(TaskFailure(ExecutorError)) and not SpawnError, got {outcome:?}"
    );
    let stats = rt.stats();
    assert_eq!(
        stats.total_spawned, 1,
        "accepted embedded task must be counted"
    );
    assert_eq!(
        stats.failed_count, 1,
        "task body failure must be counted as a failed task"
    );
}

#[test]
fn test_runtime_spawn_business_result_error_remains_task_ok_payload() {
    // Arrange
    let mut heap = Heap::new();
    let mut ctx = NativeContext::new(&mut heap);
    let business_error = error_new("E6013", "bad json", &mut ctx);
    let business_result = result_err(business_error);
    let mut rt = standard_runtime(1);

    // Act
    let task_id = rt
        .spawn(
            TaskMeta::default(),
            Box::new(move |_| Ok(sv(business_result))),
        )
        .expect("valid task spawn must succeed");
    let outcome = rt
        .await_task(task_id)
        .expect("await must return recorded outcome");

    // Assert
    assert!(
        matches!(
            &outcome,
            TaskOutcome::Ok(payload)
                if matches!(
                    payload.downcast_ref::<RuntimeValue>(),
                    Some(RuntimeValue::Enum { type_id, variant_id: 1, payload })
                        if *type_id == TypeId::RESULT && matches!(payload.as_ref(), RuntimeValue::Struct(_))
                )
        ),
        "business Result.err(Error) must remain a TaskOutcome::Ok payload, got {outcome:?}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_runtime_spawn_coop_embedded_returns_spawn_error_without_task() {
    // Arrange
    let mut rt = embedded_runtime();
    let before = rt.stats();

    // Act
    let result = rt.spawn_coop(
        TaskMeta::default(),
        Box::new(|_| TaskPoll::Ready(Ok(sv(1)))),
    );

    // Assert
    assert!(
        matches!(&result, Err(SpawnError::UnsupportedCooperative)),
        "embedded cooperative task rejection must be SpawnError::UnsupportedCooperative, got {result:?}"
    );
    assert_stats_unchanged(&before, &rt.stats(), "embedded cooperative rejection");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_runtime_spawn_coop_standard_missing_dependency_returns_spawn_error_without_id_or_stats() {
    // Arrange
    let mut rt = standard_runtime(1);
    let before = rt.stats();

    // Act
    let failed = rt.spawn_coop(
        TaskMeta {
            deps: vec![TaskId(0)],
            ..TaskMeta::default()
        },
        Box::new(|_| TaskPoll::Ready(Ok(sv(1)))),
    );

    // Assert
    assert!(
        matches!(&failed, Err(SpawnError::DependencyNotFound(missing)) if *missing == TaskId(0)),
        "Standard cooperative missing dependency must be SpawnError::DependencyNotFound(TaskId(0)), got {failed:?}"
    );
    assert_stats_unchanged(
        &before,
        &rt.stats(),
        "standard cooperative missing dependency rejection",
    );
    let valid_id = rt
        .spawn_coop(
            TaskMeta::default(),
            Box::new(|_| TaskPoll::Ready(Ok(sv(13)))),
        )
        .expect("valid Standard spawn_coop after rejection should succeed");
    assert_eq!(
        valid_id,
        TaskId(0),
        "failed creation must not consume a TaskId"
    );
    let outcome = rt
        .await_task(valid_id)
        .expect("await must return recorded outcome");
    assert!(
        matches!(&outcome, TaskOutcome::Ok(payload) if matches!(payload.downcast_ref::<i32>(), Some(13))),
        "valid cooperative task after rejection must complete normally, got {outcome:?}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_spawn_handle_missing_dependency_returns_spawn_error_to_parent() {
    // Arrange
    let mut rt = standard_runtime(1);

    // Act
    let task_id = rt
        .spawn(
            TaskMeta::default(),
            Box::new(|handle| {
                match handle.spawn(
                    TaskMeta {
                        deps: vec![TaskId(99)],
                        ..TaskMeta::default()
                    },
                    Box::new(|_| Ok(sv(1))),
                ) {
                    Err(SpawnError::DependencyNotFound(TaskId(99))) => Ok(sv(77)),
                    other => Err(TaskFailure::message(format!(
                        "unexpected nested spawn result: {other:?}"
                    ))),
                }
            }),
        )
        .expect("parent task spawn must succeed");
    let outcome = rt
        .await_task(task_id)
        .expect("await must return recorded outcome");

    // Assert
    assert!(
        matches!(&outcome, TaskOutcome::Ok(payload) if matches!(payload.downcast_ref::<i32>(), Some(77))),
        "parent task must receive SpawnError::DependencyNotFound for nested submit failure, got {outcome:?}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_spawn_handle_failed_submit_preserves_child_id_and_stats() {
    // Arrange
    let mut rt = standard_runtime(1);
    let before = rt.stats();

    // Act
    let parent_id = rt
        .spawn(
            TaskMeta::default(),
            Box::new(|handle| {
                let invalid = handle.spawn(
                    TaskMeta {
                        deps: vec![TaskId(99)],
                        ..TaskMeta::default()
                    },
                    Box::new(|_| Ok(sv(1))),
                );
                let invalid_was_dependency_not_found =
                    matches!(&invalid, Err(SpawnError::DependencyNotFound(TaskId(99))));
                match handle.spawn(TaskMeta::default(), Box::new(|_| Ok(sv(42)))) {
                    Ok(child_id) => Ok(sv((invalid_was_dependency_not_found, child_id.0))),
                    Err(error) => Err(TaskFailure::message(format!(
                        "valid nested child spawn failed: {error:?}"
                    ))),
                }
            }),
        )
        .expect("parent task spawn must succeed");
    let parent_outcome = rt
        .await_task(parent_id)
        .expect("await must return recorded parent outcome");

    // Assert
    assert!(
        matches!(&parent_outcome, TaskOutcome::Ok(payload) if payload.downcast_ref::<(bool, usize)>() == Some(&(true, 1))),
        "failed nested submit must return DependencyNotFound and leave TaskId(1) for the valid child, got {parent_outcome:?}"
    );
    let after_parent = rt.stats();
    assert_eq!(
        after_parent.total_spawned,
        before.total_spawned + 2,
        "only parent and valid child may be spawned"
    );
    assert_eq!(
        after_parent.pending_count, 1,
        "only the valid child may remain pending"
    );
    assert_eq!(
        after_parent.completed_count, 1,
        "parent must be the only completed task"
    );
    assert_eq!(
        after_parent.failed_count, before.failed_count,
        "failed nested submit must not count as task failure"
    );
    let child_id = TaskId(1);
    let child_outcome = rt
        .await_task(child_id)
        .expect("await valid child must return outcome");
    assert!(
        matches!(&child_outcome, TaskOutcome::Ok(payload) if matches!(payload.downcast_ref::<i32>(), Some(42))),
        "valid child task must execute normally, got {child_outcome:?}"
    );
    let after_child = rt.stats();
    assert_eq!(
        after_child.total_spawned,
        before.total_spawned + 2,
        "valid child must not add extra task records"
    );
    assert_eq!(
        after_child.completed_count, 2,
        "parent and valid child must both complete"
    );
    assert_eq!(
        after_child.pending_count, 0,
        "no ghost task may remain pending"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn test_spawn_handle_closed_channel_returns_submit_closed() {
    // Arrange
    let handle = SpawnHandle::noop();

    // Act
    let result = handle.spawn(TaskMeta::default(), Box::new(|_| Ok(sv(1))));

    // Assert
    assert!(
        matches!(&result, Err(SpawnError::SubmitClosed)),
        "closed submission channel must return SpawnError::SubmitClosed, got {result:?}"
    );
}
