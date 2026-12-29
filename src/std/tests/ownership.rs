//! `std.ownership` native ABI 测试 — RFC-009 §3.2/§3.3、RFC-024 §2。
//!
//! 条款门：LocalShared 使用本地非原子共享，AtomicShared 使用原子共享；Weak upgrade
//! 返回 Some/None，控制块存活到最后 Weak 消失。生产端与 FFI 消费端均由
//! `FfiRegistry::with_std` 直驱，不手工构造注册表条目。

use crate::backends::common::ownership::{
    atomic_shared_control_block_counts, atomic_weak_control_block_counts,
    local_weak_control_block_counts, set_atomic_upgrade_hook, AtomicUpgradeHookPoint,
};
use crate::backends::common::value::{
    AsyncState, AsyncValue, FunctionId, FunctionValue, OpaqueHandleValue, OpaquePtr, StructValue,
    TypeId, ValueType,
};
use crate::backends::common::{Heap, HeapValue, RuntimeValue};
use crate::backends::interpreter::ffi::FfiRegistry;
use crate::backends::ExecutorError;
use crate::std::{NativeContext, StdModule};
use std::collections::HashMap;
use std::sync::{Arc, Barrier};
use std::time::Duration;

fn call(
    name: &str,
    args: &[RuntimeValue],
) -> Result<RuntimeValue, ExecutorError> {
    let registry = FfiRegistry::with_std();
    let mut heap = Heap::new();
    let mut context = NativeContext::new(&mut heap);
    registry.call(name, args, &mut context)
}

fn call_ok(
    name: &str,
    args: &[RuntimeValue],
) -> RuntimeValue {
    call(name, args).unwrap_or_else(|error| panic!("{name} 必须成功，实际: {error}"))
}

#[derive(Clone, Copy)]
enum SharedFlavor {
    Local,
    Atomic,
}

impl SharedFlavor {
    fn call(
        self,
        operation: &str,
    ) -> String {
        let ty = match self {
            Self::Local => "LocalShared",
            Self::Atomic => "AtomicShared",
        };
        format!("std.ownership.{ty}.{operation}")
    }

    fn weak_counts(
        self,
        weak: &RuntimeValue,
    ) -> Option<(usize, usize)> {
        match self {
            Self::Local => local_weak_control_block_counts(weak),
            Self::Atomic => atomic_weak_control_block_counts(weak),
        }
    }
}

fn function_value(env: Vec<RuntimeValue>) -> FunctionValue {
    FunctionValue {
        func_id: FunctionId(0),
        env,
    }
}

fn pair_items(items: Vec<RuntimeValue>) -> (RuntimeValue, RuntimeValue) {
    let mut items = items.into_iter();
    let strong = items.next().expect("嵌套测试必须含 strong");
    let weak = items.next().expect("嵌套测试必须含 Weak");
    assert!(items.next().is_none(), "嵌套测试必须恰好两个句柄");
    (strong, weak)
}

fn nested_handles(value: &RuntimeValue) -> (RuntimeValue, RuntimeValue) {
    match value {
        RuntimeValue::Tuple(handle) | RuntimeValue::Array(handle) => {
            let items = match &*handle.lock() {
                HeapValue::Tuple(items) | HeapValue::Array(items) => items.clone(),
                other => panic!("嵌套聚合形状错误: {other:?}"),
            };
            pair_items(items)
        }
        RuntimeValue::Enum { payload, .. } => nested_handles(payload),
        RuntimeValue::Struct(value) => {
            let fields_empty = match &*value.fields.lock() {
                HeapValue::Tuple(items) => items.is_empty(),
                other => panic!("Struct fields 形状错误: {other:?}"),
            };
            if fields_empty {
                pair_items(
                    value
                        .vtable
                        .first()
                        .expect("空 Struct fields 时必须提供 vtable 探针")
                        .1
                        .env
                        .clone(),
                )
            } else {
                nested_handles(&RuntimeValue::Tuple(value.fields.clone()))
            }
        }
        RuntimeValue::Function(function) => pair_items(function.env.clone()),
        RuntimeValue::Async(value) => match value.state.as_ref() {
            AsyncState::Ready(payload) | AsyncState::Error(payload) => nested_handles(payload),
            AsyncState::Pending(_) => panic!("Pending Async 不含嵌套探针"),
        },
        other => panic!("不支持的嵌套探针形状: {other:?}"),
    }
}

fn nested_payloads(
    strong: &RuntimeValue,
    weak: &RuntimeValue,
) -> Vec<(&'static str, RuntimeValue)> {
    let pair = || {
        RuntimeValue::Tuple(crate::backends::common::Handle::new(HeapValue::Tuple(
            vec![strong.clone(), weak.clone()],
        )))
    };
    vec![
        ("Tuple", pair()),
        (
            "Array",
            RuntimeValue::Array(crate::backends::common::Handle::new(HeapValue::Array(
                vec![strong.clone(), weak.clone()],
            ))),
        ),
        (
            "Enum",
            RuntimeValue::Enum {
                type_id: TypeId::OPTION,
                variant_id: 0,
                payload: Box::new(pair()),
            },
        ),
        (
            "Struct fields",
            RuntimeValue::Struct(Box::new(StructValue {
                type_id: TypeId::STRUCT,
                fields: match pair() {
                    RuntimeValue::Tuple(handle) => handle,
                    _ => unreachable!(),
                },
                vtable: Arc::from(Vec::<(String, FunctionValue)>::new()),
            })),
        ),
        (
            "Struct vtable",
            RuntimeValue::Struct(Box::new(StructValue {
                type_id: TypeId::STRUCT,
                fields: crate::backends::common::Handle::new(HeapValue::Tuple(Vec::new())),
                vtable: Arc::from(vec![(
                    "method".to_string(),
                    function_value(vec![strong.clone(), weak.clone()]),
                )]),
            })),
        ),
        (
            "Function env",
            RuntimeValue::Function(Box::new(function_value(vec![strong.clone(), weak.clone()]))),
        ),
        (
            "Async Ready",
            RuntimeValue::Async(Box::new(AsyncValue {
                state: Box::new(AsyncState::Ready(Box::new(pair()))),
                value_type: ValueType::Void,
            })),
        ),
        (
            "Async Error",
            RuntimeValue::Async(Box::new(AsyncValue {
                state: Box::new(AsyncState::Error(Box::new(pair()))),
                value_type: ValueType::Void,
            })),
        ),
    ]
}

