//! `LocalShared`/`AtomicShared`/`Weak` 的 RuntimeValue native 句柄存储。
//!
//! RuntimeValue 只携带不透明 ID；本地 `Rc`/`Weak` 位于 owner 线程的 TLS，
//! 原子 `Arc`/`Weak` 位于全局表。ID 分配不参与任何一种引用计数。

use super::atomic::{AtomicShared, AtomicWeak};
use super::local::{LocalShared, LocalWeak};
use crate::backends::common::heap::{Handle, HeapValue};
use crate::backends::common::value::{
    AsyncState, AsyncValue, FunctionValue, OpaqueHandleValue, OpaquePtr, StructValue,
};
use crate::backends::common::RuntimeValue;
use crate::backends::ExecutorError;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::thread::ThreadId;

const LOCAL_SHARED_TYPE: &str = "std.ownership.LocalShared";
const ATOMIC_SHARED_TYPE: &str = "std.ownership.AtomicShared";
const WEAK_TYPE: &str = "std.ownership.Weak";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandleKind {
    LocalStrong,
    LocalWeak,
    AtomicStrong,
    AtomicWeak,
}

impl HandleKind {
    fn type_name(self) -> &'static str {
        match self {
            HandleKind::LocalStrong => LOCAL_SHARED_TYPE,
            HandleKind::AtomicStrong => ATOMIC_SHARED_TYPE,
            HandleKind::LocalWeak | HandleKind::AtomicWeak => WEAK_TYPE,
        }
    }

    fn is_local(self) -> bool {
        matches!(self, HandleKind::LocalStrong | HandleKind::LocalWeak)
    }
}

#[derive(Debug, Clone, Copy)]
struct HandleOwner {
    thread: ThreadId,
    kind: HandleKind,
}

#[derive(Default)]
struct LocalHandleStore {
    strong: HashMap<usize, LocalShared<RuntimeValue>>,
    weak: HashMap<usize, LocalWeak<RuntimeValue>>,
}

#[derive(Default)]
struct AtomicHandleStore {
    strong: HashMap<usize, AtomicShared<RuntimeValue>>,
    weak: HashMap<usize, AtomicWeak<RuntimeValue>>,
}

impl Drop for LocalHandleStore {
    fn drop(&mut self) {
        let mut owners = owners();
        for id in self.strong.keys().chain(self.weak.keys()) {
            owners.remove(id);
        }
    }
}

thread_local! {
    static LOCAL_HANDLES: RefCell<LocalHandleStore> = RefCell::new(LocalHandleStore::default());
}

static NEXT_HANDLE_ID: AtomicUsize = AtomicUsize::new(1);
static HANDLE_OWNERS: LazyLock<Mutex<HashMap<usize, HandleOwner>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static ATOMIC_HANDLES: LazyLock<Mutex<AtomicHandleStore>> =
    LazyLock::new(|| Mutex::new(AtomicHandleStore::default()));

fn owners() -> std::sync::MutexGuard<'static, HashMap<usize, HandleOwner>> {
    HANDLE_OWNERS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn atomic_handles() -> std::sync::MutexGuard<'static, AtomicHandleStore> {
    ATOMIC_HANDLES
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn opaque_value(
    id: usize,
    kind: HandleKind,
) -> RuntimeValue {
    RuntimeValue::OpaqueHandle(Box::new(OpaqueHandleValue {
        type_name: kind.type_name().to_string(),
        ptr: OpaquePtr(id as *mut c_void),
    }))
}

fn register_handle(
    kind: HandleKind,
    insert: impl FnOnce(usize) -> Result<(), ExecutorError>,
    rollback: impl FnOnce(usize),
) -> RuntimeValue {
    let id = allocate_handle_id(&NEXT_HANDLE_ID)
        .unwrap_or_else(|error| panic!("ownership handle allocation is fatal: {error}"));
    if let Err(error) = insert(id) {
        panic!("ownership handle storage insertion failed: {error}");
    }
    let owner = HandleOwner {
        thread: std::thread::current().id(),
        kind,
    };
    if let Err(error) = insert_vacant(&mut owners(), id, owner) {
        rollback(id);
        panic!("ownership handle owner insertion failed: {error}");
    }
    opaque_value(id, kind)
}

