//! `runtime::task_value` 测试 — RFC-024 §2.1/§2.2 与 #640 计划 §7。
//!
//! 条款门：LocalShared 与其 Weak 不满足 TaskSafe；只读 AtomicShared 可以跨任务，
//! 普通可变 Heap 图必须深隔离，不能由浅 get 冒充同步访问。

use crate::backends::common::ownership::{
    atomic_shared_control_block_counts, atomic_shared_downgrade, atomic_shared_drop,
    atomic_shared_dup, atomic_shared_get, atomic_shared_new, atomic_weak_control_block_counts,
    atomic_weak_drop, atomic_weak_upgrade, local_shared_downgrade, local_shared_drop,
    local_shared_new, local_weak_drop, set_heap_snapshot_hook, weak_dup,
};
use crate::backends::common::value::{
    AsyncState, AsyncValue, FunctionId, FunctionValue, OpaqueHandleValue, OpaquePtr, PtrKind,
    StructValue, TypeId, ValueType,
};
use crate::backends::common::{Handle, HeapValue, RuntimeValue};
use crate::backends::runtime::task_value::into_sync_value;
use crate::backends::ExecutorError;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::time::Duration;

fn snapshot(value: RuntimeValue) -> RuntimeValue {
    let payload =
        into_sync_value(value).unwrap_or_else(|error| panic!("任务值隔离必须成功: {error}"));
    payload
        .downcast_ref::<RuntimeValue>()
        .expect("into_sync_value 必须保留 RuntimeValue 类型")
        .clone()
}

fn function(env: Vec<RuntimeValue>) -> FunctionValue {
    FunctionValue {
        func_id: FunctionId(0),
        env,
    }
}

fn closure(env: Vec<RuntimeValue>) -> RuntimeValue {
    RuntimeValue::Function(Box::new(function(env)))
}

fn structure(
    fields: Handle,
    methods: Vec<FunctionValue>,
) -> RuntimeValue {
    let vtable = methods
        .into_iter()
        .enumerate()
        .map(|(index, function)| (format!("method_{index}"), function))
        .collect::<Vec<_>>();
    RuntimeValue::Struct(Box::new(StructValue {
        type_id: TypeId::STRUCT,
        fields,
        vtable: Arc::from(vtable),
    }))
}

fn async_value(state: AsyncState) -> RuntimeValue {
    RuntimeValue::Async(Box::new(AsyncValue {
        state: Box::new(state),
        value_type: ValueType::Void,
    }))
}

fn heap_items(value: &RuntimeValue) -> Vec<RuntimeValue> {
    let handle = match value {
        RuntimeValue::Tuple(handle) | RuntimeValue::Array(handle) | RuntimeValue::List(handle) => {
            handle
        }
        other => panic!("heap_items 需要 Tuple/Array/List，实际: {other:?}"),
    };
    match &*handle.lock() {
        HeapValue::Tuple(items) | HeapValue::Array(items) | HeapValue::List(items) => items.clone(),
        HeapValue::Dict(_) => panic!("heap_items 不接受 Dict"),
    }
}

fn push_list(
    handle: &Handle,
    value: RuntimeValue,
) {
    match &mut *handle.lock() {
        HeapValue::List(items) => items.push(value),
        other => panic!("push_list 需要 List，实际: {other:?}"),
    }
}

fn clear_two_node_cycle(root: &RuntimeValue) {
    let first = match root {
        RuntimeValue::List(handle) => handle.clone(),
        other => panic!("双节点环根必须是 List，实际: {other:?}"),
    };
    let items = heap_items(root);
    let second = match items.first().expect("双节点环根必须有第二节点") {
        RuntimeValue::List(handle) => handle.clone(),
        other => panic!("双节点环的第二节点必须是 List，实际: {other:?}"),
    };
    *first.lock() = HeapValue::List(Vec::new());
    *second.lock() = HeapValue::List(Vec::new());
}

fn assert_weak_arc_upgrade(
    isolated: &RuntimeValue,
    weak_index: usize,
    strong_index: usize,
    original: &Arc<RuntimeValue>,
) {
    let items = heap_items(isolated);
    let weak = match &items[weak_index] {
        RuntimeValue::Weak(weak) => weak,
        other => panic!("Weak 位置形状错误: {other:?}"),
    };
    let strong = match &items[strong_index] {
        RuntimeValue::Arc(strong) => strong,
        other => panic!("Arc 位置形状错误: {other:?}"),
    };
    let upgraded = weak.upgrade().expect("共享图中的活跃 Weak 必须可 upgrade");
    assert!(
        Arc::ptr_eq(strong, &upgraded),
        "Weak upgrade 必须与同图新 Arc 同身份"
    );
    assert!(!Arc::ptr_eq(strong, original), "共享图不得回指原 Arc 分配");
}