fn drop_nested_pair(
    flavor: SharedFlavor,
    value: &RuntimeValue,
) {
    let (strong, weak) = nested_handles(value);
    call_ok(&flavor.call("drop"), &[strong]);
    call_ok("std.ownership.Weak.drop", &[weak]);
}

fn exercise_nested_get(flavor: SharedFlavor) {
    // Arrange
    let payload = Arc::new(RuntimeValue::Int(42));
    let observer = Arc::downgrade(&payload);
    let strong = call_ok(&flavor.call("new"), &[RuntimeValue::Arc(payload)]);
    let nested_strong = call_ok(&flavor.call("dup"), std::slice::from_ref(&strong));
    let weak = call_ok(&flavor.call("downgrade"), std::slice::from_ref(&strong));
    let nested_weak = call_ok("std.ownership.Weak.dup", std::slice::from_ref(&weak));
    let payloads = nested_payloads(&nested_strong, &nested_weak);
    assert_eq!(
        flavor.weak_counts(&weak),
        Some((2, 2)),
        "测试准备必须留下两个 strong 与两个 Weak"
    );

    // Act + Assert：每种聚合的 get 都必须独立 Dup 两个嵌套句柄。
    for (shape, payload) in payloads {
        let outer = call_ok(&flavor.call("new"), &[payload]);
        let read = call_ok(&flavor.call("get"), std::slice::from_ref(&outer));
        assert_eq!(
            flavor.weak_counts(&weak),
            Some((3, 3)),
            "{shape}: get 必须分别 Dup 嵌套 strong/Weak"
        );
        drop_nested_pair(flavor, &read);
        assert_eq!(
            flavor.weak_counts(&weak),
            Some((2, 2)),
            "{shape}: 独立 drop 后计数必须恢复"
        );
        let original = call_ok(&flavor.call("get"), std::slice::from_ref(&outer));
        drop_nested_pair(flavor, &original);
        call_ok(&flavor.call("drop"), &[outer]);
    }
    let original = call_ok(&flavor.call("get"), std::slice::from_ref(&strong));
    assert!(
        matches!(original, RuntimeValue::Arc(ref inner) if matches!(inner.as_ref(), RuntimeValue::Int(42))),
        "nested drop 后原 strong 仍必须可读"
    );
    drop(original);
    call_ok(&flavor.call("drop"), &[strong]);
    call_ok(&flavor.call("drop"), &[nested_strong]);
    assert!(
        observer.upgrade().is_none(),
        "全部 strong 与临时读取释放后 LIVE 必须为 0"
    );
    call_ok("std.ownership.Weak.drop", &[weak]);
    call_ok("std.ownership.Weak.drop", &[nested_weak]);
}

#[test]
fn test_ownership_module_signatures_use_selected_public_types() {
    // Arrange
    let module = crate::std::ownership::OwnershipModule;
    let expected = vec![
        (
            "std.ownership.LocalShared.new",
            "(T: Type)(value: T) -> LocalShared(T)",
        ),
        (
            "std.ownership.LocalShared.dup",
            "(T: Type)(shared: &LocalShared(T)) -> LocalShared(T)",
        ),
        (
            "std.ownership.LocalShared.get",
            "(T: Type)(shared: &LocalShared(T)) -> T",
        ),
        (
            "std.ownership.LocalShared.drop",
            "(T: Type)(shared: LocalShared(T)) -> Void",
        ),
        (
            "std.ownership.LocalShared.downgrade",
            "(T: Type)(shared: &LocalShared(T)) -> Weak(LocalShared(T))",
        ),
        (
            "std.ownership.AtomicShared.new",
            "(T: Type)(value: T) -> AtomicShared(T)",
        ),
        (
            "std.ownership.AtomicShared.dup",
            "(T: Type)(shared: &AtomicShared(T)) -> AtomicShared(T)",
        ),
        (
            "std.ownership.AtomicShared.get",
            "(T: Type)(shared: &AtomicShared(T)) -> T",
        ),
        (
            "std.ownership.AtomicShared.drop",
            "(T: Type)(shared: AtomicShared(T)) -> Void",
        ),
        (
            "std.ownership.AtomicShared.downgrade",
            "(T: Type)(shared: &AtomicShared(T)) -> Weak(AtomicShared(T))",
        ),
        (
            "std.ownership.Weak.dup",
            "(S: Type)(weak: &Weak(S)) -> Weak(S)",
        ),
        (
            "std.ownership.Weak.upgrade",
            "(S: Type)(weak: &Weak(S)) -> Option(S)",
        ),
        (
            "std.ownership.Weak.drop",
            "(S: Type)(weak: Weak(S)) -> Void",
        ),
    ];

    // Act
    let exports = module.exports();
    let signatures = exports
        .iter()
        .map(|export| (export.native_name, export.signature))
        .collect::<Vec<_>>();

    // Assert
    assert_eq!(
        signatures, expected,
        "13 个 native ABI 名称与签名必须完整匹配"
    );
}

