//! 解释器常量池的编译期 FFI 描述值拒绝 — 基于 RFC-026 §1.1/1.2 与 .42 写侧先例
//!
//! RFC-026 §1.1/1.2：`Native.c("lib")`（LibraryRef，符号解析器）与解析器应用符号名
//! （ExternRef，外部引用）都是编译期描述值——库在编译期 link、符号在编译期解析，
//! 最终绑定由 codegen 落为 FfiBinding；描述值本身没有运行时数据表示。
//!
//! 病史门：`load_constant` 曾对这两个变体 `todo!()`——一旦 FFI 落地（#483）或装载
//! 带编译期 FFI 常量的 .42，解释器直接 panic（「thread panicked」而不是可定位诊断）。
//! .42 写侧已有同类拒绝（`src/middle/bytecode/tests/file.rs` 的
//! `test_ffi_compile_time_constants_are_rejected_without_panic`），本文件钉住解释器侧
//! 同款行为：必须报错、且错误可定位（变体名 + 库名/符号名），不是 panic。
//!
//! 可达性说明（2026-12-05 探针实测）：当前 `Native` 模块尚不可解析（E3006）、类型检查
//! 也会拒绝 LibraryRef 当值用（E1012），故用户层 .yx 暂无直达路径；本测试在单元层
//! 直接驱动常量池 → LoadConst 的机制面，与写侧测试同构。

use std::collections::HashMap;

use crate::backends::interpreter::executor::Interpreter;
use crate::backends::{Executor, ExecutorError};
use crate::frontend::core::sema::MonoType;
use crate::middle::bytecode::{BytecodeFunction, BytecodeInstr, ConstValue, Reg};

/// 构造一个「加载常量 0 并返回」的函数：r0 = const[0], return r0
fn make_load_function() -> BytecodeFunction {
    BytecodeFunction {
        name: "test_load_ffi_constant".to_string(),
        params: vec![],
        return_type: MonoType::Int(64),
        local_count: 1,
        local_names: HashMap::new(),
        upvalue_count: 0,
        instructions: vec![
            BytecodeInstr::LoadConst {
                dst: Reg(0),
                const_idx: 0,
            },
            BytecodeInstr::ReturnValue { value: Reg(0) },
        ],
        labels: HashMap::new(),
        debug_map: HashMap::new(),
    }
}

/// 把一个常量塞进镜像常量池并执行 LoadConst，返回错误消息（非 Runtime 变体即 panic）
fn load_error_message(constant: ConstValue) -> String {
    // Arrange
    let func = make_load_function();
    let mut interp = Interpreter::new();
    std::sync::Arc::get_mut(&mut interp.image)
        .expect("image Arc must be uniquely owned in test")
        .constants
        .push(constant);

    // Act
    let err = interp
        .execute_function(&func, &[])
        .expect_err("加载编译期 FFI 描述值常量必须报错，不得 panic");

    // Assert
    match err {
        ExecutorError::Runtime(message, _) => message,
        other => panic!(
            "加载编译期 FFI 描述值常量必须落 ExecutorError::Runtime（E6007 通道），实际: {other:?}"
        ),
    }
}

/// LibraryRef 进常量池：拒绝且诊断点出变体名与库名。
#[test]
fn test_load_constant_library_ref_rejected_without_panic() {
    // Arrange
    let constant = ConstValue::LibraryRef {
        mechanism: "Native".to_string(),
        lib: "sqlite3".to_string(),
    };

    // Act
    let message = load_error_message(constant);

    // Assert
    assert!(
        message.contains("LibraryRef"),
        "诊断必须点出常量种类 LibraryRef（缺）：{message}"
    );
    assert!(
        message.contains("sqlite3"),
        "诊断必须带库名以便定位（缺）：{message}"
    );
}

/// ExternRef 进常量池：拒绝且诊断点出变体名与符号名。
#[test]
fn test_load_constant_extern_ref_rejected_without_panic() {
    // Arrange
    let constant = ConstValue::ExternRef {
        mechanism: "Native".to_string(),
        lib: "sqlite3".to_string(),
        symbol: "sqlite3_open".to_string(),
    };

    // Act
    let message = load_error_message(constant);

    // Assert
    assert!(
        message.contains("ExternRef"),
        "诊断必须点出常量种类 ExternRef（缺）：{message}"
    );
    assert!(
        message.contains("sqlite3_open"),
        "诊断必须带符号名以便定位（缺）：{message}"
    );
}