pub(super) fn allocate_handle_id(next: &AtomicUsize) -> Result<usize, ExecutorError> {
    let mut current = next.load(Ordering::Relaxed);
    loop {
        let Some(incremented) = current.checked_add(1) else {
            return Err(ExecutorError::runtime_only(
                "ownership handle ID space exhausted",
            ));
        };
        match next.compare_exchange_weak(current, incremented, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => return Ok(current),
            Err(actual) => current = actual,
        }
    }
}

pub(super) fn insert_vacant<V>(
    storage: &mut HashMap<usize, V>,
    id: usize,
    value: V,
) -> Result<(), ExecutorError> {
    match storage.entry(id) {
        std::collections::hash_map::Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        std::collections::hash_map::Entry::Occupied(_) => Err(ExecutorError::runtime_only(
            format!("ownership handle ID {id} conflicts with a live entry"),
        )),
    }
}

fn wrong_shape(
    operation: &str,
    expected: &str,
    actual: &RuntimeValue,
) -> ExecutorError {
    ExecutorError::type_only(format!("{operation} expects {expected}, got {actual:?}"))
}

fn expect_handle(
    value: &RuntimeValue,
    kind: HandleKind,
    operation: &str,
) -> Result<usize, ExecutorError> {
    let RuntimeValue::OpaqueHandle(handle) = value else {
        return Err(wrong_shape(operation, kind.type_name(), value));
    };
    if handle.type_name != kind.type_name() {
        return Err(wrong_shape(operation, kind.type_name(), value));
    }
    let id = handle.ptr.0 as usize;
    let owner = owners().get(&id).copied().ok_or_else(|| {
        ExecutorError::runtime_only(format!(
            "{operation}: {} handle {id} is unknown or already released",
            kind.type_name()
        ))
    })?;
    if owner.kind != kind {
        return Err(wrong_shape(operation, kind.type_name(), value));
    }
    if kind.is_local() && owner.thread != std::thread::current().id() {
        return Err(ExecutorError::type_only(format!(
            "{operation}: {} handle {id} belongs to a different thread; \
             LocalShared and Weak are not TaskSafe",
            kind.type_name()
        )));
    }
    Ok(id)
}

fn inconsistent_store(
    operation: &str,
    id: usize,
) -> ExecutorError {
    ExecutorError::runtime_only(format!(
        "{operation}: ownership handle {id} has owner metadata but no storage entry"
    ))
}

fn drop_handle<T>(
    value: &RuntimeValue,
    kind: HandleKind,
    operation: &str,
    remove: impl FnOnce(usize) -> Option<T>,
) -> Result<RuntimeValue, ExecutorError> {
    let id = expect_handle(value, kind, operation)?;
    let removed = remove(id);
    if removed.is_none() {
        return Err(inconsistent_store(operation, id));
    }
    owners().remove(&id);
    Ok(RuntimeValue::Void)
}

fn with_strong<R>(
    value: &RuntimeValue,
    operation: &str,
    read: impl FnOnce(&LocalShared<RuntimeValue>) -> R,
) -> Result<R, ExecutorError> {
    let id = expect_handle(value, HandleKind::LocalStrong, operation)?;
    LOCAL_HANDLES.with(|store| {
        let store = store.borrow();
        let shared = store
            .strong
            .get(&id)
            .ok_or_else(|| inconsistent_store(operation, id))?;
        Ok(read(shared))
    })
}

fn with_weak<R>(
    value: &RuntimeValue,
    operation: &str,
    read: impl FnOnce(&LocalWeak<RuntimeValue>) -> R,
) -> Result<R, ExecutorError> {
    let id = expect_handle(value, HandleKind::LocalWeak, operation)?;
    LOCAL_HANDLES.with(|store| {
        let store = store.borrow();
        let weak = store
            .weak
            .get(&id)
            .ok_or_else(|| inconsistent_store(operation, id))?;
        Ok(read(weak))
    })
}