#[test]
fn test_ownership_module_discovered_from_same_exports() {
    // Arrange
    let expected = crate::std::ownership::OwnershipModule.exports();

    // Act
    let modules = crate::std::all_module_infos();
    let info = modules
        .iter()
        .find(|module| module.path == "std.ownership")
        .expect("前端模块发现必须包含 std.ownership");

    // Assert
    assert_eq!(
        info.exports.len(),
        expected.len() + 3,
        "发现面必须精确包含所有 native 方法与三个声明类型"
    );
    for name in ["LocalShared", "AtomicShared", "Weak"] {
        let ty = info.get_export(name).expect("shared handle declaration");
        assert_eq!(
            ty.kind,
            crate::frontend::module::ExportKind::Type,
            "{name} must be a type"
        );
        assert!(
            ty.type_payload.is_some(),
            "{name} must supply its public contracts"
        );
    }
    for export in expected {
        let discovered = info
            .exports
            .get(export.name)
            .unwrap_or_else(|| panic!("发现面缺少 {}: {:?}", export.name, info.exports));
        assert_eq!(
            discovered.full_path, export.native_name,
            "native 名必须同源"
        );
        assert_eq!(
            discovered.signature, export.signature,
            "签名必须与 exports 同源"
        );
    }
}

#[test]
fn test_ownership_local_shared_dup_get_drop_share_one_payload() {
    // Arrange
    let payload = Arc::new(RuntimeValue::Int(42));
    let observer = Arc::downgrade(&payload);
    let first = call_ok(
        "std.ownership.LocalShared.new",
        &[RuntimeValue::Arc(payload)],
    );
    let second = call_ok(
        "std.ownership.LocalShared.dup",
        std::slice::from_ref(&first),
    );

    // Act
    call_ok("std.ownership.LocalShared.drop", &[first]);
    let after_first = observer.upgrade().is_some();
    let value = call_ok(
        "std.ownership.LocalShared.get",
        std::slice::from_ref(&second),
    );
    let read_back = matches!(&value, RuntimeValue::Arc(inner) if matches!(inner.as_ref(), RuntimeValue::Int(42)));
    drop(value);
    call_ok("std.ownership.LocalShared.drop", &[second]);

    // Assert
    assert!(after_first, "一个强句柄 drop 不得提前销毁共享载荷");
    assert!(read_back, "dup 后 get 必须读取同一载荷");
    assert!(
        observer.upgrade().is_none(),
        "最后强句柄 drop 后载荷必须销毁"
    );
}

#[test]
fn test_ownership_weak_upgrade_some_keeps_payload_alive() {
    // Arrange
    let shared = call_ok("std.ownership.LocalShared.new", &[RuntimeValue::Int(42)]);
    let weak = call_ok(
        "std.ownership.LocalShared.downgrade",
        std::slice::from_ref(&shared),
    );
    let upgraded = call_ok("std.ownership.Weak.upgrade", std::slice::from_ref(&weak));
    let RuntimeValue::Enum {
        type_id,
        variant_id: 0,
        payload,
        ..
    } = &upgraded
    else {
        panic!("存活 Weak upgrade 必须返回 Some，实际: {upgraded:?}");
    };
    let strong = payload.as_ref().clone();

    // Act
    call_ok("std.ownership.LocalShared.drop", &[shared]);
    let value = call_ok(
        "std.ownership.LocalShared.get",
        std::slice::from_ref(&strong),
    );

    // Assert
    assert_eq!(
        *type_id,
        TypeId::OPTION,
        "Some 必须使用真实 Option 类型身份"
    );
    assert!(
        matches!(value, RuntimeValue::Int(42)),
        "Some 中的强句柄必须保活并可读取载荷"
    );
    call_ok("std.ownership.LocalShared.drop", &[strong]);
    call_ok("std.ownership.Weak.drop", &[weak]);
}

#[test]
fn test_ownership_weak_upgrade_none_after_last_strong_drop() {
    // Arrange
    let shared = call_ok("std.ownership.LocalShared.new", &[RuntimeValue::Int(42)]);
    let weak = call_ok(
        "std.ownership.LocalShared.downgrade",
        std::slice::from_ref(&shared),
    );
    call_ok("std.ownership.LocalShared.drop", &[shared]);

    // Act
    let upgraded = call_ok("std.ownership.Weak.upgrade", std::slice::from_ref(&weak));

    // Assert
    assert!(
        matches!(&upgraded, RuntimeValue::Enum { type_id, variant_id: 1, payload, .. } if *type_id == TypeId::OPTION && matches!(payload.as_ref(), RuntimeValue::Void)),
        "最后强句柄释放后 upgrade 必须返回 None，实际: {upgraded:?}"
    );
    call_ok("std.ownership.Weak.drop", &[weak]);
}

#[test]
fn test_ownership_weak_last_drop_releases_control_block() {
    // Arrange
    let shared = call_ok("std.ownership.LocalShared.new", &[RuntimeValue::Int(42)]);
    let first = call_ok(
        "std.ownership.LocalShared.downgrade",
        std::slice::from_ref(&shared),
    );
    let second = call_ok("std.ownership.Weak.dup", std::slice::from_ref(&first));
    let before_death = local_weak_control_block_counts(&first);
    call_ok("std.ownership.LocalShared.drop", &[shared]);
    let with_two = local_weak_control_block_counts(&first).map(|_| ());

    // Act
    call_ok("std.ownership.Weak.drop", &[first]);
    let with_one = local_weak_control_block_counts(&second).map(|_| ());
    call_ok("std.ownership.Weak.drop", std::slice::from_ref(&second));
    let after_last = local_weak_control_block_counts(&second);

    // Assert
    assert_eq!(
        before_death,
        Some((1, 2)),
        "Weak.dup 必须让两个 Weak 共享同一控制块"
    );
    assert_eq!(with_two, Some(()), "载荷死亡后两个 Weak 的控制块必须存活");
    assert_eq!(
        with_one,
        Some(()),
        "一个 Weak drop 后控制块必须留给其余 Weak"
    );
    assert_eq!(after_last, None, "最后 Weak drop 后不得再保留控制块句柄");
}