fn children(value: &RuntimeValue) -> Vec<RuntimeValue> {
    match value {
        RuntimeValue::Tuple(handle) | RuntimeValue::Array(handle) | RuntimeValue::List(handle) => {
            match &*handle.lock() {
                HeapValue::Tuple(items) | HeapValue::Array(items) | HeapValue::List(items) => {
                    items.clone()
                }
                HeapValue::Dict(_) => Vec::new(),
            }
        }
        RuntimeValue::Dict(handle) => match &*handle.lock() {
            HeapValue::Dict(map) => map
                .iter()
                .flat_map(|(key, value)| [key.clone(), value.clone()])
                .collect(),
            _ => Vec::new(),
        },
        RuntimeValue::Struct(value) => {
            let mut children = heap_items(&RuntimeValue::Tuple(value.fields.clone()));
            children.extend(
                value
                    .vtable
                    .iter()
                    .map(|(_, function)| closure(function.env.clone())),
            );
            children
        }
        RuntimeValue::Enum { payload, .. } => vec![payload.as_ref().clone()],
        RuntimeValue::Function(function) => function.env.clone(),
        RuntimeValue::Arc(inner) => vec![inner.as_ref().clone()],
        RuntimeValue::Weak(weak) => weak.upgrade().map(RuntimeValue::Arc).into_iter().collect(),
        RuntimeValue::Async(value) => match value.state.as_ref() {
            AsyncState::Ready(inner) | AsyncState::Error(inner) => vec![inner.as_ref().clone()],
            AsyncState::Pending(_) => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn any_value(
    root: &RuntimeValue,
    predicate: &mut dyn FnMut(&RuntimeValue) -> bool,
) -> bool {
    let mut pending = vec![root.clone()];
    let mut visited = HashSet::new();
    while let Some(value) = pending.pop() {
        if predicate(&value) {
            return true;
        }
        let identity = match &value {
            RuntimeValue::Tuple(handle)
            | RuntimeValue::Array(handle)
            | RuntimeValue::List(handle)
            | RuntimeValue::Dict(handle) => Some((0, handle.raw())),
            RuntimeValue::Arc(inner) => Some((1, Arc::as_ptr(inner) as usize)),
            _ => None,
        };
        if identity.is_some_and(|identity| !visited.insert(identity)) {
            continue;
        }
        pending.extend(children(&value));
    }
    false
}

fn local_rejection_cases(
    shared: &RuntimeValue
) -> (Vec<(&'static str, RuntimeValue)>, Arc<RuntimeValue>) {
    let atomic = Arc::new(shared.clone());
    let weak = RuntimeValue::Weak(Arc::downgrade(&atomic));
    let cases = vec![
        (
            "list",
            RuntimeValue::List(Handle::new(HeapValue::List(vec![shared.clone()]))),
        ),
        (
            "dict",
            RuntimeValue::Dict(Handle::new(HeapValue::Dict(HashMap::from([(
                RuntimeValue::Int(1),
                shared.clone(),
            )])))),
        ),
        (
            "struct fields",
            structure(
                Handle::new(HeapValue::Tuple(vec![shared.clone()])),
                Vec::new(),
            ),
        ),
        (
            "struct vtable",
            structure(
                Handle::new(HeapValue::Tuple(Vec::new())),
                vec![function(vec![shared.clone()])],
            ),
        ),
        (
            "enum",
            RuntimeValue::Enum {
                type_id: TypeId::OPTION,
                variant_id: 0,
                payload: Box::new(shared.clone()),
            },
        ),
        ("closure env", closure(vec![shared.clone()])),
        ("arc", RuntimeValue::Arc(Arc::new(shared.clone()))),
        ("atomic weak", weak),
        (
            "async ready",
            async_value(AsyncState::Ready(Box::new(shared.clone()))),
        ),
        (
            "async error",
            async_value(AsyncState::Error(Box::new(shared.clone()))),
        ),
    ];
    (cases, atomic)
}

fn mutable_list_cases(list: &Handle) -> (Vec<(&'static str, RuntimeValue)>, Arc<RuntimeValue>) {
    let value = || RuntimeValue::List(list.clone());
    let atomic = Arc::new(value());
    let weak = RuntimeValue::Weak(Arc::downgrade(&atomic));
    let cases = vec![
        ("list", value()),
        (
            "tuple",
            RuntimeValue::Tuple(Handle::new(HeapValue::Tuple(vec![value()]))),
        ),
        (
            "array",
            RuntimeValue::Array(Handle::new(HeapValue::Array(vec![value()]))),
        ),
        (
            "dict",
            RuntimeValue::Dict(Handle::new(HeapValue::Dict(HashMap::from([(
                RuntimeValue::Int(1),
                value(),
            )])))),
        ),
        (
            "dict key",
            RuntimeValue::Dict(Handle::new(HeapValue::Dict(HashMap::from([(
                value(),
                RuntimeValue::Int(1),
            )])))),
        ),
        (
            "struct fields",
            structure(Handle::new(HeapValue::Tuple(vec![value()])), Vec::new()),
        ),
        (
            "struct vtable",
            structure(
                Handle::new(HeapValue::Tuple(Vec::new())),
                vec![function(vec![value()])],
            ),
        ),
        (
            "enum",
            RuntimeValue::Enum {
                type_id: TypeId::OPTION,
                variant_id: 0,
                payload: Box::new(value()),
            },
        ),
        ("closure env", closure(vec![value()])),
        ("arc", RuntimeValue::Arc(Arc::new(value()))),
        (
            "atomic weak with strong owner",
            RuntimeValue::Tuple(Handle::new(HeapValue::Tuple(vec![
                RuntimeValue::Arc(atomic.clone()),
                weak,
            ]))),
        ),
        (
            "async ready",
            async_value(AsyncState::Ready(Box::new(value()))),
        ),
        (
            "async error",
            async_value(AsyncState::Error(Box::new(value()))),
        ),
    ];
    (cases, atomic)
}

fn spawn_cycle_snapshot(
    root: Handle,
    barrier: Arc<Barrier>,
    sender: std::sync::mpsc::Sender<Result<(), String>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let first = AtomicBool::new(false);
        set_heap_snapshot_hook(Some(Arc::new(move || {
            if !first.swap(true, Ordering::SeqCst) {
                barrier.wait();
            }
        })));
        let result = into_sync_value(RuntimeValue::List(root))
            .map_err(|error| error.to_string())
            .map(|payload| {
                let value = payload
                    .downcast_ref::<RuntimeValue>()
                    .expect("双根隔离结果必须是 RuntimeValue");
                clear_two_node_cycle(value);
            });
        set_heap_snapshot_hook(None);
        sender.send(result).expect("双根测试结果必须发送回主线程");
    })
}

#[test]
fn test_task_value_local_shared_rejected_before_sync_value() {
    // Arrange
    let shared = local_shared_new(RuntimeValue::Int(42));
    // Act
    let error = into_sync_value(shared.clone()).expect_err("LocalShared 不得进入 SyncValue");
    // Assert
    assert!(
        matches!(error, ExecutorError::Type(_, _)),
        "TaskSafe 违约必须是类型诊断"
    );
    assert!(
        error.to_string().contains("LocalShared"),
        "诊断必须指出 LocalShared: {error}"
    );
    local_shared_drop(&shared).expect("测试结束必须释放强句柄");
}

#[test]
fn test_task_value_nested_local_weak_rejected_recursively() {
    // Arrange
    let shared = local_shared_new(RuntimeValue::Int(42));
    let weak = local_shared_downgrade(&shared).expect("存活 LocalShared 必须可 downgrade");
    local_shared_drop(&shared).expect("测试准备必须释放强句柄");
    let nested = RuntimeValue::Enum {
        type_id: TypeId::OPTION,
        variant_id: 1,
        payload: Box::new(weak.clone()),
    };
    // Act
    let error = into_sync_value(nested).expect_err("嵌套 Weak 不得绕过 TaskSafe 检查");
    // Assert
    assert!(
        error.to_string().contains("payload"),
        "递归诊断必须携带值路径: {error}"
    );
    local_weak_drop(&weak).expect("测试结束必须释放 Weak");
}

#[test]
fn test_task_value_atomic_weak_cycle_preserves_new_identity() {
    // Arrange
    let value = RuntimeValue::Arc(Arc::new_cyclic(|weak| RuntimeValue::Weak(weak.clone())));
    // Act
    let isolated = snapshot(value);
    // Assert
    let outer = match &isolated {
        RuntimeValue::Arc(inner) => inner,
        other => panic!("原子环隔离后必须仍为 Arc，实际: {other:?}"),
    };
    let weak = match outer.as_ref() {
        RuntimeValue::Weak(weak) => weak,
        other => panic!("原子环内层必须仍为 Weak，实际: {other:?}"),
    };
    let upgraded = weak.upgrade().expect("隔离后的原子 Weak 必须指向新 Arc");
    assert!(
        Arc::ptr_eq(outer, &upgraded),
        "Weak 必须回指隔离后的 Arc，而非原 Arc"
    );
}

#[test]
fn test_task_value_weak_before_arc_preserves_upgrade_liveness() {
    // Arrange：Weak 先强制创建替代 Arc，后续强 Arc 必须复用同一存活分配。
    let owner = Arc::new(RuntimeValue::Int(42));
    let value = RuntimeValue::Tuple(Handle::new(HeapValue::Tuple(vec![
        RuntimeValue::Weak(Arc::downgrade(&owner)),
        RuntimeValue::Arc(owner.clone()),
    ])));

    // Act
    let isolated = snapshot(value);

    // Assert
    assert_weak_arc_upgrade(&isolated, 0, 1, &owner);
}

#[test]
fn test_task_value_arc_before_weak_preserves_upgrade_liveness() {
    // Arrange
    let owner = Arc::new(RuntimeValue::Int(42));
    let value = RuntimeValue::Tuple(Handle::new(HeapValue::Tuple(vec![
        RuntimeValue::Arc(owner.clone()),
        RuntimeValue::Weak(Arc::downgrade(&owner)),
    ])));

    // Act
    let isolated = snapshot(value);

    // Assert
    assert_weak_arc_upgrade(&isolated, 1, 0, &owner);
}

#[test]
fn test_task_value_root_live_weak_without_strong_owner_is_rejected() {
    // Arrange：root 只返回 Weak 时，没有可随任务值保存的强 Arc owner。
    let owner = Arc::new(RuntimeValue::Int(42));
    let weak = Arc::downgrade(&owner);

    // Act
    let error = into_sync_value(RuntimeValue::Weak(weak.clone()))
        .expect_err("无法保持 root live Weak 活性时必须明确诊断");

    // Assert
    assert!(
        error.to_string().contains("live Weak") && error.to_string().contains("strong"),
        "诊断必须说明 live Weak 缺少返回图中的强持有者: {error}"
    );
    assert!(
        weak.upgrade().is_some(),
        "被拒绝的输入仍由原 owner 保活，探针本身必须有效"
    );
}

#[test]
fn test_task_value_root_dead_weak_remains_expired() {
    // Arrange
    let owner = Arc::new(RuntimeValue::Int(42));
    let weak = Arc::downgrade(&owner);
    drop(owner);

    // Act
    let isolated = snapshot(RuntimeValue::Weak(weak));

    // Assert
    let RuntimeValue::Weak(weak) = isolated else {
        panic!("dead Weak 隔离后必须保持 Weak 形状");
    };
    assert!(
        weak.upgrade().is_none(),
        "原本 dead 的 Weak 不得被隔离过程复活"
    );
}

#[test]
fn test_task_value_function_environment_local_shared_rejected() {
    // Arrange
    let shared = local_shared_new(RuntimeValue::Int(42));
    let function = closure(vec![shared.clone()]);
    // Act
    let error = into_sync_value(function).expect_err("闭包环境不得偷运 LocalShared");
    // Assert
    assert!(
        error.to_string().contains("env[0]"),
        "任务捕获诊断必须定位到 env[0]: {error}"
    );
    local_shared_drop(&shared).expect("测试结束必须释放捕获句柄");
}

#[test]
fn test_task_value_local_shared_rejected_across_recursive_variant_matrix() {
    // Arrange
    let shared = local_shared_new(RuntimeValue::Int(42));
    let (cases, _atomic_owner) = local_rejection_cases(&shared);
    // Act
    let errors = cases
        .into_iter()
        .map(|(name, value)| {
            let error = into_sync_value(value).expect_err("每个递归变体都必须拒绝 LocalShared");
            (name, error.to_string())
        })
        .collect::<Vec<_>>();
    // Assert
    assert_eq!(errors.len(), 10, "递归拒绝矩阵必须覆盖 10 个真实变体位置");
    assert!(
        errors
            .iter()
            .all(|(_, message)| message.contains("LocalShared")),
        "每个变体诊断都必须指出 LocalShared: {errors:?}"
    );
    local_shared_drop(&shared).expect("矩阵测试结束必须释放 LocalShared");
}

#[test]
fn test_task_value_mutable_list_isolated_across_recursive_variant_matrix() {
    // Arrange
    let original = Handle::new(HeapValue::List(Vec::new()));
    let original_id = original.raw();
    let (cases, _atomic_owner) = mutable_list_cases(&original);
    // Act：每个快照完成后才向原 List 插入本快照从未见过的值。
    let results = cases.into_iter().enumerate().map(|(index, (name, value))| {
        let isolated = snapshot(value);
        let marker = 1000 + index as i64;
        push_list(&original, RuntimeValue::Int(marker));
        let original_has_marker = any_value(&RuntimeValue::List(original.clone()), &mut |value| matches!(value, RuntimeValue::Int(actual) if *actual == marker));
        let snapshot_has_marker = any_value(&isolated, &mut |value| matches!(value, RuntimeValue::Int(actual) if *actual == marker));
        let snapshot_aliases_original = any_value(&isolated, &mut |value| matches!(value, RuntimeValue::List(handle) if handle.raw() == original_id));
        (name, original_has_marker, snapshot_has_marker, snapshot_aliases_original)
    }).collect::<Vec<_>>();
    // Assert
    assert_eq!(results.len(), 13, "深隔离矩阵必须覆盖 13 个递归变体位置");
    assert!(
        results
            .iter()
            .all(|(_, original, snapshot, alias)| *original && !*snapshot && !*alias),
        "所有变体都必须与原 List 断开身份和后续突变: {results:?}"
    );
    *original.lock() = HeapValue::List(Vec::new());
}

#[test]
fn test_task_value_empty_list_after_check_local_insertion_is_not_shared() {
    // Arrange：空容器也必须先隔离，不能因当前没有元素而共享 Handle。
    let original = Handle::new(HeapValue::List(Vec::new()));
    let isolated = snapshot(RuntimeValue::List(original.clone()));
    let shared = local_shared_new(RuntimeValue::Int(42));
    // Act：隔离返回后才把 LocalShared 插入原空 List。
    push_list(&original, shared.clone());
    let snapshot_items = heap_items(&isolated);
    let original_items = heap_items(&RuntimeValue::List(original.clone()));
    // Assert
    assert_eq!(
        snapshot_items.len(),
        0,
        "after-check 插入不得出现在已装箱任务值中"
    );
    assert_eq!(original_items.len(), 1, "原空 List 的后续插入必须真实发生");
    assert!(
        matches!(&original_items[0], RuntimeValue::OpaqueHandle(_)),
        "插入探针必须是 LocalShared opaque 句柄"
    );
    local_shared_drop(&shared).expect("after-check 测试必须释放 LocalShared");
    *original.lock() = HeapValue::List(Vec::new());
}

#[test]
fn test_task_value_heap_cycle_snapshot_preserves_topology() {
    // Arrange
    let old_a = Handle::new(HeapValue::List(Vec::new()));
    let old_b = Handle::new(HeapValue::List(Vec::new()));
    push_list(&old_a, RuntimeValue::List(old_b.clone()));
    push_list(&old_b, RuntimeValue::List(old_a.clone()));
    // Act
    let isolated = snapshot(RuntimeValue::List(old_a.clone()));
    let new_a = match &isolated {
        RuntimeValue::List(handle) => handle.clone(),
        other => panic!("环根隔离后必须是 List，实际: {other:?}"),
    };
    let new_b = match heap_items(&isolated)
        .first()
        .expect("新环根必须指向第二节点")
    {
        RuntimeValue::List(handle) => handle.clone(),
        other => panic!("新环第二节点必须是 List，实际: {other:?}"),
    };
    let back = heap_items(&RuntimeValue::List(new_b.clone()));
    let back_id = match back.first().expect("新环第二节点必须回指根") {
        RuntimeValue::List(handle) => handle.raw(),
        other => panic!("新环回边必须是 List，实际: {other:?}"),
    };
    // Assert
    assert_ne!(new_a.raw(), old_a.raw(), "根 Handle 必须换成隔离分配");
    assert_ne!(new_b.raw(), old_b.raw(), "第二 Handle 必须换成隔离分配");
    assert_eq!(back_id, new_a.raw(), "A→B→A 的回边必须指向新根而非旧根");
    clear_two_node_cycle(&isolated);
    *old_a.lock() = HeapValue::List(Vec::new());
    *old_b.lock() = HeapValue::List(Vec::new());
}

#[test]
fn test_task_value_strong_arc_back_reference_rejected_without_original_alias() {
    // Arrange：Arc → List → 同一 Arc 的强回边无法由 new_cyclic 的弱占位安全表示。
    let list = Handle::new(HeapValue::List(Vec::new()));
    let owner = Arc::new(RuntimeValue::List(list.clone()));
    push_list(&list, RuntimeValue::Arc(owner.clone()));

    // Act
    let error = into_sync_value(RuntimeValue::Arc(owner.clone()))
        .expect_err("无法隔离的强 Arc 回边必须诊断，不得退回原别名");

    // Assert
    assert!(
        error.to_string().contains("strong Arc back-reference"),
        "诊断必须指出构造期强 Arc 回边: {error}"
    );
    *list.lock() = HeapValue::List(Vec::new());
}

#[test]
fn test_task_value_double_root_cycle_does_not_hold_parent_locks() {
    // Arrange：两个根分别按 A→B 与 B→A 进入；Barrier 在首个 Heap 快照点汇合。
    let old_a = Handle::new(HeapValue::List(Vec::new()));
    let old_b = Handle::new(HeapValue::List(Vec::new()));
    push_list(&old_a, RuntimeValue::List(old_b.clone()));
    push_list(&old_b, RuntimeValue::List(old_a.clone()));
    let barrier = Arc::new(Barrier::new(3));
    let (sender, receiver) = std::sync::mpsc::channel();
    // Act：若父 MutexGuard 存活到递归锁子节点，两线程会在 Barrier 后交叉死锁。
    let first = spawn_cycle_snapshot(old_a.clone(), barrier.clone(), sender.clone());
    let second = spawn_cycle_snapshot(old_b.clone(), barrier.clone(), sender.clone());
    barrier.wait();
    let first_result = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("双根 A→B/B→A 快照不得死锁（首个结果超时）");
    let second_result = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("双根 A→B/B→A 快照不得死锁（次个结果超时）");
    first.join().expect("A 根快照线程必须正常结束");
    second.join().expect("B 根快照线程必须正常结束");
    // Assert
    assert!(first_result.is_ok(), "A 根快照必须成功: {first_result:?}");
    assert!(second_result.is_ok(), "B 根快照必须成功: {second_result:?}");
    *old_a.lock() = HeapValue::List(Vec::new());
    *old_b.lock() = HeapValue::List(Vec::new());
}

#[test]
fn test_task_value_atomic_shared_read_only_payload_shares_control_block() {
    // Arrange
    let shared = atomic_shared_new(RuntimeValue::Int(42));

    // Act
    let isolated = snapshot(shared.clone());
    let counts = atomic_shared_control_block_counts(&shared);
    let original_value = atomic_shared_get(&shared).expect("原 AtomicShared 必须可读");
    let isolated_value = atomic_shared_get(&isolated).expect("任务内 AtomicShared 必须可读");

    // Assert
    assert_eq!(
        counts,
        Some((2, 0)),
        "任务捕获必须 dup 同一原子控制块而非复制载荷或别名 ID"
    );
    assert!(
        matches!(original_value, RuntimeValue::Int(42)),
        "原句柄必须保持可读"
    );
    assert!(
        matches!(isolated_value, RuntimeValue::Int(42)),
        "任务句柄必须读取同一载荷"
    );
    atomic_shared_drop(&isolated).expect("任务 AtomicShared 必须独立释放");
    atomic_shared_drop(&shared).expect("原 AtomicShared 必须独立释放");
}

#[test]
fn test_task_value_atomic_shared_read_only_aggregate_is_task_safe() {
    // Arrange
    let payload = RuntimeValue::Enum {
        type_id: TypeId::OPTION,
        variant_id: 0,
        payload: Box::new(RuntimeValue::String(Arc::from("read-only"))),
    };
    let shared = atomic_shared_new(payload);

    // Act
    let isolated = snapshot(shared.clone());
    let value = atomic_shared_get(&isolated).expect("只读聚合载荷必须可跨任务读取");

    // Assert
    assert!(
        matches!(value, RuntimeValue::Enum { type_id, variant_id: 0, .. } if type_id == TypeId::OPTION),
        "TaskSafe 必须递归接受只读聚合载荷"
    );
    atomic_shared_drop(&isolated).expect("任务聚合 AtomicShared 必须释放");
    atomic_shared_drop(&shared).expect("原聚合 AtomicShared 必须释放");
}

#[test]
fn test_task_value_atomic_weak_live_read_only_payload_preserves_weak_identity() {
    // Arrange
    let shared = atomic_shared_new(RuntimeValue::Int(42));
    let weak = atomic_shared_downgrade(&shared).expect("AtomicShared 必须可 downgrade");

    // Act
    let isolated = snapshot(weak.clone());
    let counts = atomic_weak_control_block_counts(&weak);
    let upgraded = atomic_weak_upgrade(&isolated).expect("任务内 Atomic Weak 必须可 upgrade");
    atomic_shared_drop(&shared).expect("upgrade 后必须允许释放原强句柄");

    // Assert
    assert_eq!(
        counts,
        Some((1, 2)),
        "任务捕获必须 dup 同一 Atomic Weak 控制块"
    );
    let strong = upgraded.expect("原强句柄存活时任务 Weak 必须升级为 Some");
    assert!(
        matches!(atomic_shared_get(&strong), Ok(RuntimeValue::Int(42))),
        "Weak 升级必须保活同一载荷"
    );
    atomic_shared_drop(&strong).expect("Weak 升级所得 AtomicShared 必须释放");
    atomic_weak_drop(&isolated).expect("任务 Atomic Weak 必须独立释放");
    atomic_weak_drop(&weak).expect("原 Atomic Weak 必须独立释放");
}

#[test]
fn test_task_value_atomic_weak_dead_payload_remains_none() {
    // Arrange
    let shared = atomic_shared_new(RuntimeValue::Int(42));
    let weak = atomic_shared_downgrade(&shared).expect("AtomicShared 必须可 downgrade");
    atomic_shared_drop(&shared).expect("准备 dead Weak 时必须释放最后强句柄");

    // Act
    let isolated = snapshot(weak.clone());
    let upgraded = atomic_weak_upgrade(&isolated).expect("dead Atomic Weak 隔离后必须可查询");

    // Assert
    assert!(upgraded.is_none(), "dead Atomic Weak 跨任务后不得复活");
    atomic_weak_drop(&isolated).expect("任务 dead Atomic Weak 必须释放");
    atomic_weak_drop(&weak).expect("原 dead Atomic Weak 必须释放");
}

#[test]
fn test_task_value_atomic_shared_mutable_containers_are_not_synchronized_by_shallow_get() {
    // Arrange
    let list = RuntimeValue::List(Handle::new(HeapValue::List(Vec::new())));
    let dict = RuntimeValue::Dict(Handle::new(HeapValue::Dict(HashMap::new())));
    let nested = RuntimeValue::Enum {
        type_id: TypeId::OPTION,
        variant_id: 0,
        payload: Box::new(list.clone()),
    };

    // Act
    let errors = [("list", list), ("dict", dict), ("nested", nested)].map(|(name, value)| {
        let shared = atomic_shared_new(value);
        let error = into_sync_value(shared.clone())
            .expect_err("普通可变 List/Dict 不得借 AtomicShared 浅 get 跨任务");
        atomic_shared_drop(&shared).expect("被拒绝的 AtomicShared 必须可释放");
        (name, error.to_string())
    });

    // Assert
    assert!(
        errors
            .iter()
            .all(|(_, message)| message.contains("read-only") && message.contains("synchronized")),
        "诊断必须说明载荷缺少只读或同步访问契约: {errors:?}"
    );
    assert!(
        errors[2].1.contains("payload"),
        "嵌套可变载荷诊断必须保留递归路径: {errors:?}"
    );
}

#[test]
fn test_task_value_atomic_shared_nested_local_payload_is_rejected() {
    // Arrange
    let local = local_shared_new(RuntimeValue::Int(42));
    let shared = atomic_shared_new(RuntimeValue::Enum {
        type_id: TypeId::OPTION,
        variant_id: 0,
        payload: Box::new(local.clone()),
    });

    // Act
    let error =
        into_sync_value(shared.clone()).expect_err("AtomicShared 不得递归偷运 LocalShared 载荷");

    // Assert
    assert!(
        error.to_string().contains("LocalShared"),
        "诊断必须指出 LocalShared: {error}"
    );
    assert!(
        error.to_string().contains("payload"),
        "诊断必须保留嵌套载荷路径: {error}"
    );
    atomic_shared_drop(&shared).expect("被拒绝的 AtomicShared 必须可释放");
    local_shared_drop(&local).expect("嵌套 LocalShared 必须由原持有者释放");
}

fn atomic_nested_family() -> (
    RuntimeValue,
    RuntimeValue,
    RuntimeValue,
    RuntimeValue,
    std::sync::Weak<RuntimeValue>,
) {
    let payload = Arc::new(RuntimeValue::Int(42));
    let observer = Arc::downgrade(&payload);
    let strong = atomic_shared_new(RuntimeValue::Arc(payload));
    let nested_strong = atomic_shared_dup(&strong).expect("测试准备必须 dup strong");
    let weak = atomic_shared_downgrade(&strong).expect("测试准备必须 downgrade");
    let nested_weak = weak_dup(&weak).expect("测试准备必须 dup Weak");
    (strong, nested_strong, weak, nested_weak, observer)
}

fn drop_atomic_nested_family(
    strong: RuntimeValue,
    nested_strong: RuntimeValue,
    weak: RuntimeValue,
    nested_weak: RuntimeValue,
    observer: std::sync::Weak<RuntimeValue>,
) {
    atomic_shared_drop(&strong).expect("原 strong 必须可释放");
    atomic_shared_drop(&nested_strong).expect("嵌套 strong 必须可释放");
    assert!(observer.upgrade().is_none(), "最终载荷 LIVE 必须为 0");
    atomic_weak_drop(&weak).expect("原 Weak 必须可释放");
    atomic_weak_drop(&nested_weak).expect("嵌套 Weak 必须可释放");
}

fn nested_atomic_payload(
    strong: &RuntimeValue,
    weak: &RuntimeValue,
    include_bad_node: bool,
) -> RuntimeValue {
    let mut items = vec![strong.clone(), weak.clone()];
    if include_bad_node {
        items.push(RuntimeValue::List(Handle::new(HeapValue::List(Vec::new()))));
    }
    RuntimeValue::Tuple(Handle::new(HeapValue::Tuple(items)))
}

#[test]
fn test_task_value_atomic_validation_success_preserves_nested_counts() {
    // Arrange
    let (strong, nested_strong, weak, nested_weak, observer) = atomic_nested_family();
    let outer = atomic_shared_new(nested_atomic_payload(&nested_strong, &nested_weak, false));
    let before = atomic_weak_control_block_counts(&weak);

    // Act
    let isolated = snapshot(outer.clone());
    let after = atomic_weak_control_block_counts(&weak);

    // Assert
    assert_eq!(before, Some((2, 2)), "测试准备计数必须精确");
    assert_eq!(after, before, "验证成功不得泄漏 nested Dup");
    atomic_shared_drop(&isolated).expect("任务 outer 必须可释放");
    atomic_shared_drop(&outer).expect("原 outer 必须可释放");
    drop_atomic_nested_family(strong, nested_strong, weak, nested_weak, observer);
}

#[test]
fn test_task_value_atomic_validation_failure_preserves_nested_counts() {
    // Arrange
    let (strong, nested_strong, weak, nested_weak, observer) = atomic_nested_family();
    let outer = atomic_shared_new(nested_atomic_payload(&nested_strong, &nested_weak, true));
    let before = atomic_weak_control_block_counts(&weak);

    // Act
    let error = into_sync_value(outer.clone()).expect_err("后续 List 节点必须拒绝");
    let after = atomic_weak_control_block_counts(&weak);

    // Assert
    assert!(
        error.to_string().contains("List"),
        "必须拒绝真正坏节点: {error}"
    );
    assert_eq!(after, before, "验证失败不得泄漏 nested Dup");
    atomic_shared_drop(&outer).expect("被拒绝的 outer 必须可释放");
    drop_atomic_nested_family(strong, nested_strong, weak, nested_weak, observer);
}

#[test]
fn test_task_value_atomic_partial_graph_failure_restores_prior_dup_counts() {
    // Arrange：合法 strong/Weak 排在坏节点之前，必须先创建快照句柄。
    let (strong, nested_strong, weak, nested_weak, observer) = atomic_nested_family();
    let bad = atomic_shared_new(RuntimeValue::List(Handle::new(HeapValue::List(Vec::new()))));
    let input = RuntimeValue::List(Handle::new(HeapValue::List(vec![
        strong.clone(),
        weak.clone(),
        bad.clone(),
    ])));
    let before = atomic_weak_control_block_counts(&weak);

    // Act
    let error = into_sync_value(input).expect_err("后续坏节点必须使整图失败");
    let after = atomic_weak_control_block_counts(&weak);

    // Assert
    assert!(
        error.to_string().contains("List"),
        "失败必须来自后续 List: {error}"
    );
    assert_eq!(
        after, before,
        "clear_partial_graph 必须回收先前 strong/Weak Dup"
    );
    atomic_shared_drop(&bad).expect("坏 outer 必须可释放");
    drop_atomic_nested_family(strong, nested_strong, weak, nested_weak, observer);
}

#[test]
fn test_task_value_atomic_read_only_recursive_matrix_is_accepted() {
    // Arrange
    let cases = vec![
        (
            "Tuple",
            RuntimeValue::Tuple(Handle::new(HeapValue::Tuple(vec![
                RuntimeValue::Int(1),
                RuntimeValue::String(Arc::from("read-only")),
            ]))),
        ),
        (
            "Array",
            RuntimeValue::Array(Handle::new(HeapValue::Array(vec![RuntimeValue::Enum {
                type_id: TypeId::OPTION,
                variant_id: 0,
                payload: Box::new(RuntimeValue::Int(2)),
            }]))),
        ),
        ("Function env", closure(vec![RuntimeValue::Int(3)])),
    ];

    // Act + Assert
    for (name, payload) in cases {
        let shared = atomic_shared_new(payload);
        let isolated = into_sync_value(shared.clone())
            .unwrap_or_else(|error| panic!("{name}: 递归只读载荷必须放行: {error}"));
        let value = isolated
            .downcast_ref::<RuntimeValue>()
            .expect("隔离结果必须保留 RuntimeValue")
            .clone();
        atomic_shared_drop(&value).expect("任务 outer 必须可释放");
        atomic_shared_drop(&shared).expect("原 outer 必须可释放");
    }
}

#[test]
fn test_task_value_atomic_unreadable_recursive_matrix_is_rejected() {
    // Arrange
    let mutable_list = || RuntimeValue::List(Handle::new(HeapValue::List(Vec::new())));
    let cases = vec![
        (
            "Struct",
            structure(Handle::new(HeapValue::Tuple(Vec::new())), Vec::new()),
        ),
        (
            "Async",
            async_value(AsyncState::Ready(Box::new(RuntimeValue::Int(1)))),
        ),
        (
            "Ptr",
            RuntimeValue::Ptr {
                kind: PtrKind::Const,
                address: 0,
                type_id: TypeId::OPTION,
            },
        ),
        (
            "unknown opaque",
            RuntimeValue::OpaqueHandle(Box::new(OpaqueHandleValue {
                type_name: "external.Unknown".to_string(),
                ptr: OpaquePtr(std::ptr::dangling_mut::<std::ffi::c_void>()),
            })),
        ),
        (
            "Tuple nested mutable",
            RuntimeValue::Tuple(Handle::new(HeapValue::Tuple(vec![mutable_list()]))),
        ),
        (
            "Array nested mutable",
            RuntimeValue::Array(Handle::new(HeapValue::Array(vec![mutable_list()]))),
        ),
        ("Function env nested mutable", closure(vec![mutable_list()])),
        (
            "Arc nested mutable",
            RuntimeValue::Arc(Arc::new(mutable_list())),
        ),
    ];

    // Act + Assert
    for (name, payload) in cases {
        let shared = atomic_shared_new(payload);
        let error =
            into_sync_value(shared.clone()).expect_err("所有无同步契约的递归路径都必须拒绝");
        assert!(
            error.to_string().contains("read-only") && error.to_string().contains("synchronized"),
            "{name}: 诊断必须说明只读/同步前提: {error}"
        );
        atomic_shared_drop(&shared).expect("被拒绝的 outer 必须可释放");
    }
}
