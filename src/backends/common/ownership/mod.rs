//! 本地/原子共享所有权的控制块、native 句柄与任务边界防护。

mod atomic;
mod local;
mod native;
mod task_safe;

#[cfg(test)]
pub(crate) use atomic::{
    set_atomic_upgrade_hook, AtomicShared, AtomicUpgradeHookPoint, AtomicWeak,
};
#[cfg(test)]
pub(crate) use local::{LocalShared, LocalWeak};
#[cfg(test)]
pub(crate) use native::{
    atomic_shared_control_block_counts, atomic_weak_control_block_counts, atomic_weak_drop,
    atomic_weak_upgrade, local_handle_counts, local_weak_control_block_counts, local_weak_drop,
};
pub(crate) use native::{
    atomic_shared_downgrade, atomic_shared_drop, atomic_shared_dup, atomic_shared_get,
    atomic_shared_new, local_shared_downgrade, local_shared_drop, local_shared_dup,
    local_shared_get, local_shared_new, weak_drop, weak_dup, weak_upgrade,
};
pub(crate) use task_safe::isolate_task_value;
#[cfg(test)]
pub(crate) use task_safe::set_heap_snapshot_hook;

#[cfg(test)]
mod tests;