#[test]
fn test_ownership_local_shared_repeated_drop_diagnostic() {
    // Arrange
    let shared = call_ok("std.ownership.LocalShared.new", &[RuntimeValue::Int(42)]);
    call_ok(
        "std.ownership.LocalShared.drop",
        std::slice::from_ref(&shared),
    );

    // Act
    let error = call("std.ownership.LocalShared.drop", &[shared])
        .expect_err("同一句柄重复 drop 必须被拒绝");

    // Assert
    assert!(
        matches!(error, ExecutorError::Runtime(_, _)),
        "重复 drop 必须是运行时诊断"
    );
    assert!(
        error.to_string().contains("already released"),
        "诊断必须指出重复释放: {error}"
    );
}

#[test]
fn test_ownership_weak_repeated_drop_diagnostic() {
    // Arrange
    let shared = call_ok("std.ownership.LocalShared.new", &[RuntimeValue::Int(42)]);
    let weak = call_ok(
        "std.ownership.LocalShared.downgrade",
        std::slice::from_ref(&shared),
    );
    call_ok("std.ownership.LocalShared.drop", &[shared]);
    call_ok("std.ownership.Weak.drop", std::slice::from_ref(&weak));

    // Act
    let error =
        call("std.ownership.Weak.drop", &[weak]).expect_err("同一 Weak 重复 drop 必须被拒绝");

    // Assert
    assert!(
        matches!(error, ExecutorError::Runtime(_, _)),
        "Weak 重复 drop 必须是运行时诊断"
    );
    assert!(
        error.to_string().contains("already released"),
        "Weak 诊断必须指出重复释放: {error}"
    );
}

#[test]
fn test_ownership_native_arity_diagnostic() {
    // Arrange + Act
    let error =
        call("std.ownership.LocalShared.dup", &[]).expect_err("缺失 LocalShared 参数必须被拒绝");

    // Assert
    assert!(
        matches!(error, ExecutorError::Type(_, _)),
        "错误参数个数必须是类型诊断"
    );
    assert!(
        error.to_string().contains("exactly 1 argument"),
        "arity 诊断必须指出精确参数个数: {error}"
    );
}

#[test]
fn test_ownership_native_wrong_shape_diagnostic() {
    // Arrange + Act
    let error = call("std.ownership.LocalShared.get", &[RuntimeValue::Int(42)])
        .expect_err("错误值形状不得被当作 LocalShared");

    // Assert
    assert!(
        matches!(error, ExecutorError::Type(_, _)),
        "错误形状必须是类型诊断"
    );
    assert!(
        error.to_string().contains("LocalShared"),
        "诊断必须指出期望形状: {error}"
    );
}

#[test]
fn test_ownership_local_handles_foreign_thread_rejected() {
    // Arrange
    let shared = call_ok("std.ownership.LocalShared.new", &[RuntimeValue::Int(42)]);
    let weak = call_ok(
        "std.ownership.LocalShared.downgrade",
        std::slice::from_ref(&shared),
    );
    let foreign_shared = shared.clone();
    let foreign_weak = weak.clone();

    // Act
    let messages = std::thread::spawn(move || {
        let strong = call("std.ownership.LocalShared.get", &[foreign_shared])
            .expect_err("跨线程使用 LocalShared 必须失败")
            .to_string();
        let weak = call("std.ownership.Weak.upgrade", &[foreign_weak])
            .expect_err("跨线程使用本地 Weak 必须失败")
            .to_string();
        [strong, weak]
    })
    .join()
    .expect("跨线程探针不得 panic");

    // Assert
    assert!(
        messages
            .iter()
            .all(|message| message.contains("different thread")),
        "strong/Weak 跨线程诊断都必须指出 owner-thread 违约: {messages:?}"
    );
    call_ok("std.ownership.LocalShared.drop", &[shared]);
    call_ok("std.ownership.Weak.drop", &[weak]);
}

#[test]
fn test_ownership_local_shared_get_list_is_shallow_owned_dup() {
    // Arrange
    let handle = crate::backends::common::Handle::new(HeapValue::List(vec![RuntimeValue::Int(7)]));
    let original = handle.raw();
    let observer = Arc::downgrade(handle.arc());
    let shared = call_ok(
        "std.ownership.LocalShared.new",
        &[RuntimeValue::List(handle.clone())],
    );

    // Act
    let read = call_ok(
        "std.ownership.LocalShared.get",
        std::slice::from_ref(&shared),
    );
    let read_handle = match read {
        RuntimeValue::List(handle) => handle,
        other => panic!("List.get 必须返回 List Handle，实际: {other:?}"),
    };
    let returned = read_handle.raw();
    drop(handle);
    call_ok(
        "std.ownership.LocalShared.drop",
        std::slice::from_ref(&shared),
    );
    let alive_after_source_drop = observer.upgrade().is_some();
    drop(read_handle);

    // Assert
    assert_eq!(
        returned, original,
        "get 必须浅 Dup 同一个 List Handle，而非深 Clone"
    );
    assert!(
        alive_after_source_drop,
        "返回的 owned Handle 必须在原值与 shared 释放后保活"
    );
    assert!(
        observer.upgrade().is_none(),
        "返回 Handle 释放后不得残留额外强引用"
    );
}