fn strong_value(shared: LocalShared<RuntimeValue>) -> RuntimeValue {
    register_handle(
        HandleKind::LocalStrong,
        |id| LOCAL_HANDLES.with(|store| insert_vacant(&mut store.borrow_mut().strong, id, shared)),
        |id| {
            LOCAL_HANDLES.with(|store| {
                store.borrow_mut().strong.remove(&id);
            });
        },
    )
}

fn weak_value(weak: LocalWeak<RuntimeValue>) -> RuntimeValue {
    register_handle(
        HandleKind::LocalWeak,
        |id| LOCAL_HANDLES.with(|store| insert_vacant(&mut store.borrow_mut().weak, id, weak)),
        |id| {
            LOCAL_HANDLES.with(|store| {
                store.borrow_mut().weak.remove(&id);
            });
        },
    )
}

pub(crate) fn local_shared_new(value: RuntimeValue) -> RuntimeValue {
    strong_value(LocalShared::new(value))
}

pub(crate) fn local_shared_dup(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    with_strong(value, "LocalShared.dup", LocalShared::dup).map(strong_value)
}

fn local_shared_read<R>(
    value: &RuntimeValue,
    operation: &str,
    read: impl FnOnce(&RuntimeValue) -> R,
) -> Result<R, ExecutorError> {
    let shared = with_strong(value, operation, LocalShared::dup)?;
    Ok(read(shared.get()))
}

/// 返回载荷的 owned 浅 Dup；List/Dict/Arc/Weak 保持同源，聚合字段递归 Dup。
pub(crate) fn local_shared_get(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    local_shared_read(value, "LocalShared.get", owned_dup)?
}

pub(crate) fn local_shared_drop(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    drop_handle(value, HandleKind::LocalStrong, "LocalShared.drop", |id| {
        LOCAL_HANDLES.with(|store| store.borrow_mut().strong.remove(&id))
    })
}

pub(crate) fn local_shared_downgrade(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    with_strong(value, "LocalShared.downgrade", LocalShared::downgrade).map(weak_value)
}

pub(crate) fn local_weak_dup(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    with_weak(value, "Weak.dup", LocalWeak::dup).map(weak_value)
}

pub(crate) fn local_weak_upgrade(
    value: &RuntimeValue
) -> Result<Option<RuntimeValue>, ExecutorError> {
    let upgraded = with_weak(value, "Weak.upgrade", LocalWeak::upgrade)?;
    Ok(upgraded.map(strong_value))
}

pub(crate) fn local_weak_drop(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    drop_handle(value, HandleKind::LocalWeak, "Weak.drop", |id| {
        LOCAL_HANDLES.with(|store| store.borrow_mut().weak.remove(&id))
    })
}

#[cfg(test)]
pub(crate) fn local_weak_control_block_counts(value: &RuntimeValue) -> Option<(usize, usize)> {
    let id = expect_handle(value, HandleKind::LocalWeak, "Weak.control_block_counts").ok()?;
    LOCAL_HANDLES.with(|store| {
        store
            .borrow()
            .weak
            .get(&id)
            .map(LocalWeak::control_block_counts)
    })
}

/// 观察当前线程本地句柄存储里的存活强/弱句柄数量（测试用）。
#[cfg(test)]
pub(crate) fn local_handle_counts() -> (usize, usize) {
    LOCAL_HANDLES.with(|store| {
        let store = store.borrow();
        (store.strong.len(), store.weak.len())
    })
}

fn with_atomic_strong<R>(
    value: &RuntimeValue,
    operation: &str,
    read: impl FnOnce(&AtomicShared<RuntimeValue>) -> R,
) -> Result<R, ExecutorError> {
    let id = expect_handle(value, HandleKind::AtomicStrong, operation)?;
    let store = atomic_handles();
    let shared = store
        .strong
        .get(&id)
        .ok_or_else(|| inconsistent_store(operation, id))?;
    Ok(read(shared))
}

