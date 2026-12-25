//! `std.ownership` 的 LocalShared/AtomicShared/Weak native ABI。
//!
//! 这里登记值空间 native 入口与签名，是这些操作名称和函数类型的唯一来源。
//! 前端生命周期初始化直接消费本模块导出的 `dup`/`drop` 登记
//! `std.ownership.LocalShared`/`std.ownership.AtomicShared`/`std.ownership.Weak` 的
//! Dup/Drop 契约，因此普通调用与绑定由所有权层生成隐式复制、消耗后的释放，并降级
//! 为对这里 native 目标的调用。三个类型头在本模块的签名中取得模块限定名义身份，
//! 与仅有平名的旧 `std.weak.Weak` 分离；同一组规范限定名或其导入命名空间别名可直接
//! 写在返回值、局部变量与嵌套类型实参的注解上，与原生返回身份一致。三个类型头各声明
//! 一个类型参数，既是注解元数校验也是签名升格的单一来源。`Weak.upgrade` 返回的
//! `Option(S)` 由通用 Option 载荷 Drop 契约结算 Some 中的强句柄，None 跳过；
//! `TaskSafe` 派生与最小任务 ABI 仍由任务切片接入。本模块不注册伪造的前端类型族。

use crate::backends::common::ownership::{
    atomic_shared_downgrade, atomic_shared_drop, atomic_shared_dup, atomic_shared_get,
    atomic_shared_new, local_shared_downgrade, local_shared_drop, local_shared_dup,
    local_shared_get, local_shared_new, weak_drop, weak_dup, weak_upgrade,
};
use crate::backends::common::RuntimeValue;
use crate::backends::ExecutorError;
use crate::std::{NativeContext, NativeExport, StdModule};

#[derive(Default)]
pub struct OwnershipModule;

impl StdModule for OwnershipModule {
    fn module_path(&self) -> &str {
        "std.ownership"
    }

    fn native_type_arities(&self) -> &'static [(&'static str, usize)] {
        &[("LocalShared", 1), ("AtomicShared", 1), ("Weak", 1)]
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