#[test]
fn test_ownership_local_shared_get_dict_is_shallow_owned_dup() {
    // Arrange
    let handle = crate::backends::common::Handle::new(HeapValue::Dict(HashMap::from([(
        RuntimeValue::Int(1),
        RuntimeValue::Int(9),
    )])));
    let original = handle.raw();
    let observer = Arc::downgrade(handle.arc());
    let shared = call_ok(
        "std.ownership.LocalShared.new",
        &[RuntimeValue::Dict(handle.clone())],
    );

    // Act
    let read = call_ok(
        "std.ownership.LocalShared.get",
        std::slice::from_ref(&shared),
    );
    let read_handle = match read {
        RuntimeValue::Dict(handle) => handle,
        other => panic!("Dict.get 必须返回 Dict Handle，实际: {other:?}"),
    };
    let returned = read_handle.raw();
    drop(handle);
    call_ok(
        "std.ownership.LocalShared.drop",
        std::slice::from_ref(&shared),
    );
    let alive_after_source_drop = observer.upgrade().is_some();
    let entry_count = match &*read_handle.lock() {
        HeapValue::Dict(map) => map.len(),
        other => panic!("返回 Handle 的 Dict 载荷必须存活，实际: {other:?}"),
    };
    drop(read_handle);

    // Assert
    assert_eq!(
        returned, original,
        "get 必须浅 Dup 同一个 Dict Handle，而非深 Clone"
    );
    assert!(alive_after_source_drop, "返回 Dict 必须独立保活其 Handle");
    assert_eq!(entry_count, 1, "get 后 Dict 条目必须保持可读");
    assert!(
        observer.upgrade().is_none(),
        "Dict 返回 Handle 释放后必须回收载荷"
    );
}

#[test]
fn test_ownership_matching_shape_unknown_id_diagnostic() {
    // Arrange
    let unknown = RuntimeValue::OpaqueHandle(Box::new(OpaqueHandleValue {
        type_name: "std.ownership.LocalShared".to_string(),
        ptr: OpaquePtr(usize::MAX as *mut std::ffi::c_void),
    }));

    // Act
    let error = call(
        "std.ownership.LocalShared.get",
        std::slice::from_ref(&unknown),
    )
    .expect_err("形状匹配但未知 ID 必须被拒绝");

    // Assert
    assert!(
        matches!(error, ExecutorError::Runtime(_, _)),
        "未知 ID 必须是运行时诊断"
    );
    assert!(
        error.to_string().contains("unknown or already released"),
        "未知 ID 诊断必须区别于类型错误: {error}"
    );
}

#[test]
fn test_ownership_owner_exit_invalidates_stale_handle() {
    // Arrange
    let (stale, observer) = std::thread::spawn(|| {
        let payload = Arc::new(RuntimeValue::Int(42));
        let observer = Arc::downgrade(&payload);
        let shared = call_ok(
            "std.ownership.LocalShared.new",
            &[RuntimeValue::Arc(payload)],
        );
        (shared, observer)
    })
    .join()
    .expect("owner 线程必须正常退出以触发 TLS 回收");

    // Act
    let error = call(
        "std.ownership.LocalShared.get",
        std::slice::from_ref(&stale),
    )
    .expect_err("owner 退出后的 stale handle 必须被拒绝");

    // Assert
    assert!(
        error.to_string().contains("unknown or already released"),
        "owner 退出必须清理 stale handle 元数据: {error}"
    );
    assert!(
        observer.upgrade().is_none(),
        "owner 退出必须销毁其未显式 drop 的本地载荷"
    );
}

#[test]
fn test_ownership_atomic_shared_counts_and_payload_release_are_exact() {
    // Arrange
    let payload = Arc::new(RuntimeValue::Int(42));
    let observer = Arc::downgrade(&payload);
    let shared = call_ok(
        "std.ownership.AtomicShared.new",
        &[RuntimeValue::Arc(payload)],
    );
    let second = call_ok(
        "std.ownership.AtomicShared.dup",
        std::slice::from_ref(&shared),
    );
    let weak = call_ok(
        "std.ownership.AtomicShared.downgrade",
        std::slice::from_ref(&shared),
    );
    let second_weak = call_ok("std.ownership.Weak.dup", std::slice::from_ref(&weak));

    // Act
    let before = atomic_shared_control_block_counts(&shared);
    call_ok("std.ownership.AtomicShared.drop", &[second]);
    call_ok(
        "std.ownership.AtomicShared.drop",
        std::slice::from_ref(&shared),
    );
    let after_strong = atomic_weak_control_block_counts(&weak);
    let payload_after_strong = observer.upgrade().is_some();
    call_ok("std.ownership.Weak.drop", &[weak]);
    let after_weak = atomic_weak_control_block_counts(&second_weak);
    call_ok("std.ownership.Weak.drop", &[second_weak]);

    // Assert
    assert_eq!(
        before,
        Some((2, 2)),
        "Atomic dup/downgrade 必须精确增加强/弱计数"
    );
    assert_eq!(
        after_strong,
        Some((0, 2)),
        "最后强释放后两个 Weak 必须保留控制块"
    );
    assert!(
        !payload_after_strong,
        "最后强释放必须销毁载荷，Weak 不得保活载荷"
    );
    assert_eq!(
        after_weak,
        Some((0, 1)),
        "一个 Weak drop 后其余 Weak 必须继续有效"
    );
}

