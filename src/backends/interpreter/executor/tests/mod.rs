//! 解释器执行器测试入口
//!
//! 包含 debug、execute、float_compare、logical_not、shift_semantics、
//! comparison_type_mismatch、ffi_compile_time_constant 与 stack_frames 的测试模块。

mod comparison_type_mismatch;
mod debug;
mod execute;
mod ffi_compile_time_constant;
mod float_compare;
mod logical_not;
mod shift_semantics;
mod spawn_error_vm;
mod stack_frames;
mod stack_guard;
mod task_error_fidelity;
