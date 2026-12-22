//! Windows LLVM-C 动态链接的初始化适配。
//!
//! 官方 Windows LLVM 安装包提供 LLVM-C.dll / LLVM-C.lib，但不提供 llvm-config
//! 与静态组件库；因此 Windows 目标的 inkwell 选 `llvm23-1-no-llvm-linking`，
//! 由 build.rs 直接链接 LLVM-C.dll 的导入库。`disable-alltargets-init` 关闭了
//! llvm-sys 的 C 包装层，但 inkwell 的 `Target::initialize_all/native` 仍引用
//! 下面这些聚合初始化符号；它们在 LLVM-C.dll 中不存在，因此在这里转发到
//! LLVM-C 导出的 X86 初始化函数（本后端只发射 x86-64 目标）。
//!
//! ABI 与 inkwell 0.11.0 `src/targets.rs` 的声明一致：`All*` 系列无返回值；
//! `Native*` 系列返回 `LLVMBool`（`c_int`，1 = 失败）且调用方检查返回值。
//! 本后端只发射 x86-64，X86 初始化符号在 LLVM-C.dll 中必然导出，`Native*`
//! 恒返回 0；仓库代码不调用本模块的符号，它们只保证 inkwell 能编译链接。

use llvm_sys::target::{
    LLVMInitializeX86AsmParser, LLVMInitializeX86AsmPrinter, LLVMInitializeX86Disassembler,
    LLVMInitializeX86Target, LLVMInitializeX86TargetInfo, LLVMInitializeX86TargetMC,
};

macro_rules! x86_init_shim {
    // `All*` 系列：inkwell 声明为无返回值，只做转发。
    (void $name:ident => $target:path) => {
        #[no_mangle]
        pub extern "C" fn $name() {
            unsafe { $target() }
        }
    };
    // `Native*` 系列：inkwell 声明返回 LLVMBool（1 = 失败）并检查返回值；
    // X86 初始化符号必然存在，转发后返回 0 表示成功。
    (bool $name:ident => $target:path) => {
        #[no_mangle]
        pub extern "C" fn $name() -> llvm_sys::prelude::LLVMBool {
            unsafe { $target() };
            0
        }
    };
}

x86_init_shim!(void LLVM_InitializeAllTargets => LLVMInitializeX86Target);
x86_init_shim!(void LLVM_InitializeAllTargetInfos => LLVMInitializeX86TargetInfo);
x86_init_shim!(void LLVM_InitializeAllTargetMCs => LLVMInitializeX86TargetMC);
x86_init_shim!(void LLVM_InitializeAllAsmPrinters => LLVMInitializeX86AsmPrinter);
x86_init_shim!(void LLVM_InitializeAllAsmParsers => LLVMInitializeX86AsmParser);
x86_init_shim!(void LLVM_InitializeAllDisassemblers => LLVMInitializeX86Disassembler);
x86_init_shim!(bool LLVM_InitializeNativeTarget => LLVMInitializeX86Target);
x86_init_shim!(bool LLVM_InitializeNativeAsmPrinter => LLVMInitializeX86AsmPrinter);
x86_init_shim!(bool LLVM_InitializeNativeAsmParser => LLVMInitializeX86AsmParser);
x86_init_shim!(bool LLVM_InitializeNativeDisassembler => LLVMInitializeX86Disassembler);
