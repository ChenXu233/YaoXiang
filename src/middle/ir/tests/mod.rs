//! IR 测试模块
//!
//! 包含 IR 构建 / 槽位 / 快照 / verify 等单元测试。
//! （字节码 IR 与 .42 序列化的单测自目录分层 6.7.1b' 起随实现住在 `middle/bytecode/tests/`。）

pub mod alias_fn_value;
pub mod batch_method_bind;
pub mod blocks;
pub mod corpus;
pub mod def_assign;
pub mod expr_result_types;
pub mod float_closure;
pub mod fn_param_slots;
pub mod generic_params;
pub mod ir;
pub mod ir_build;
pub mod local_lambda_value;
pub mod local_release;
pub mod local_slots;
pub mod method_def_names;
pub mod namespace_scope;
pub mod native_fn_value;
pub mod overload_resolutions;
mod record_evidence_layout;
pub mod release_plan_spans;
pub mod returned_closure_body;
pub mod snapshot;
pub mod ssa;
mod support;
pub mod type_decl;
mod type_decl_quantity;
pub mod value_release;
pub mod values;
pub mod verify;
mod witness_quantity;
