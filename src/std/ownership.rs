//! `std.ownership` 的 LocalShared/AtomicShared/Weak native ABI。
//!
//! 这里只登记值空间 native 入口与签名。通用类型契约、TaskSafe 派生和普通
//! Call/CallDyn 降级由 C1A/D1 接入；本模块不注册伪造的前端类型族。

use crate::backends::common::ownership::{
    atomic_shared_downgrade, atomic_shared_drop, atomic_shared_dup, atomic_shared_get,
    atomic_shared_new, local_shared_downgrade, local_shared_drop, local_shared_dup,
    local_shared_get, local_shared_new, weak_drop, weak_dup, weak_upgrade,
};
use crate::backends::common::RuntimeValue;
use crate::backends::ExecutorError;
use crate::frontend::core::types::TraitImplementation;
use crate::frontend::core::types::{TaskSafeAccess, TaskSafeContract, TaskSafeOwner};
use crate::std::{NativeContext, NativeExport, StdModule};
use std::collections::HashMap;

#[derive(Default)]
pub struct OwnershipModule;

impl StdModule for OwnershipModule {
    fn module_path(&self) -> &str {
        "std.ownership"
    }

    fn task_safe_contracts(&self) -> Vec<(TraitImplementation, TaskSafeContract)> {
        vec![
            (
                TraitImplementation {
                    trait_name: "TaskSafe".to_string(),
                    for_type_name: "std.ownership.LocalShared".to_string(),
                    methods: HashMap::new(),
                },
                TaskSafeContract::LocalOnly,
            ),
            (
                TraitImplementation {
                    trait_name: "TaskSafe".to_string(),
                    for_type_name: "std.ownership.AtomicShared".to_string(),
                    methods: HashMap::new(),
                },
                TaskSafeContract::AtomicShared {
                    access: TaskSafeAccess::ReadOnly,
                },
            ),
            (
                TraitImplementation {
                    trait_name: "TaskSafe".to_string(),
                    for_type_name: "std.ownership.Weak".to_string(),
                    methods: HashMap::new(),
                },
                TaskSafeContract::Weak {
                    owner: TaskSafeOwner::AtomicShared,
                },
            ),
        ]
    }

    fn exports(&self) -> Vec<NativeExport> {
        vec![
            export!(
                "LocalShared.new",
                "std.ownership.LocalShared.new",
                "(T: Type)(value: T) -> LocalShared(T)",
                native_local_shared_new
            ),
            export!(
                "LocalShared.dup",
                "std.ownership.LocalShared.dup",
                "(T: Type)(shared: &LocalShared(T)) -> LocalShared(T)",
                native_local_shared_dup
            ),
            export!(
                "LocalShared.get",
                "std.ownership.LocalShared.get",
                "(T: Type)(shared: &LocalShared(T)) -> T",
                native_local_shared_get
            ),
            export!(
                "LocalShared.drop",
                "std.ownership.LocalShared.drop",
                "(T: Type)(shared: LocalShared(T)) -> Void",
                native_local_shared_drop
            ),
            export!(
                "LocalShared.downgrade",
                "std.ownership.LocalShared.downgrade",
                "(T: Type)(shared: &LocalShared(T)) -> Weak(LocalShared(T))",
                native_local_shared_downgrade
            ),
            export!(
                "AtomicShared.new",
                "std.ownership.AtomicShared.new",
                "(T: Type)(value: T) -> AtomicShared(T)",
                native_atomic_shared_new
            ),
            export!(
                "AtomicShared.dup",
                "std.ownership.AtomicShared.dup",
                "(T: Type)(shared: &AtomicShared(T)) -> AtomicShared(T)",
                native_atomic_shared_dup
            ),
            export!(
                "AtomicShared.get",
                "std.ownership.AtomicShared.get",
                "(T: Type)(shared: &AtomicShared(T)) -> T",
                native_atomic_shared_get
            ),
            export!(
                "AtomicShared.drop",
                "std.ownership.AtomicShared.drop",
                "(T: Type)(shared: AtomicShared(T)) -> Void",
                native_atomic_shared_drop
            ),
            export!(
                "AtomicShared.downgrade",
                "std.ownership.AtomicShared.downgrade",
                "(T: Type)(shared: &AtomicShared(T)) -> Weak(AtomicShared(T))",
                native_atomic_shared_downgrade
            ),
            export!(
                "Weak.dup",
                "std.ownership.Weak.dup",
                "(S: Type)(weak: &Weak(S)) -> Weak(S)",
                native_weak_dup
            ),
            export!(
                "Weak.upgrade",
                "std.ownership.Weak.upgrade",
                "(S: Type)(weak: &Weak(S)) -> Option(S)",
                native_weak_upgrade
            ),
            export!(
                "Weak.drop",
                "std.ownership.Weak.drop",
                "(S: Type)(weak: Weak(S)) -> Void",
                native_weak_drop
            ),
        ]
    }
}

fn unary<'a>(
    args: &'a [RuntimeValue],
    operation: &str,
) -> Result<&'a RuntimeValue, ExecutorError> {
    if args.len() != 1 {
        return Err(ExecutorError::type_only(format!(
            "{operation} expects exactly 1 argument, got {}",
            args.len()
        )));
    }
    Ok(&args[0])
}

fn native_local_shared_new(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    Ok(local_shared_new(unary(args, "LocalShared.new")?.clone()))
}

fn native_local_shared_dup(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    local_shared_dup(unary(args, "LocalShared.dup")?)
}

/// `get` 返回 owned `T` 的浅 Dup/clone：不是借用，也不是深 Clone。
/// List/Dict 等 Handle 保持同一分配身份，返回句柄独立承担保活；任务边界的
/// 深隔离是另一项职责，不改变这里公开的资源读取语义。
fn native_local_shared_get(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    local_shared_get(unary(args, "LocalShared.get")?)
}

fn native_local_shared_drop(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    local_shared_drop(unary(args, "LocalShared.drop")?)
}

fn native_local_shared_downgrade(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    local_shared_downgrade(unary(args, "LocalShared.downgrade")?)
}

fn native_atomic_shared_new(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    Ok(atomic_shared_new(unary(args, "AtomicShared.new")?.clone()))
}

fn native_atomic_shared_dup(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    atomic_shared_dup(unary(args, "AtomicShared.dup")?)
}

/// 与 LocalShared.get 同为浅 Dup；任务边界另行拒绝无同步契约的可变载荷。
fn native_atomic_shared_get(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    atomic_shared_get(unary(args, "AtomicShared.get")?)
}

fn native_atomic_shared_drop(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    atomic_shared_drop(unary(args, "AtomicShared.drop")?)
}

fn native_atomic_shared_downgrade(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    atomic_shared_downgrade(unary(args, "AtomicShared.downgrade")?)
}

fn native_weak_dup(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    weak_dup(unary(args, "Weak.dup")?)
}

fn native_weak_upgrade(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    Ok(match weak_upgrade(unary(args, "Weak.upgrade")?)? {
        Some(value) => RuntimeValue::option_some(value),
        None => RuntimeValue::option_none(),
    })
}

fn native_weak_drop(
    args: &[RuntimeValue],
    _ctx: &mut NativeContext<'_>,
) -> Result<RuntimeValue, ExecutorError> {
    weak_drop(unary(args, "Weak.drop")?)
}