fn with_atomic_weak<R>(
    value: &RuntimeValue,
    operation: &str,
    read: impl FnOnce(&AtomicWeak<RuntimeValue>) -> R,
) -> Result<R, ExecutorError> {
    let id = expect_handle(value, HandleKind::AtomicWeak, operation)?;
    let store = atomic_handles();
    let weak = store
        .weak
        .get(&id)
        .ok_or_else(|| inconsistent_store(operation, id))?;
    Ok(read(weak))
}

pub(super) fn atomic_shared_read<R>(
    value: &RuntimeValue,
    operation: &str,
    read: impl FnOnce(&RuntimeValue) -> R,
) -> Result<R, ExecutorError> {
    let shared = with_atomic_strong(value, operation, AtomicShared::dup)?;
    Ok(read(shared.get()))
}

fn atomic_strong_value(shared: AtomicShared<RuntimeValue>) -> RuntimeValue {
    register_handle(
        HandleKind::AtomicStrong,
        |id| insert_vacant(&mut atomic_handles().strong, id, shared),
        |id| {
            atomic_handles().strong.remove(&id);
        },
    )
}

fn atomic_weak_value(weak: AtomicWeak<RuntimeValue>) -> RuntimeValue {
    register_handle(
        HandleKind::AtomicWeak,
        |id| insert_vacant(&mut atomic_handles().weak, id, weak),
        |id| {
            atomic_handles().weak.remove(&id);
        },
    )
}

pub(crate) fn atomic_shared_new(value: RuntimeValue) -> RuntimeValue {
    atomic_strong_value(AtomicShared::new(value))
}

pub(crate) fn atomic_shared_dup(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    with_atomic_strong(value, "AtomicShared.dup", AtomicShared::dup).map(atomic_strong_value)
}

/// 返回载荷的 owned 浅 Dup；跨任务调用方必须先证明只读或同步访问。
pub(crate) fn atomic_shared_get(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    atomic_shared_read(value, "AtomicShared.get", owned_dup)?
}

pub(crate) fn atomic_shared_drop(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    drop_handle(value, HandleKind::AtomicStrong, "AtomicShared.drop", |id| {
        atomic_handles().strong.remove(&id)
    })
}

pub(crate) fn atomic_shared_downgrade(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    with_atomic_strong(value, "AtomicShared.downgrade", AtomicShared::downgrade)
        .map(atomic_weak_value)
}

pub(crate) fn atomic_weak_dup(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    with_atomic_weak(value, "Weak.dup", AtomicWeak::dup).map(atomic_weak_value)
}

pub(crate) fn atomic_weak_upgrade(
    value: &RuntimeValue
) -> Result<Option<RuntimeValue>, ExecutorError> {
    let weak = with_atomic_weak(value, "Weak.upgrade", AtomicWeak::dup)?;
    let upgraded = weak.upgrade();
    Ok(upgraded.map(atomic_strong_value))
}

pub(crate) fn atomic_weak_drop(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    drop_handle(value, HandleKind::AtomicWeak, "Weak.drop", |id| {
        atomic_handles().weak.remove(&id)
    })
}

#[derive(Default)]
struct OwnedDupState {
    duplicated: Vec<(RuntimeValue, HandleKind)>,
}

impl OwnedDupState {
    fn clear_on_error(self) {
        for (value, kind) in self.duplicated.into_iter().rev() {
            let result = match kind {
                HandleKind::LocalStrong => local_shared_drop(&value),
                HandleKind::LocalWeak => local_weak_drop(&value),
                HandleKind::AtomicStrong => atomic_shared_drop(&value),
                HandleKind::AtomicWeak => atomic_weak_drop(&value),
            };
            result.expect("fresh owned-Dup handles must remain droppable on error");
        }
    }
}

fn owned_dup(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    let mut state = OwnedDupState::default();
    let result = owned_dup_value(value, &mut state);
    if result.is_err() {
        state.clear_on_error();
    }
    result
}