#[test]
fn test_ownership_atomic_weak_upgrade_some_uses_option_type_id() {
    // Arrange
    let shared = call_ok("std.ownership.AtomicShared.new", &[RuntimeValue::Int(42)]);
    let weak = call_ok(
        "std.ownership.AtomicShared.downgrade",
        std::slice::from_ref(&shared),
    );

    // Act
    let upgraded = call_ok("std.ownership.Weak.upgrade", std::slice::from_ref(&weak));
    let RuntimeValue::Enum {
        type_id,
        variant_id: 0,
        payload,
        ..
    } = &upgraded
    else {
        panic!("存活 Atomic Weak upgrade 必须返回 Some，实际: {upgraded:?}");
    };
    let strong = payload.as_ref().clone();
    call_ok("std.ownership.AtomicShared.drop", &[shared]);
    let value = call_ok(
        "std.ownership.AtomicShared.get",
        std::slice::from_ref(&strong),
    );

    // Assert
    assert_eq!(
        *type_id,
        TypeId::OPTION,
        "Atomic Weak Some 必须使用 Option TypeId"
    );
    assert!(
        matches!(value, RuntimeValue::Int(42)),
        "Some 的 AtomicShared 必须保活同一载荷"
    );
    call_ok("std.ownership.AtomicShared.drop", &[strong]);
    call_ok("std.ownership.Weak.drop", &[weak]);
}

#[test]
fn test_ownership_atomic_weak_upgrade_none_uses_option_type_id() {
    // Arrange
    let shared = call_ok("std.ownership.AtomicShared.new", &[RuntimeValue::Int(42)]);
    let weak = call_ok(
        "std.ownership.AtomicShared.downgrade",
        std::slice::from_ref(&shared),
    );
    call_ok("std.ownership.AtomicShared.drop", &[shared]);

    // Act
    let upgraded = call_ok("std.ownership.Weak.upgrade", std::slice::from_ref(&weak));

    // Assert
    assert!(
        matches!(&upgraded, RuntimeValue::Enum { type_id, variant_id: 1, payload, .. } if *type_id == TypeId::OPTION && matches!(payload.as_ref(), RuntimeValue::Void)),
        "最后 AtomicShared 释放后 upgrade 必须返回 Option None，实际: {upgraded:?}"
    );
    call_ok("std.ownership.Weak.drop", &[weak]);
}

#[test]
fn test_ownership_atomic_shared_repeated_drop_diagnostic() {
    // Arrange
    let shared = call_ok("std.ownership.AtomicShared.new", &[RuntimeValue::Int(42)]);
    call_ok(
        "std.ownership.AtomicShared.drop",
        std::slice::from_ref(&shared),
    );

    // Act
    let error = call("std.ownership.AtomicShared.drop", &[shared])
        .expect_err("同一 AtomicShared 重复 drop 必须被拒绝");

    // Assert
    assert!(
        matches!(error, ExecutorError::Runtime(_, _)),
        "Atomic 重复 drop 必须是运行时诊断"
    );
    assert!(
        error.to_string().contains("already released"),
        "诊断必须指出重复释放: {error}"
    );
}

#[test]
fn test_ownership_atomic_weak_repeated_drop_diagnostic() {
    // Arrange
    let shared = call_ok("std.ownership.AtomicShared.new", &[RuntimeValue::Int(42)]);
    let weak = call_ok(
        "std.ownership.AtomicShared.downgrade",
        std::slice::from_ref(&shared),
    );
    call_ok("std.ownership.AtomicShared.drop", &[shared]);
    call_ok("std.ownership.Weak.drop", std::slice::from_ref(&weak));

    // Act
    let error = call("std.ownership.Weak.drop", &[weak])
        .expect_err("同一 Atomic Weak 重复 drop 必须被拒绝");

    // Assert
    assert!(
        matches!(error, ExecutorError::Runtime(_, _)),
        "Atomic Weak 重复 drop 必须是运行时诊断"
    );
    assert!(
        error.to_string().contains("already released"),
        "Weak 诊断必须指出重复释放: {error}"
    );
}

#[test]
fn test_ownership_atomic_matching_shape_unknown_id_diagnostic() {
    // Arrange
    let unknown = RuntimeValue::OpaqueHandle(Box::new(OpaqueHandleValue {
        type_name: "std.ownership.AtomicShared".to_string(),
        ptr: OpaquePtr(usize::MAX as *mut std::ffi::c_void),
    }));

    // Act
    let error = call(
        "std.ownership.AtomicShared.get",
        std::slice::from_ref(&unknown),
    )
    .expect_err("Atomic 形状匹配但未知 ID 必须被拒绝");

    // Assert
    assert!(
        matches!(error, ExecutorError::Runtime(_, _)),
        "未知 Atomic ID 必须是运行时诊断"
    );
    assert!(
        error.to_string().contains("unknown or already released"),
        "未知 ID 诊断必须明确: {error}"
    );
}

#[test]
fn test_ownership_local_and_atomic_strong_handles_are_not_interchangeable() {
    // Arrange
    let local = call_ok("std.ownership.LocalShared.new", &[RuntimeValue::Int(1)]);
    let atomic = call_ok("std.ownership.AtomicShared.new", &[RuntimeValue::Int(2)]);

    // Act
    let local_error = call(
        "std.ownership.LocalShared.dup",
        std::slice::from_ref(&atomic),
    )
    .expect_err("AtomicShared 不得经 LocalShared.dup 混型");
    let atomic_error = call(
        "std.ownership.AtomicShared.dup",
        std::slice::from_ref(&local),
    )
    .expect_err("LocalShared 不得经 AtomicShared.dup 混型");

    // Assert
    assert!(
        local_error.to_string().contains("LocalShared"),
        "混型诊断必须指出 LocalShared: {local_error}"
    );
    assert!(
        atomic_error.to_string().contains("AtomicShared"),
        "混型诊断必须指出 AtomicShared: {atomic_error}"
    );
    call_ok("std.ownership.LocalShared.drop", &[local]);
    call_ok("std.ownership.AtomicShared.drop", &[atomic]);
}

