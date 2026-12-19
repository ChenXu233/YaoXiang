//! RuntimeValue 进入 SyncValue 前的任务边界隔离。

use crate::backends::common::ownership::isolate_task_value;
use crate::backends::common::RuntimeValue;
use crate::backends::runtime::engine::{sv, SyncValue};
use crate::backends::ExecutorError;

/// C1A/D1 在任务构造和结果提交时使用返回的快照；LocalShared/Weak 被拒绝，
/// 其余可变 Heap 图被深隔离，调用后的原图突变不会进入任务值。
pub fn into_sync_value(value: RuntimeValue) -> Result<SyncValue, ExecutorError> {
    Ok(sv(isolate_task_value(&value)?))
}
