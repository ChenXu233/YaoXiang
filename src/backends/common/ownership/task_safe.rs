//! 共享句柄的任务边界防护与任务值深隔离快照。

use super::native::{
    atomic_ownership_kind, atomic_shared_drop, atomic_shared_dup, atomic_shared_read,
    atomic_weak_drop, atomic_weak_dup, atomic_weak_upgrade, is_local_ownership_type,
    AtomicOwnershipKind,
};
use crate::backends::common::heap::{Handle, HeapValue};
use crate::backends::common::value::{AsyncState, AsyncValue, FunctionValue, RuntimeValue};
use crate::backends::ExecutorError;
#[cfg(test)]
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[cfg(test)]
type HeapSnapshotHook = Arc<dyn Fn() + Send + Sync>;

#[cfg(test)]
thread_local! {
    static HEAP_SNAPSHOT_HOOK: RefCell<Option<HeapSnapshotHook>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn set_heap_snapshot_hook(hook: Option<HeapSnapshotHook>) {
    HEAP_SNAPSHOT_HOOK.with(|current| *current.borrow_mut() = hook);
}

#[cfg(test)]
fn run_heap_snapshot_hook() {
    HEAP_SNAPSHOT_HOOK.with(|current| {
        if let Some(hook) = current.borrow().as_ref() {
            hook();
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum VisitIdentity {
    Heap(usize),
    Arc(usize),
    Atomic(usize),
}

struct AtomicSnapshotHandle {
    value: RuntimeValue,
    kind: AtomicOwnershipKind,
}

enum SnapshotNode {
    Heap(Handle),
    Arc(ArcSnapshot),
}

struct ArcSnapshot {
    weak: std::sync::Weak<RuntimeValue>,
    keepalive: Option<Arc<RuntimeValue>>,
}

#[derive(Default)]
struct SnapshotState {
    nodes: HashMap<VisitIdentity, SnapshotNode>,
    live_weak_edges: Vec<std::sync::Weak<RuntimeValue>>,
    atomic_handles: Vec<AtomicSnapshotHandle>,
    read_only_nodes: HashSet<VisitIdentity>,
}

impl SnapshotState {
    fn clear_partial_graph(&mut self) {
        for handle in self.atomic_handles.drain(..) {
            let result = match handle.kind {
                AtomicOwnershipKind::Strong => atomic_shared_drop(&handle.value),
                AtomicOwnershipKind::Weak => atomic_weak_drop(&handle.value),
            };
            result.expect("fresh atomic task-snapshot handles must remain droppable");
        }
        for node in self.nodes.values() {
            if let SnapshotNode::Heap(handle) = node {
                let mut guard = handle.lock();
                let empty = empty_heap_value(&guard);
                *guard = empty;
            }
        }
    }

    fn validate_weak_liveness(&mut self) -> Result<(), ExecutorError> {
        for node in self.nodes.values_mut() {
            if let SnapshotNode::Arc(node) = node {
                node.keepalive = None;
            }
        }
        if let Some(index) = self
            .live_weak_edges
            .iter()
            .position(|weak| weak.upgrade().is_none())
        {
            return Err(ExecutorError::type_only(format!(
                "live Weak edge {index} lost all strong owners during task snapshot finalization; \
                 refusing to return an expired replacement"
            )));
        }
        Ok(())
    }
}

/// 深隔离普通可变值，并 dup 具有只读载荷的 AtomicShared/Weak。
///
/// C1A/D1 必须把返回图交给任务，不得在调用后继续发送原 Handle 图。环与共享
/// 节点按旧分配身份映射到新分配；每个 Heap 节点只在锁内取浅快照，递归前释放锁。
pub(crate) fn isolate_task_value(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    let mut state = SnapshotState::default();
    let snapshot = match isolate_value(value, "$", &mut state) {
        Ok(snapshot) => snapshot,
        Err(error) => {
            state.clear_partial_graph();
            return Err(error);
        }
    };
    if let Err(error) = state.validate_weak_liveness() {
        state.clear_partial_graph();
        return Err(error);
    }
    Ok(snapshot)
}

fn isolate_value(
    value: &RuntimeValue,
    path: &str,
    state: &mut SnapshotState,
) -> Result<RuntimeValue, ExecutorError> {
    match value {
        RuntimeValue::Ref { .. } => Err(local_only_error(path, "borrowed location")),
        RuntimeValue::OpaqueHandle(handle) => {
            if let Some(kind) = atomic_ownership_kind(handle) {
                return isolate_atomic_handle(value, kind, path, state);
            }
            if is_local_ownership_type(&handle.type_name) {
                return Err(local_only_error(path, &handle.type_name));
            }
            Ok(value.clone())
        }
        RuntimeValue::Tuple(handle) => isolate_heap(handle, path, state).map(RuntimeValue::Tuple),
        RuntimeValue::Array(handle) => isolate_heap(handle, path, state).map(RuntimeValue::Array),
        RuntimeValue::List(handle) => isolate_heap(handle, path, state).map(RuntimeValue::List),
        RuntimeValue::Dict(handle) => isolate_heap(handle, path, state).map(RuntimeValue::Dict),
        RuntimeValue::Struct(value) => {
            let fields = isolate_heap(&value.fields, &format!("{path}.fields"), state)?;
            let mut methods = Vec::with_capacity(value.vtable.len());
            for (index, (name, function)) in value.vtable.iter().enumerate() {
                let function =
                    isolate_function(function, &format!("{path}.vtable[{index}]"), state)?;
                methods.push((name.clone(), function));
            }
            Ok(RuntimeValue::Struct(Box::new(
                crate::backends::common::value::StructValue {
                    type_id: value.type_id,
                    fields,
                    vtable: Arc::from(methods),
                },
            )))
        }
        RuntimeValue::Enum {
            type_id,
            variant_id,
            payload,
        } => Ok(RuntimeValue::Enum {
            type_id: *type_id,
            variant_id: *variant_id,
            payload: Box::new(isolate_value(payload, &format!("{path}.payload"), state)?),
        }),
        RuntimeValue::Function(function) => Ok(RuntimeValue::Function(Box::new(isolate_function(
            function, path, state,
        )?))),
        RuntimeValue::Arc(inner) => isolate_arc(inner, path, state).map(RuntimeValue::Arc),
        RuntimeValue::Weak(weak) => isolate_weak(weak, path, state),
        RuntimeValue::Async(value) => {
            let state_value = match value.state.as_ref() {
                AsyncState::Ready(inner) => AsyncState::Ready(Box::new(isolate_value(
                    inner,
                    &format!("{path}.state"),
                    state,
                )?)),
                AsyncState::Error(inner) => AsyncState::Error(Box::new(isolate_value(
                    inner,
                    &format!("{path}.state"),
                    state,
                )?)),
                AsyncState::Pending(id) => AsyncState::Pending(*id),
            };
            Ok(RuntimeValue::Async(Box::new(AsyncValue {
                state: Box::new(state_value),
                value_type: value.value_type.clone(),
            })))
        }
        RuntimeValue::Void
        | RuntimeValue::Bool(_)
        | RuntimeValue::Int(_)
        | RuntimeValue::Float(_)
        | RuntimeValue::Char(_)
        | RuntimeValue::String(_)
        | RuntimeValue::Bytes(_)
        | RuntimeValue::Range(_)
        | RuntimeValue::NativeFunction(_)
        | RuntimeValue::Ptr { .. } => Ok(value.clone()),
    }
}

fn isolate_function(
    function: &FunctionValue,
    path: &str,
    state: &mut SnapshotState,
) -> Result<FunctionValue, ExecutorError> {
    let mut env = Vec::with_capacity(function.env.len());
    for (index, value) in function.env.iter().enumerate() {
        env.push(isolate_value(
            value,
            &format!("{path}.env[{index}]"),
            state,
        )?);
    }
    Ok(FunctionValue {
        func_id: function.func_id,
        env,
    })
}

fn isolate_heap(
    handle: &Handle,
    path: &str,
    state: &mut SnapshotState,
) -> Result<Handle, ExecutorError> {
    let identity = VisitIdentity::Heap(handle.raw());
    if let Some(SnapshotNode::Heap(existing)) = state.nodes.get(&identity) {
        return Ok(existing.clone());
    }
    let snapshot = handle.lock().clone();
    #[cfg(test)]
    run_heap_snapshot_hook();
    let replacement = Handle::new(empty_heap_value(&snapshot));
    state
        .nodes
        .insert(identity, SnapshotNode::Heap(replacement.clone()));
    let isolated = match snapshot {
        HeapValue::Tuple(items) => HeapValue::Tuple(isolate_items(items, path, state)?),
        HeapValue::Array(items) => HeapValue::Array(isolate_items(items, path, state)?),
        HeapValue::List(items) => HeapValue::List(isolate_items(items, path, state)?),
        HeapValue::Dict(map) => {
            let mut isolated = HashMap::with_capacity(map.len());
            for (index, (key, value)) in map.into_iter().enumerate() {
                let key = isolate_value(&key, &format!("{path}.key[{index}]"), state)?;
                let value = isolate_value(&value, &format!("{path}.value[{index}]"), state)?;
                isolated.insert(key, value);
            }
            HeapValue::Dict(isolated)
        }
    };
    *replacement.lock() = isolated;
    Ok(replacement)
}

fn isolate_items(
    items: Vec<RuntimeValue>,
    path: &str,
    state: &mut SnapshotState,
) -> Result<Vec<RuntimeValue>, ExecutorError> {
    let mut isolated = Vec::with_capacity(items.len());
    for (index, value) in items.into_iter().enumerate() {
        isolated.push(isolate_value(&value, &format!("{path}[{index}]"), state)?);
    }
    Ok(isolated)
}

fn empty_heap_value(value: &HeapValue) -> HeapValue {
    match value {
        HeapValue::Tuple(_) => HeapValue::Tuple(Vec::new()),
        HeapValue::Array(_) => HeapValue::Array(Vec::new()),
        HeapValue::List(_) => HeapValue::List(Vec::new()),
        HeapValue::Dict(_) => HeapValue::Dict(HashMap::new()),
    }
}

fn isolate_arc(
    inner: &Arc<RuntimeValue>,
    path: &str,
    state: &mut SnapshotState,
) -> Result<Arc<RuntimeValue>, ExecutorError> {
    let identity = VisitIdentity::Arc(Arc::as_ptr(inner) as usize);
    if let Some(SnapshotNode::Arc(existing)) = state.nodes.get(&identity) {
        if let Some(keepalive) = &existing.keepalive {
            return Ok(keepalive.clone());
        }
        return existing.weak.upgrade().ok_or_else(|| {
            ExecutorError::type_only(format!(
                "{path}: a cyclic strong Arc back-reference cannot be isolated during construction; refusing to retain the original alias"
            ))
        });
    }
    let mut failure = None;
    let replacement = Arc::new_cyclic(|new_weak| {
        state.nodes.insert(
            identity,
            SnapshotNode::Arc(ArcSnapshot {
                weak: new_weak.clone(),
                keepalive: None,
            }),
        );
        match isolate_value(inner, path, state) {
            Ok(value) => value,
            Err(error) => {
                failure = Some(error);
                RuntimeValue::Void
            }
        }
    });
    if let Some(error) = failure {
        return Err(error);
    }
    let Some(SnapshotNode::Arc(entry)) = state.nodes.get_mut(&identity) else {
        return Err(ExecutorError::runtime_only(
            "Arc snapshot registration missing after construction",
        ));
    };
    entry.keepalive = Some(replacement.clone());
    Ok(replacement)
}

fn isolate_weak(
    weak: &std::sync::Weak<RuntimeValue>,
    path: &str,
    state: &mut SnapshotState,
) -> Result<RuntimeValue, ExecutorError> {
    let identity = VisitIdentity::Arc(weak.as_ptr() as usize);
    let existing = match state.nodes.get(&identity) {
        Some(SnapshotNode::Arc(existing)) => Some(existing.weak.clone()),
        _ => None,
    };
    if let Some(existing) = existing {
        return Ok(track_live_weak(state, existing));
    }
    let Some(inner) = weak.upgrade() else {
        return Ok(RuntimeValue::Weak(std::sync::Weak::new()));
    };
    let replacement = isolate_arc(&inner, path, state)?;
    Ok(track_live_weak(state, Arc::downgrade(&replacement)))
}

fn track_live_weak(
    state: &mut SnapshotState,
    weak: std::sync::Weak<RuntimeValue>,
) -> RuntimeValue {
    state.live_weak_edges.push(weak.clone());
    RuntimeValue::Weak(weak)
}

fn local_only_error(
    path: &str,
    type_name: &str,
) -> ExecutorError {
    ExecutorError::type_only(format!(
        "{path}: {type_name} is local-only and not TaskSafe; it cannot enter SyncValue or cross a task boundary"
    ))
}

fn atomic_access_error(
    path: &str,
    payload: &str,
) -> ExecutorError {
    ExecutorError::type_only(format!(
        "{path}: AtomicShared payload {payload} has no read-only or synchronized access contract; shallow get cannot cross a task boundary"
    ))
}

fn isolate_atomic_handle(
    value: &RuntimeValue,
    kind: AtomicOwnershipKind,
    path: &str,
    state: &mut SnapshotState,
) -> Result<RuntimeValue, ExecutorError> {
    validate_atomic_handle(value, kind, path, state)?;
    let duplicated = match kind {
        AtomicOwnershipKind::Strong => atomic_shared_dup(value)?,
        AtomicOwnershipKind::Weak => atomic_weak_dup(value)?,
    };
    state.atomic_handles.push(AtomicSnapshotHandle {
        value: duplicated.clone(),
        kind,
    });
    Ok(duplicated)
}

fn validate_atomic_handle(
    value: &RuntimeValue,
    kind: AtomicOwnershipKind,
    path: &str,
    state: &mut SnapshotState,
) -> Result<(), ExecutorError> {
    let RuntimeValue::OpaqueHandle(handle) = value else {
        return Err(ExecutorError::runtime_only(
            "atomic ownership validation requires an opaque handle",
        ));
    };
    let identity = VisitIdentity::Atomic(handle.ptr.0 as usize);
    if !state.read_only_nodes.insert(identity) {
        return Ok(());
    }
    match kind {
        AtomicOwnershipKind::Strong => {
            atomic_shared_read(value, "AtomicShared.task_validation", |payload| {
                validate_atomic_read_only(payload, path, state)
            })?
        }
        AtomicOwnershipKind::Weak => {
            let Some(strong) = atomic_weak_upgrade(value)? else {
                return Ok(());
            };
            let validation =
                validate_atomic_handle(&strong, AtomicOwnershipKind::Strong, path, state);
            let released = atomic_shared_drop(&strong);
            match (validation, released) {
                (Err(error), _) => Err(error),
                (Ok(()), Err(error)) => Err(error),
                (Ok(()), Ok(_)) => Ok(()),
            }
        }
    }
}

fn validate_atomic_read_only(
    value: &RuntimeValue,
    path: &str,
    state: &mut SnapshotState,
) -> Result<(), ExecutorError> {
    match value {
        RuntimeValue::OpaqueHandle(handle) => {
            if let Some(kind) = atomic_ownership_kind(handle) {
                return validate_atomic_handle(value, kind, path, state);
            }
            if is_local_ownership_type(&handle.type_name) {
                return Err(local_only_error(path, &handle.type_name));
            }
            Err(atomic_access_error(path, &handle.type_name))
        }
        RuntimeValue::Tuple(handle) | RuntimeValue::Array(handle) => {
            let identity = VisitIdentity::Heap(handle.raw());
            if !state.read_only_nodes.insert(identity) {
                return Ok(());
            }
            let items = match &*handle.lock() {
                HeapValue::Tuple(items) | HeapValue::Array(items) => items.clone(),
                other => {
                    return Err(ExecutorError::runtime_only(format!(
                        "{path}: immutable aggregate has mismatched heap payload {other:?}"
                    )))
                }
            };
            validate_atomic_items(items, path, state)
        }
        RuntimeValue::List(_) => Err(atomic_access_error(path, "List")),
        RuntimeValue::Dict(_) => Err(atomic_access_error(path, "Dict")),
        RuntimeValue::Struct(_) => Err(atomic_access_error(path, "Struct")),
        RuntimeValue::Enum { payload, .. } => {
            validate_atomic_read_only(payload, &format!("{path}.payload"), state)
        }
        RuntimeValue::Function(function) => {
            for (index, value) in function.env.iter().enumerate() {
                validate_atomic_read_only(value, &format!("{path}.env[{index}]"), state)?;
            }
            Ok(())
        }
        RuntimeValue::Arc(inner) => {
            let identity = VisitIdentity::Arc(Arc::as_ptr(inner) as usize);
            if !state.read_only_nodes.insert(identity) {
                return Ok(());
            }
            validate_atomic_read_only(inner, path, state)
        }
        RuntimeValue::Weak(weak) => {
            let identity = VisitIdentity::Arc(weak.as_ptr() as usize);
            if !state.read_only_nodes.insert(identity) {
                return Ok(());
            }
            if let Some(inner) = weak.upgrade() {
                validate_atomic_read_only(&inner, path, state)?;
            }
            Ok(())
        }
        RuntimeValue::Async(_) => Err(atomic_access_error(path, "Async")),
        RuntimeValue::Ref { .. } => Err(atomic_access_error(path, "borrowed location")),
        RuntimeValue::Ptr { .. } => Err(atomic_access_error(path, "Ptr")),
        RuntimeValue::Void
        | RuntimeValue::Bool(_)
        | RuntimeValue::Int(_)
        | RuntimeValue::Float(_)
        | RuntimeValue::Char(_)
        | RuntimeValue::String(_)
        | RuntimeValue::Bytes(_)
        | RuntimeValue::Range(_)
        | RuntimeValue::NativeFunction(_) => Ok(()),
    }
}

fn validate_atomic_items(
    items: Vec<RuntimeValue>,
    path: &str,
    state: &mut SnapshotState,
) -> Result<(), ExecutorError> {
    for (index, value) in items.into_iter().enumerate() {
        validate_atomic_read_only(&value, &format!("{path}[{index}]"), state)?;
    }
    Ok(())
}