#[test]
fn test_ownership_atomic_concurrent_dup_drop_preserves_counts() {
    // Arrange
    const WORKERS: usize = 8;
    let shared = call_ok("std.ownership.AtomicShared.new", &[RuntimeValue::Int(7)]);
    let barrier = Arc::new(Barrier::new(WORKERS));
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut workers = Vec::new();
    for _ in 0..WORKERS {
        let shared = shared.clone();
        let barrier = barrier.clone();
        let sender = sender.clone();
        workers.push(std::thread::spawn(move || {
            barrier.wait();
            let result = call(
                "std.ownership.AtomicShared.dup",
                std::slice::from_ref(&shared),
            )
            .and_then(|duplicate| call("std.ownership.AtomicShared.drop", &[duplicate]))
            .map(|_| ())
            .map_err(|error| error.to_string());
            sender
                .send(result)
                .expect("native 并发 dup/drop 结果必须发送");
        }));
    }

    // Act
    for _ in 0..WORKERS {
        let result = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("native 并发 dup/drop 不得超时");
        assert!(
            result.is_ok(),
            "跨线程 Atomic dup/drop 必须成功: {result:?}"
        );
    }
    for worker in workers {
        worker.join().expect("native 并发 dup/drop 线程不得 panic");
    }

    // Assert
    assert_eq!(
        atomic_shared_control_block_counts(&shared),
        Some((1, 0)),
        "并发副本释放后只能保留原强句柄"
    );
    call_ok("std.ownership.AtomicShared.drop", &[shared]);
}

#[test]
fn test_ownership_atomic_upgrade_racing_last_release_never_leaks_payload() {
    // Arrange
    let payload = Arc::new(RuntimeValue::Int(84));
    let observer = Arc::downgrade(&payload);
    let shared = call_ok(
        "std.ownership.AtomicShared.new",
        &[RuntimeValue::Arc(payload)],
    );
    let weak = call_ok(
        "std.ownership.AtomicShared.downgrade",
        std::slice::from_ref(&shared),
    );
    let barrier = Arc::new(Barrier::new(2));
    let (sender, receiver) = std::sync::mpsc::channel();
    let racing_weak = weak.clone();
    let racing_barrier = barrier.clone();
    let upgrader = std::thread::spawn(move || {
        racing_barrier.wait();
        let result = call(
            "std.ownership.Weak.upgrade",
            std::slice::from_ref(&racing_weak),
        );
        sender
            .send(result)
            .expect("native upgrade 竞态结果必须发送");
    });

    // Act
    barrier.wait();
    call_ok("std.ownership.AtomicShared.drop", &[shared]);
    let upgraded = receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("native upgrade/最后 release 竞态不得超时")
        .unwrap_or_else(|error| panic!("Atomic Weak upgrade 竞态不得产生第三个结果: {error}"));
    upgrader.join().expect("native upgrade 竞态线程不得 panic");
    match upgraded {
        RuntimeValue::Enum {
            variant_id: 0,
            payload,
            ..
        } => {
            assert!(observer.upgrade().is_some(), "Some 线性化结果必须保活载荷");
            call_ok(
                "std.ownership.AtomicShared.drop",
                &[payload.as_ref().clone()],
            );
        }
        RuntimeValue::Enum { variant_id: 1, .. } => {
            assert!(
                observer.upgrade().is_none(),
                "None 线性化结果必须表示载荷已经销毁"
            );
        }
        other => panic!("upgrade 只能返回 Some/None，实际: {other:?}"),
    }
    call_ok("std.ownership.Weak.drop", &[weak]);

    // Assert
    assert!(
        observer.upgrade().is_none(),
        "竞态结果结算后载荷必须恰好完成释放且不得泄漏"
    );
}

#[test]
fn test_ownership_atomic_get_nested_handles_are_owned_dups() {
    // Arrange + Act + Assert 共用同一 ABI 直驱矩阵。
    exercise_nested_get(SharedFlavor::Atomic);
}

#[test]
fn test_ownership_local_get_nested_handles_are_owned_dups() {
    // Arrange + Act + Assert 共用同一 ABI 直驱矩阵。
    exercise_nested_get(SharedFlavor::Local);
}

#[test]
fn test_ownership_atomic_get_list_is_shallow_owned_dup() {
    // Arrange
    let handle = crate::backends::common::Handle::new(HeapValue::List(vec![RuntimeValue::Int(7)]));
    let original = handle.raw();
    let observer = Arc::downgrade(handle.arc());
    let shared = call_ok(
        "std.ownership.AtomicShared.new",
        &[RuntimeValue::List(handle.clone())],
    );

    // Act
    let read = call_ok(
        "std.ownership.AtomicShared.get",
        std::slice::from_ref(&shared),
    );
    let read_handle = match read {
        RuntimeValue::List(handle) => handle,
        other => panic!("Atomic get(List) 必须返回 List Handle，实际: {other:?}"),
    };
    let returned = read_handle.raw();
    drop(handle);
    call_ok("std.ownership.AtomicShared.drop", &[shared]);
    let alive_after_source_drop = observer.upgrade().is_some();
    drop(read_handle);

    // Assert
    assert_eq!(returned, original, "List 必须浅共享 Handle，不得深 Clone");
    assert!(
        alive_after_source_drop,
        "返回的 List Handle 必须独立保活同一分配"
    );
    assert!(observer.upgrade().is_none(), "最终 List 分配 LIVE 必须为 0");
}

