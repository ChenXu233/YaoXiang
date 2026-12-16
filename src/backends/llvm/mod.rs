//! LLVM AOT 后端（RFC-018，AOT-0/AOT-1）。
//!
//! 输入是既有 Driver 已完成单态化的 `ModuleIR`，输出是目标文件与原生可执行文件。
//! 不读取 `.42`，不实现字节码 `Executor`，也不反查 AST。

mod analysis;
mod codegen;
mod linker;
mod pgo;

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
mod windows_llvm;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// 原生 AOT 链接选项（Phase 4 / RFC-026）：额外库搜索目录与静态/动态链接库列表。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeLinkOptions {
    pub search_paths: Vec<PathBuf>,
    pub link_libs: Vec<String>,
}

use anyhow::{anyhow, Context, Result};
use inkwell::passes::PassBuilderOptions;
use inkwell::targets::{
    CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetTriple,
};
use inkwell::OptimizationLevel;
use tempfile::TempDir;

use crate::middle::ir::ir::ModuleIR;

use analysis::analyze_module;
use codegen::Emitter;
use linker::link_executable;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const TARGET_TRIPLE: &str = "x86_64-unknown-linux-gnu";
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const TARGET_CPU: &str = "x86-64";

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const TARGET_TRIPLE: &str = "aarch64-apple-darwin";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const TARGET_CPU: &str = "apple-m1";

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const TARGET_TRIPLE: &str = "x86_64-pc-windows-msvc";
#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const TARGET_CPU: &str = "x86-64";

fn initialize_host_target() {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    Target::initialize_x86(&InitializationConfig::default());
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    Target::initialize_aarch64(&InitializationConfig::default());
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    Target::initialize_x86(&InitializationConfig::default());
}

fn host_reloc_mode() -> RelocMode {
    #[cfg(target_os = "windows")]
    {
        RelocMode::Default
    }
    #[cfg(not(target_os = "windows"))]
    {
        RelocMode::PIC
    }
}

/// 将最终模块 IR 编译为宿主原生可执行文件（Linux x86-64 / macOS arm64 / Windows x86-64）。
///
/// `optimize` 为 false 时保留 O0，true 时运行 LLVM `default<O2>`。
/// 所有输出在链接成功后原子替换既有文件。
pub fn compile_ir_to_executable(
    ir: &ModuleIR,
    source_name: &str,
    output: &Path,
    optimize: bool,
) -> Result<()> {
    compile_ir_to_executable_with_options(
        ir,
        source_name,
        output,
        optimize,
        &NativeLinkOptions::default(),
    )
}

/// 将最终模块 IR 编译并链接为宿主原生可执行文件，支持附加静态/动态 C 库与搜索路径。
pub fn compile_ir_to_executable_with_options(
    ir: &ModuleIR,
    source_name: &str,
    output: &Path,
    optimize: bool,
    link_options: &NativeLinkOptions,
) -> Result<()> {
    let analysis = analyze_module(ir, source_name)?;
    let ffi_link_libs = analysis.ffi_link_libs.clone();
    // 目标机器在**发射前**建好：模块的 triple 与数据布局要跟着它落定，闭包环境的
    // 字节大小（`store size`）因此与最终目标机器同一份 ABI。
    initialize_host_target();
    let triple = TargetTriple::create(TARGET_TRIPLE);
    let target = Target::from_triple(&triple)
        .map_err(|e| anyhow!("failed to select LLVM target {TARGET_TRIPLE}: {e}"))?;
    let level = if optimize {
        OptimizationLevel::Aggressive
    } else {
        OptimizationLevel::None
    };
    let machine = target
        .create_target_machine(
            &triple,
            TARGET_CPU,
            "",
            level,
            host_reloc_mode(),
            CodeModel::Default,
        )
        .ok_or_else(|| anyhow!("failed to create LLVM target machine for {TARGET_TRIPLE}"))?;
    let context = inkwell::context::Context::create();
    let emitter = Emitter::new(
        &context,
        analysis,
        source_name,
        &triple,
        machine.get_target_data(),
    )?;
    let module = emitter.emit(ir)?;
    module.verify().map_err(|_| {
        anyhow!(
            "native AOT LLVM verification failed for {source_name}; the module is outside the native AOT support set"
        )
    })?;
    if optimize {
        let passes = PassBuilderOptions::create();
        passes.set_verify_each(true);
        module
            .run_passes("default<O2>", &machine, passes)
            .map_err(|e| anyhow!("LLVM O2 pipeline failed: {e}"))?;
        module.verify().map_err(|_| {
            anyhow!(
                "native AOT LLVM verification failed for {source_name} after optimization; the module is outside the native AOT support set"
            )
        })?;
    }

    let work = TempDir::new().context("failed to create LLVM object scratch directory")?;
    let object = work.path().join(if cfg!(target_os = "windows") {
        "module.obj"
    } else {
        "module.o"
    });
    machine
        .write_to_file(&module, FileType::Object, &object)
        .map_err(|e| anyhow!("failed to emit native object {}: {e}", object.display()))?;
    let linker = std::env::var_os("YAOXIANG_CC").unwrap_or_else(default_native_c_driver);
    let source_dir = Path::new(source_name).parent();
    link_executable(
        &object,
        output,
        &linker,
        source_dir,
        &ffi_link_libs,
        &link_options.search_paths,
        &link_options.link_libs,
    )
}

/// 默认的系统 C 工具链驱动。Windows 用 clang-cl，与 LLVM 同源并自带
/// MSVC 工具链发现；Linux/macOS 沿用 `cc`。
fn default_native_c_driver() -> OsString {
    #[cfg(target_os = "windows")]
    {
        if let Some(prefix) = std::env::var_os("LLVM_SYS_231_PREFIX") {
            let candidate = Path::new(&prefix).join("bin").join("clang-cl.exe");
            if candidate.is_file() {
                return candidate.into_os_string();
            }
        }
        OsString::from("clang-cl")
    }
    #[cfg(not(target_os = "windows"))]
    {
        OsString::from("cc")
    }
}

/// 测试辅助：执行分析、发射与 LLVM `verify`，返回可读 LLVM IR 文本（不落盘/不链接）。
#[cfg(test)]
pub(super) fn emit_ir_text_for_test(
    ir: &ModuleIR,
    source_name: &str,
) -> Result<String> {
    let analysis = analyze_module(ir, source_name)?;
    initialize_host_target();
    let triple = TargetTriple::create(TARGET_TRIPLE);
    let target = Target::from_triple(&triple)
        .map_err(|e| anyhow!("failed to select LLVM target {TARGET_TRIPLE}: {e}"))?;
    let machine = target
        .create_target_machine(
            &triple,
            TARGET_CPU,
            "",
            OptimizationLevel::None,
            host_reloc_mode(),
            CodeModel::Default,
        )
        .ok_or_else(|| anyhow!("failed to create LLVM target machine for {TARGET_TRIPLE}"))?;
    let context = inkwell::context::Context::create();
    let emitter = Emitter::new(
        &context,
        analysis,
        source_name,
        &triple,
        machine.get_target_data(),
    )?;
    let module = emitter.emit(ir)?;
    module
        .verify()
        .map_err(|e| anyhow!("LLVM verify failed in test helper: {e}"))?;
    Ok(module.print_to_string().to_string())
}
