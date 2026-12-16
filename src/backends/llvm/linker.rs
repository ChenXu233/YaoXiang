//! 系统 C 工具链与原子产物替换。这里不负责语言代码生成。

use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use anyhow::{anyhow, bail, Context, Result};
use tempfile::{NamedTempFile, TempDir};

const RUNTIME_C: &str = include_str!("runtime.c");

pub(super) fn link_executable(
    object: &Path,
    output: &Path,
    linker: &OsStr,
) -> Result<()> {
    let work = TempDir::new().context("failed to create native build scratch directory")?;
    let runtime_c = work.path().join("yx_runtime.c");
    let runtime_o = work.path().join(if cfg!(target_os = "windows") {
        "yx_runtime.obj"
    } else {
        "yx_runtime.o"
    });
    fs::write(&runtime_c, RUNTIME_C).context("failed to write native runtime source")?;
    compile_runtime(linker, &runtime_c, &runtime_o)?;

    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let temporary = NamedTempFile::new_in(parent).with_context(|| {
        format!(
            "failed to create temporary executable next to {}",
            output.display()
        )
    })?;
    let temporary_path = temporary.into_temp_path();
    fs::remove_file(&temporary_path).with_context(|| {
        format!(
            "failed to prepare temporary output {}",
            temporary_path.display()
        )
    })?;

    link_objects(linker, object, &runtime_o, &temporary_path)?;
    temporary_path.persist(output).map_err(|e| {
        anyhow!(
            "failed to replace native output {} with completed link result: {}",
            output.display(),
            e.error
        )
    })?;
    Ok(())
}

/// 编译随产物打包的最小 C 运行时。Linux/macOS 走 cc 的 GCC/Clang 驱动参数；
/// Windows 走 clang-cl 的 MSVC 兼容参数（同一份 runtime.c，由平台宏适配）。
fn compile_runtime(
    linker: &OsStr,
    runtime_c: &Path,
    runtime_o: &Path,
) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut fo = OsString::from("/Fo:");
        fo.push(runtime_o);
        run_tool(
            Command::new(linker)
                .arg("/nologo")
                .arg("/O2")
                .arg("/c")
                .arg(runtime_c)
                .arg(fo),
            linker,
        )?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        run_tool(
            Command::new(linker)
                .arg("-std=c11")
                .arg("-O2")
                .arg("-fPIC")
                .arg("-c")
                .arg(runtime_c)
                .arg("-o")
                .arg(runtime_o),
            linker,
        )?;
    }
    Ok(())
}

/// 把 LLVM 目标文件与运行时目标文件链接成最终可执行文件。
fn link_objects(
    linker: &OsStr,
    object: &Path,
    runtime_o: &Path,
    output: &Path,
) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut fe = OsString::from("/Fe:");
        fe.push(output);
        run_tool(
            Command::new(linker)
                .arg("/nologo")
                .arg(object)
                .arg(runtime_o)
                .arg(fe),
            linker,
        )?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        run_tool(
            Command::new(linker)
                .arg(object)
                .arg(runtime_o)
                // 运行时用到的数学函数（批次 4.5 的 `fmod`）在 libm 里：显式链接，
                // 不依赖目标环境的默认库组合。
                .arg("-lm")
                .arg("-o")
                .arg(output),
            linker,
        )?;
    }
    Ok(())
}
fn run_tool(
    command: &mut Command,
    program: &OsStr,
) -> Result<Output> {
    let printable = PathBuf::from(program).display().to_string();
    let output = command.output().map_err(|e| {
        anyhow!(
            "failed to start native toolchain driver {printable:?}: {e}; install a C compiler or set YAOXIANG_CC"
        )
    })?;
    if !output.status.success() {
        bail!(
            "native toolchain driver {printable:?} failed with {}:\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output)
}