#[test]
fn test_ownership_atomic_get_nested_failure_rolls_back_partial_dups() {
    // Arrange
    let payload = Arc::new(RuntimeValue::Int(42));
    let observer = Arc::downgrade(&payload);
    let strong = call_ok(
        "std.ownership.AtomicShared.new",
        &[RuntimeValue::Arc(payload)],
    );
    let nested = call_ok(
        "std.ownership.AtomicShared.dup",
        std::slice::from_ref(&strong),
    );
    let unknown = RuntimeValue::OpaqueHandle(Box::new(OpaqueHandleValue {
        type_name: "std.ownership.AtomicShared".to_string(),
        ptr: OpaquePtr(usize::MAX as *mut std::ffi::c_void),
    }));
    let outer = call_ok(
        "std.ownership.AtomicShared.new",
        &[RuntimeValue::Tuple(crate::backends::common::Handle::new(
            HeapValue::Tuple(vec![nested.clone(), unknown]),
        ))],
    );
    let before = atomic_shared_control_block_counts(&strong);

    // Act
    let error = call(
        "std.ownership.AtomicShared.get",
        std::slice::from_ref(&outer),
    )
    .expect_err("后续未知 nested ID 必须使 get 失败");
    let after = atomic_shared_control_block_counts(&strong);

    // Assert
    assert!(
        error.to_string().contains("unknown"),
        "必须拒绝未知 ID: {error}"
    );
    assert_eq!(before, Some((2, 0)), "测试准备必须有两个 strong");
    assert_eq!(after, before, "错误路径必须回滚先前 nested Dup");
    call_ok("std.ownership.AtomicShared.drop", &[outer]);
    call_ok("std.ownership.AtomicShared.drop", &[strong]);
    call_ok("std.ownership.AtomicShared.drop", &[nested]);
    assert!(observer.upgrade().is_none(), "最终载荷 LIVE 必须为 0");
}

#[test]
fn test_ownership_atomic_upgrade_before_release_is_deterministically_some() {
    // Arrange
    let payload = Arc::new(RuntimeValue::Int(84));
    let observer = Arc::downgrade(&payload);
    let shared = call_ok(
        "std.ownership.AtomicShared.new",
        &[RuntimeValue::Arc(payload)],
    );
    let weak = call_ok(
        "std.ownership.AtomicShared.downgrade",
        std::slice::from_ref(&shared),
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    let racing_weak = weak.clone();
    let upgrader = std::thread::spawn(move || {
        set_atomic_upgrade_hook(Some(Arc::new(move |point| {
            if point == AtomicUpgradeHookPoint::After {
                sender.send(()).expect("upgrade-first 同步点必须发送");
            }
        })));
        call(
            "std.ownership.Weak.upgrade",
            std::slice::from_ref(&racing_weak),
        )
    });

    // Act：upgrade 已生成强 Arc 后才允许最后 release。
    receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("upgrade-first 同步点不得超时");
    call_ok("std.ownership.AtomicShared.drop", &[shared]);
    let upgraded = upgrader
        .join()
        .expect("upgrade-first 线程不得 panic")
        .unwrap_or_else(|error| panic!("upgrade-first 必须成功: {error}"));

    // Assert
    let RuntimeValue::Enum {
        variant_id: 0,
        payload,
        ..
    } = upgraded
    else {
        panic!("upgrade-first 必须返回 Some");
    };
    assert!(observer.upgrade().is_some(), "Some 必须保活载荷");
    call_ok(
        "std.ownership.AtomicShared.drop",
        &[payload.as_ref().clone()],
    );
    call_ok("std.ownership.Weak.drop", &[weak]);
    assert!(observer.upgrade().is_none(), "最终载荷 LIVE 必须为 0");
}

#[test]
fn test_ownership_atomic_release_before_upgrade_is_deterministically_none() {
    // Arrange
    let payload = Arc::new(RuntimeValue::Int(84));
    let observer = Arc::downgrade(&payload);
    let shared = call_ok(
        "std.ownership.AtomicShared.new",
        &[RuntimeValue::Arc(payload)],
    );
    let weak = call_ok(
        "std.ownership.AtomicShared.downgrade",
        std::slice::from_ref(&shared),
    );
    let (entered_sender, entered_receiver) = std::sync::mpsc::channel();
    let release_barrier = Arc::new(Barrier::new(2));
    let hook_barrier = release_barrier.clone();
    let racing_weak = weak.clone();
    let upgrader = std::thread::spawn(move || {
        set_atomic_upgrade_hook(Some(Arc::new(move |point| {
            if point == AtomicUpgradeHookPoint::Before {
                entered_sender.send(()).expect("release-first 入口必须发送");
                hook_barrier.wait();
            }
        })));
        call(
            "std.ownership.Weak.upgrade",
            std::slice::from_ref(&racing_weak),
        )
    });

    // Act：upgrade 被挡在入口时先完成最后 release。
    entered_receiver
        .recv_timeout(Duration::from_secs(5))
        .expect("release-first 入口不得超时");
    call_ok("std.ownership.AtomicShared.drop", &[shared]);
    assert!(observer.upgrade().is_none(), "release 后载荷必须已销毁");
    release_barrier.wait();
    let upgraded = upgrader
        .join()
        .expect("release-first 线程不得 panic")
        .unwrap_or_else(|error| panic!("release-first 必须返回 None 而非错误: {error}"));

    // Assert
    assert!(
        matches!(upgraded, RuntimeValue::Enum { variant_id: 1, .. }),
        "release-first 必须返回 None"
    );
    call_ok("std.ownership.Weak.drop", &[weak]);
}
