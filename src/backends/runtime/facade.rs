//! High-level runtime facade (Embedded / Standard / Full).
//!
//! This layer stays decoupled from interpreter/compiler internals: it schedules
//! generic tasks and returns type-erased (`Any`) payloads.

use crate::util::time_compat::Instant;
use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::thread::JoinHandle;
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use crossbeam_channel::{Receiver, Sender};

use crate::backends::common::value::TaskId;

use super::engine::{
    LocalRuntime, RuntimeError, RuntimeStats, SpawnError, TaskFailure, TaskMeta, TaskOutcome,
    TaskPoll, TaskResult,
};

/// Runtime mode (three-tier per RFC-008).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMode {
    /// Immediate execution, no DAG scheduling.
    Embedded,
    /// Single-thread DAG scheduling.
    Standard,
}

/// Runtime configuration.
#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    pub mode: RuntimeMode,
    /// Worker count for Standard runtime.
    pub workers: usize,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            mode: RuntimeMode::Embedded,
            #[cfg(not(target_arch = "wasm32"))]
            workers: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4),
            #[cfg(target_arch = "wasm32")]
            workers: 1,
        }
    }
}

/// A generic runnable task for Standard/Full runtimes.
///
/// The `SpawnHandle` parameter allows nested spawning from within tasks.
pub type TaskFn = Box<dyn FnOnce(&SpawnHandle) -> TaskResult + Send + 'static>;

/// A cooperative task that can yield (`Pending`) for fair time-slicing.
///
/// The boolean parameter indicates whether time-slicing is enabled (i.e. there
/// are other runnable tasks).
#[cfg(not(target_arch = "wasm32"))]
pub type CoopTaskFn = Box<dyn FnMut(bool) -> TaskPoll + Send + 'static>;

// SpawnHandle — wasm-compatible stub vs full crossbeam version

#[cfg(target_arch = "wasm32")]
/// Handle passed to tasks for nested spawning (no-op in wasm).
pub struct SpawnHandle;