fn owned_dup_value(
    value: &RuntimeValue,
    state: &mut OwnedDupState,
) -> Result<RuntimeValue, ExecutorError> {
    match value {
        RuntimeValue::OpaqueHandle(handle) if handle.type_name == LOCAL_SHARED_TYPE => {
            let duplicated = local_shared_dup(value)?;
            state
                .duplicated
                .push((duplicated.clone(), HandleKind::LocalStrong));
            Ok(duplicated)
        }
        RuntimeValue::OpaqueHandle(handle) if handle.type_name == ATOMIC_SHARED_TYPE => {
            let duplicated = atomic_shared_dup(value)?;
            state
                .duplicated
                .push((duplicated.clone(), HandleKind::AtomicStrong));
            Ok(duplicated)
        }
        RuntimeValue::OpaqueHandle(handle) if handle.type_name == WEAK_TYPE => {
            let kind = weak_handle_kind(value, "Weak.dup")?;
            let duplicated = match kind {
                HandleKind::LocalWeak => local_weak_dup(value)?,
                HandleKind::AtomicWeak => atomic_weak_dup(value)?,
                _ => unreachable!("weak_handle_kind only returns weak strategies"),
            };
            state.duplicated.push((duplicated.clone(), kind));
            Ok(duplicated)
        }
        RuntimeValue::OpaqueHandle(_) => Ok(value.clone()),
        RuntimeValue::Tuple(handle) | RuntimeValue::Array(handle) => {
            let aggregate = owned_dup_aggregate(handle, state)?;
            Ok(match aggregate {
                HeapValue::Tuple(_) => RuntimeValue::Tuple(Handle::new(aggregate)),
                HeapValue::Array(_) => RuntimeValue::Array(Handle::new(aggregate)),
                _ => unreachable!("aggregate Dup only returns Tuple or Array"),
            })
        }
        RuntimeValue::Struct(value) => {
            let fields = Handle::new(owned_dup_aggregate(&value.fields, state)?);
            let mut methods = Vec::with_capacity(value.vtable.len());
            for (name, function) in value.vtable.iter() {
                methods.push((name.clone(), owned_dup_function(function, state)?));
            }
            Ok(RuntimeValue::Struct(Box::new(StructValue {
                type_id: value.type_id,
                fields,
                vtable: std::sync::Arc::from(methods),
            })))
        }
        RuntimeValue::Enum {
            type_id,
            variant_id,
            payload,
        } => Ok(RuntimeValue::Enum {
            type_id: *type_id,
            variant_id: *variant_id,
            payload: Box::new(owned_dup_value(payload, state)?),
        }),
        RuntimeValue::Function(function) => Ok(RuntimeValue::Function(Box::new(
            owned_dup_function(function, state)?,
        ))),
        RuntimeValue::Async(value) => {
            let state_value = match value.state.as_ref() {
                AsyncState::Ready(inner) => {
                    AsyncState::Ready(Box::new(owned_dup_value(inner, state)?))
                }
                AsyncState::Error(inner) => {
                    AsyncState::Error(Box::new(owned_dup_value(inner, state)?))
                }
                AsyncState::Pending(id) => AsyncState::Pending(*id),
            };
            Ok(RuntimeValue::Async(Box::new(AsyncValue {
                state: Box::new(state_value),
                value_type: value.value_type.clone(),
            })))
        }
        RuntimeValue::List(_)
        | RuntimeValue::Dict(_)
        | RuntimeValue::Arc(_)
        | RuntimeValue::Weak(_)
        | RuntimeValue::Void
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

fn owned_dup_aggregate(
    handle: &Handle,
    state: &mut OwnedDupState,
) -> Result<HeapValue, ExecutorError> {
    match handle.lock().clone() {
        HeapValue::Tuple(items) => Ok(HeapValue::Tuple(owned_dup_items(items, state)?)),
        HeapValue::Array(items) => Ok(HeapValue::Array(owned_dup_items(items, state)?)),
        other => Err(ExecutorError::runtime_only(format!(
            "owned aggregate Dup expects Tuple or Array fields, got {other:?}"
        ))),
    }
}

fn owned_dup_items(
    items: Vec<RuntimeValue>,
    state: &mut OwnedDupState,
) -> Result<Vec<RuntimeValue>, ExecutorError> {
    items
        .into_iter()
        .map(|value| owned_dup_value(&value, state))
        .collect()
}

fn owned_dup_function(
    function: &FunctionValue,
    state: &mut OwnedDupState,
) -> Result<FunctionValue, ExecutorError> {
    Ok(FunctionValue {
        func_id: function.func_id,
        env: owned_dup_items(function.env.clone(), state)?,
    })
}

#[cfg(test)]
pub(crate) fn atomic_shared_control_block_counts(value: &RuntimeValue) -> Option<(usize, usize)> {
    with_atomic_strong(
        value,
        "AtomicShared.control_block_counts",
        AtomicShared::control_block_counts,
    )
    .ok()
}

#[cfg(test)]
pub(crate) fn atomic_weak_control_block_counts(value: &RuntimeValue) -> Option<(usize, usize)> {
    with_atomic_weak(
        value,
        "Weak.control_block_counts",
        AtomicWeak::control_block_counts,
    )
    .ok()
}

fn weak_handle_kind(
    value: &RuntimeValue,
    operation: &str,
) -> Result<HandleKind, ExecutorError> {
    let RuntimeValue::OpaqueHandle(handle) = value else {
        return Err(wrong_shape(operation, WEAK_TYPE, value));
    };
    if handle.type_name != WEAK_TYPE {
        return Err(wrong_shape(operation, WEAK_TYPE, value));
    }
    let id = handle.ptr.0 as usize;
    let kind = owners()
        .get(&id)
        .copied()
        .map(|owner| owner.kind)
        .ok_or_else(|| {
            ExecutorError::runtime_only(format!(
                "{operation}: {WEAK_TYPE} handle {id} is unknown or already released"
            ))
        })?;
    if !matches!(kind, HandleKind::LocalWeak | HandleKind::AtomicWeak) {
        return Err(wrong_shape(operation, WEAK_TYPE, value));
    }
    expect_handle(value, kind, operation)?;
    Ok(kind)
}

pub(crate) fn weak_dup(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    match weak_handle_kind(value, "Weak.dup")? {
        HandleKind::LocalWeak => local_weak_dup(value),
        HandleKind::AtomicWeak => atomic_weak_dup(value),
        _ => unreachable!("weak_handle_kind only returns weak strategies"),
    }
}

pub(crate) fn weak_upgrade(value: &RuntimeValue) -> Result<Option<RuntimeValue>, ExecutorError> {
    match weak_handle_kind(value, "Weak.upgrade")? {
        HandleKind::LocalWeak => local_weak_upgrade(value),
        HandleKind::AtomicWeak => atomic_weak_upgrade(value),
        _ => unreachable!("weak_handle_kind only returns weak strategies"),
    }
}

pub(crate) fn weak_drop(value: &RuntimeValue) -> Result<RuntimeValue, ExecutorError> {
    match weak_handle_kind(value, "Weak.drop")? {
        HandleKind::LocalWeak => local_weak_drop(value),
        HandleKind::AtomicWeak => atomic_weak_drop(value),
        _ => unreachable!("weak_handle_kind only returns weak strategies"),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AtomicOwnershipKind {
    Strong,
    Weak,
}

pub(super) fn atomic_ownership_kind(handle: &OpaqueHandleValue) -> Option<AtomicOwnershipKind> {
    if handle.type_name == ATOMIC_SHARED_TYPE {
        return Some(AtomicOwnershipKind::Strong);
    }
    if handle.type_name != WEAK_TYPE {
        return None;
    }
    let id = handle.ptr.0 as usize;
    owners()
        .get(&id)
        .filter(|owner| matches!(owner.kind, HandleKind::AtomicWeak))
        .map(|_| AtomicOwnershipKind::Weak)
}

pub(super) fn is_local_ownership_type(type_name: &str) -> bool {
    matches!(type_name, LOCAL_SHARED_TYPE | WEAK_TYPE)
}