#[cfg(target_arch = "wasm32")]
impl SpawnHandle {
    pub fn noop() -> Self {
        SpawnHandle
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// Worker thread message sent back to the main thread.
enum WorkerMessage {
    /// Task completed.
    Completed {
        id: TaskId,
        result: TaskResult,
        exec_time: Duration,
    },
    /// Task requests to spawn a child task (nested spawn).
    SpawnRequest {
        meta: TaskMeta,
        task: TaskFn,
        respond: Sender<Result<TaskId, SpawnError>>,
    },
}

#[cfg(not(target_arch = "wasm32"))]
/// Handle passed to tasks for nested spawning.
///
/// Tasks can use this to spawn child tasks that become part of the runtime's DAG.
pub struct SpawnHandle {
    tx: Sender<WorkerMessage>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SpawnHandle {
    pub fn spawn(
        &self,
        meta: TaskMeta,
        task: TaskFn,
    ) -> Result<TaskId, SpawnError> {
        let (respond_tx, respond_rx) = crossbeam_channel::bounded(1);
        self.tx
            .send(WorkerMessage::SpawnRequest {
                meta,
                task,
                respond: respond_tx,
            })
            .map_err(|_| SpawnError::SubmitClosed)?;
        respond_rx.recv().map_err(|_| SpawnError::SubmitClosed)?
    }

    pub fn noop() -> Self {
        let (tx, _rx) = crossbeam_channel::unbounded();
        Self { tx }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeFacadeError {
    #[error(transparent)]
    Engine(#[from] RuntimeError),
    #[error("Invalid runtime config: {0}")]
    InvalidConfig(&'static str),
    #[error("Worker pool error: {0}")]
    WorkerPool(String),
}

/// A reusable runtime facade that can be embedded in the interpreter now,
/// and later reused by the compiler/AOT backend.
pub struct Runtime {
    inner: RuntimeInner,
}

enum RuntimeInner {
    Embedded(EmbeddedRuntime),
    #[cfg(not(target_arch = "wasm32"))]
    Standard(Box<StandardRuntime>),
}

impl Runtime {
    pub fn new(config: RuntimeConfig) -> Result<Self, RuntimeFacadeError> {
        let inner = match config.mode {
            RuntimeMode::Embedded => RuntimeInner::Embedded(EmbeddedRuntime::default()),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeMode::Standard => {
                if config.workers == 0 {
                    return Err(RuntimeFacadeError::InvalidConfig("workers must be >= 1"));
                }
                RuntimeInner::Standard(Box::new(StandardRuntime::new(config.workers)?))
            }
            #[cfg(target_arch = "wasm32")]
            _ => {
                return Err(RuntimeFacadeError::InvalidConfig(
                    "only Embedded runtime is supported in wasm",
                ));
            }
        };
        Ok(Self { inner })
    }

    pub fn spawn(
        &mut self,
        meta: TaskMeta,
        task: TaskFn,
    ) -> Result<TaskId, SpawnError> {
        match &mut self.inner {
            RuntimeInner::Embedded(rt) => rt.spawn(meta, task),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeInner::Standard(rt) => rt.spawn(meta, task),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn spawn_coop(
        &mut self,
        meta: TaskMeta,
        task: CoopTaskFn,
    ) -> Result<TaskId, SpawnError> {
        match &mut self.inner {
            RuntimeInner::Embedded(_) => Err(SpawnError::UnsupportedCooperative),
            RuntimeInner::Standard(rt) => rt.spawn_coop(meta, task),
        }
    }

    pub fn cancel(
        &mut self,
        task_id: TaskId,
    ) -> Result<(), RuntimeFacadeError> {
        match &mut self.inner {
            RuntimeInner::Embedded(rt) => rt.cancel(task_id),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeInner::Standard(rt) => rt.cancel(task_id)?,
        }
        Ok(())
    }

    pub fn outcome(
        &self,
        task_id: TaskId,
    ) -> Option<TaskOutcome> {
        match &self.inner {
            RuntimeInner::Embedded(rt) => rt.outcome(task_id).cloned(),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeInner::Standard(rt) => rt.outcome(task_id).cloned(),
        }
    }

    pub fn is_complete(
        &self,
        task_id: TaskId,
    ) -> bool {
        match &self.inner {
            RuntimeInner::Embedded(rt) => rt.is_complete(task_id),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeInner::Standard(rt) => rt.is_complete(task_id),
        }
    }

    pub fn stats(&self) -> RuntimeStats {
        match &self.inner {
            RuntimeInner::Embedded(rt) => rt.stats(),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeInner::Standard(rt) => rt.stats(),
        }
    }

    /// Drive until `target` completes; if `None`, drive until no more runnable tasks.
    pub fn drive_until(
        &mut self,
        target: Option<TaskId>,
    ) -> Result<(), RuntimeFacadeError> {
        match &mut self.inner {
            RuntimeInner::Embedded(rt) => rt.drive_until(target),
            #[cfg(not(target_arch = "wasm32"))]
            RuntimeInner::Standard(rt) => rt.drive_until(target)?,
        }
        Ok(())
    }

    pub fn await_task(
        &mut self,
        task_id: TaskId,
    ) -> Result<TaskOutcome, RuntimeFacadeError> {
        self.drive_until(Some(task_id))?;
        self.outcome(task_id).ok_or(RuntimeFacadeError::WorkerPool(
            "task has no outcome".to_string(),
        ))
    }
}

// Embedded Runtime

#[derive(Debug, Default)]
struct EmbeddedRuntime {
    next_id: usize,
    outcomes: HashMap<TaskId, TaskOutcome>,
    total_exec_time: Duration,
    stats: RuntimeStats,
}

impl EmbeddedRuntime {
    fn spawn(
        &mut self,
        meta: TaskMeta,
        task: TaskFn,
    ) -> Result<TaskId, SpawnError> {
        // Embedded runtime: no DAG. Dependencies are not supported here.
        // 先校验再分配 ID 与记账：创建失败不留下任务、outcome 或统计。
        if !meta.deps.is_empty() {
            return Err(SpawnError::UnsupportedDependencies);
        }
        if !meta.resources.is_empty() {
            return Err(SpawnError::UnsupportedResources);
        }
        let task_id = TaskId(self.next_id);
        self.next_id += 1;

        #[cfg(not(target_arch = "wasm32"))]
        let start = Instant::now();
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(&SpawnHandle::noop())));
        #[cfg(not(target_arch = "wasm32"))]
        let exec_time = start.elapsed();
        #[cfg(target_arch = "wasm32")]
        let exec_time = Duration::ZERO;
        let result = match result {
            Ok(result) => result,
            Err(payload) => Err(task_panic_failure(payload)),
        };
        self.total_exec_time += exec_time;

        let outcome = match result {
            Ok(v) => TaskOutcome::Ok(v),
            Err(e) => TaskOutcome::Err(e),
        };
        self.stats.record(&outcome, self.total_exec_time);

        self.outcomes.insert(task_id, outcome);
        Ok(task_id)
    }

    fn cancel(
        &mut self,
        _task_id: TaskId,
    ) {
        // Embedded tasks run immediately; cancellation is a no-op for now.
    }

    fn is_complete(
        &self,
        task_id: TaskId,
    ) -> bool {
        self.outcomes.contains_key(&task_id)
    }

    fn outcome(
        &self,
        task_id: TaskId,
    ) -> Option<&TaskOutcome> {
        self.outcomes.get(&task_id)
    }

    fn stats(&self) -> RuntimeStats {
        self.stats.clone()
    }

    fn drive_until(
        &mut self,
        _target: Option<TaskId>,
    ) {
        // Embedded runtime executes at spawn time.
    }
}

// Standard Runtime (thread pool DAG) — not available in wasm

#[cfg(not(target_arch = "wasm32"))]
/// A work item to be processed by a worker thread.
struct WorkItem {
    id: TaskId,
    task: TaskFn,
    spawn_handle: SpawnHandle,
}

#[cfg(not(target_arch = "wasm32"))]
struct StandardRuntime {
    graph: LocalRuntime,
    tasks: HashMap<TaskId, TaskFn>,
    coop_tasks: HashMap<TaskId, CoopTaskFn>,
    work_tx: Sender<WorkItem>,
    msg_tx: Sender<WorkerMessage>,
    msg_rx: Receiver<WorkerMessage>,
    threads: Vec<JoinHandle<()>>,
    workers: usize,
    /// 在飞任务计数，跨 `drive_until` 调用持久。
    /// 否则每轮 drive 返回后其余在飞任务的完成消息遗留 channel，
    /// 下一轮 ready 空 + in_flight=0 会误判死锁（#278 实测暴露）。
    in_flight: usize,
}

#[cfg(not(target_arch = "wasm32"))]
impl StandardRuntime {
    fn new(workers: usize) -> Result<Self, RuntimeFacadeError> {
        let (msg_tx, msg_rx) = crossbeam_channel::unbounded::<WorkerMessage>();
        let (work_tx, threads) = spawn_worker_threads(workers, msg_tx.clone());

        Ok(Self {
            graph: LocalRuntime::new(),
            tasks: HashMap::new(),
            coop_tasks: HashMap::new(),
            work_tx,
            msg_tx,
            msg_rx,
            threads,
            workers,
            in_flight: 0,
        })
    }

    fn spawn(
        &mut self,
        meta: TaskMeta,
        task: TaskFn,
    ) -> Result<TaskId, SpawnError> {
        let id = self.graph.spawn(meta)?;
        if self.graph.is_complete(id) {
            // Pre-cancelled due to failed/cancelled deps.
            return Ok(id);
        }
        self.tasks.insert(id, task);
        Ok(id)
    }

    fn spawn_coop(
        &mut self,
        meta: TaskMeta,
        task: CoopTaskFn,
    ) -> Result<TaskId, SpawnError> {
        let id = self.graph.spawn(meta)?;
        if self.graph.is_complete(id) {
            // Pre-cancelled due to failed/cancelled deps.
            return Ok(id);
        }
        self.coop_tasks.insert(id, task);
        Ok(id)
    }

    fn cancel(
        &mut self,
        task_id: TaskId,
    ) -> Result<(), RuntimeError> {
        self.graph.cancel(task_id)?;
        self.tasks.remove(&task_id);
        self.coop_tasks.remove(&task_id);
        self.prune_finished_tasks();
        Ok(())
    }

    fn outcome(
        &self,
        task_id: TaskId,
    ) -> Option<&TaskOutcome> {
        self.graph.outcome(task_id)
    }

    fn is_complete(
        &self,
        task_id: TaskId,
    ) -> bool {
        self.graph.is_complete(task_id)
    }

    fn stats(&self) -> RuntimeStats {
        self.graph.stats()
    }

    fn drive_until(
        &mut self,
        target: Option<TaskId>,
    ) -> Result<(), RuntimeError> {
        loop {
            if let Some(t) = target {
                if self.graph.is_complete(t) {
                    self.prune_finished_tasks();
                    return Ok(());
                }
            }

            // Dispatch ready tasks to the thread pool.
            while self.in_flight < self.workers {
                let Some(next) = (match target {
                    Some(t) => self
                        .graph
                        .next_ready_for(t)
                        .or_else(|| self.graph.next_ready()),
                    None => self.graph.next_ready(),
                }) else {
                    break;
                };

                self.graph.mark_running(next)?;

                // Check if it's a cooperative task.
                if self.coop_tasks.contains_key(&next) {
                    let time_slice_enabled = self.graph.stats().pending_count > 0;
                    let start = Instant::now();
                    let polled = {
                        let task = self
                            .coop_tasks
                            .get_mut(&next)
                            .expect("cooperative task exists after contains_key");
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            task(time_slice_enabled)
                        }))
                    };
                    let exec_time = start.elapsed();

                    match polled {
                        Ok(TaskPoll::Ready(result)) => match result {
                            Ok(v) => self.graph.complete(next, TaskOutcome::Ok(v), exec_time)?,
                            Err(e) => self.graph.complete(next, TaskOutcome::Err(e), exec_time)?,
                        },
                        Ok(TaskPoll::Pending) => self.graph.yield_now(next, exec_time)?,
                        Err(payload) => {
                            self.graph.complete(
                                next,
                                TaskOutcome::Err(task_panic_failure(payload)),
                                exec_time,
                            )?;
                            self.coop_tasks.remove(&next);
                        }
                    }
                    continue;
                }

                // Regular task: send to thread pool.
                let task = match self.tasks.remove(&next) {
                    Some(t) => t,
                    None => {
                        self.graph.complete(
                            next,
                            TaskOutcome::Err(TaskFailure::message("task payload missing")),
                            Duration::ZERO,
                        )?;
                        continue;
                    }
                };

                let spawn_handle = SpawnHandle {
                    tx: self.msg_tx.clone(),
                };
                self.work_tx
                    .send(WorkItem {
                        id: next,
                        task,
                        spawn_handle,
                    })
                    .map_err(|_| RuntimeError::DeadlockOrCycle(next))?;
                self.in_flight += 1;
            }

            if self.in_flight == 0 {
                if let Some(t) = target {
                    if !self.graph.is_complete(t) {
                        return Err(RuntimeError::DeadlockOrCycle(t));
                    }
                }
                self.prune_finished_tasks();
                return Ok(());
            }

            // Receive messages from worker threads.
            let msg = self
                .msg_rx
                .recv()
                .map_err(|_| RuntimeError::DeadlockOrCycle(target.unwrap_or(TaskId(0))))?;

            match msg {
                WorkerMessage::Completed {
                    id,
                    result,
                    exec_time,
                } => {
                    self.in_flight = self.in_flight.saturating_sub(1);
                    match result {
                        Ok(v) => self.graph.complete(id, TaskOutcome::Ok(v), exec_time)?,
                        Err(e) => self.graph.complete(id, TaskOutcome::Err(e), exec_time)?,
                    }
                }
                WorkerMessage::SpawnRequest {
                    meta,
                    task,
                    respond,
                } => {
                    match self.graph.spawn(meta) {
                        Ok(id) => {
                            if !self.graph.is_complete(id) {
                                self.tasks.insert(id, task);
                            }
                            let _ = respond.send(Ok(id));
                        }
                        Err(error) => {
                            let _ = respond.send(Err(error));
                        }
                    }
                    // Continue loop — the new task may be ready for dispatch.
                    // in_flight > 0 at this point (the spawning worker is still
                    // in-flight), so the in_flight == 0 deadlock check won't
                    // fire. The next dispatch iteration will pick up the new task.
                }
            }

            self.prune_finished_tasks();
        }
    }

    fn prune_finished_tasks(&mut self) {
        let finished_once: Vec<TaskId> = self
            .tasks
            .keys()
            .copied()
            .filter(|id| self.graph.is_complete(*id))
            .collect();
        for id in finished_once {
            self.tasks.remove(&id);
        }

        let finished_coop: Vec<TaskId> = self
            .coop_tasks
            .keys()
            .copied()
            .filter(|id| self.graph.is_complete(*id))
            .collect();
        for id in finished_coop {
            self.coop_tasks.remove(&id);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for StandardRuntime {
    fn drop(&mut self) {
        // Close the work channel to signal workers to exit.
        let (dummy_tx, _dummy_rx) = crossbeam_channel::unbounded::<WorkItem>();
        let old = std::mem::replace(&mut self.work_tx, dummy_tx);
        drop(old);
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

// Worker thread pool — not available in wasm

#[cfg(not(target_arch = "wasm32"))]
fn spawn_worker_threads(
    workers: usize,
    msg_tx: Sender<WorkerMessage>,
) -> (Sender<WorkItem>, Vec<JoinHandle<()>>) {
    let (work_tx, work_rx) = crossbeam_channel::unbounded::<WorkItem>();
    let mut threads = Vec::with_capacity(workers);
    for _ in 0..workers {
        let work_rx = work_rx.clone();
        let msg_tx = msg_tx.clone();
        threads.push(std::thread::spawn(move || {
            while let Ok(WorkItem {
                id,
                task,
                spawn_handle,
            }) = work_rx.recv()
            {
                let start = Instant::now();
                let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    task(&spawn_handle)
                })) {
                    Ok(result) => result,
                    Err(payload) => Err(task_panic_failure(payload)),
                };
                let exec_time = start.elapsed();
                if msg_tx
                    .send(WorkerMessage::Completed {
                        id,
                        result,
                        exec_time,
                    })
                    .is_err()
                {
                    break; // Main thread dropped msg_rx — exit worker.
                }
            }
        }));
    }
    (work_tx, threads)
}

/// 把任务 panic payload 转成既有调度层失败消息（TaskFailure::message），供
/// Embedded、协作任务与 Standard worker 共用同一语义。
fn task_panic_failure(payload: Box<dyn std::any::Any + Send>) -> TaskFailure {
    TaskFailure::message(format!(
        "task worker panicked: {}",
        panic_payload_text(payload)
    ))
}

/// 从 `catch_unwind` 的 payload 取出可读文本；只信任常见的 `&'static str` / `String`，
/// 其它类型（无法安全解释）统一给出 generic 文本，不向下转型未知数据。
fn panic_payload_text(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown panic payload".to_string()
    }
}
