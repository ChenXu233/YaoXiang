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
    source_dir: Option<&Path>,
    ffi_libs: &[String],
    search_paths: &[PathBuf],
    extra_libs: &[String],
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

    link_objects(
        linker,
        object,
        &runtime_o,
        &temporary_path,
        source_dir,
        ffi_libs,
        search_paths,
        extra_libs,
    )?;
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

/// 把 LLVM 目标文件与运行时目标文件链接成最终可执行文件，并带上 FFI 的库参数。
#[allow(clippy::too_many_arguments)]
fn link_objects(
    linker: &OsStr,
    object: &Path,
    runtime_o: &Path,
    temporary_path: &Path,
    source_dir: Option<&Path>,
    ffi_libs: &[String],
    search_paths: &[PathBuf],
    extra_libs: &[String],
) -> Result<()> {
    #[cfg(not(target_os = "windows"))]
    {
        let mut link_cmd = Command::new(linker);
        link_cmd.arg(object).arg(runtime_o);

        for dir in search_paths {
            link_cmd.arg("-L").arg(dir);
        }

        // 1) 模块声明的 `Native.c(...)` 库（去重保序）；
        // 2) CLI `-l/--link-lib` 显式参数（保留重复与顺序，支持静态归档 `A B A` 循环依赖）。
        let mut seen_ffi_libs: Vec<String> = Vec::new();
        let mut push_link_item = |raw: &str| -> Result<()> {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(());
            }
            if is_direct_link_artifact(trimmed) {
                let resolved = resolve_artifact_path(trimmed, source_dir, search_paths)?;
                link_cmd.arg(resolved);
            } else {
                let short = normalize_short_lib_name(trimmed);
                if matches!(short, "" | "c" | "System" | "m") {
                    return Ok(());
                }
                link_cmd.arg(format!("-l{short}"));
            }
            Ok(())
        };
        for raw in ffi_libs {
            let trimmed = raw.trim();
            if trimmed.is_empty() || seen_ffi_libs.iter().any(|s| s == trimmed) {
                continue;
            }
            seen_ffi_libs.push(trimmed.to_string());
            push_link_item(trimmed)?;
        }
        for raw in extra_libs {
            push_link_item(raw)?;
        }

        // 运行时用到的数学函数（批次 4.5 的 `fmod`）在 libm 里：显式链接，
        // 不依赖目标环境的默认库组合。
        link_cmd.arg("-lm").arg("-o").arg(temporary_path);

        run_tool(&mut link_cmd, linker)?;
    }
    #[cfg(target_os = "windows")]
    {
        let mut link_cmd = Command::new(linker);
        link_cmd.arg("/nologo").arg(object).arg(runtime_o);
        let mut fe = OsString::from("/Fe:");
        fe.push(temporary_path);
        link_cmd.arg(fe);

        let mut link_args: Vec<OsString> = Vec::new();
        for dir in search_paths {
            let mut arg = OsString::from("/LIBPATH:");
            arg.push(dir);
            link_args.push(arg);
        }

        let mut seen_ffi_libs: Vec<String> = Vec::new();
        let mut push_link_item = |raw: &str| -> Result<()> {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Ok(());
            }
            if is_direct_link_artifact(trimmed) {
                let resolved = resolve_artifact_path(trimmed, source_dir, search_paths)?;
                link_args.push(resolved.into_os_string());
            } else {
                let short = normalize_short_lib_name(trimmed);
                if matches!(short, "" | "c" | "System" | "m") {
                    return Ok(());
                }
                link_args.push(OsString::from(format!("{short}.lib")));
            }
            Ok(())
        };
        for raw in ffi_libs {
            let trimmed = raw.trim();
            if trimmed.is_empty() || seen_ffi_libs.iter().any(|s| s == trimmed) {
                continue;
            }
            seen_ffi_libs.push(trimmed.to_string());
            push_link_item(trimmed)?;
        }
        for raw in extra_libs {
            push_link_item(raw)?;
        }
        if !link_args.is_empty() {
            link_cmd.arg("/link").args(link_args);
        }
        run_tool(&mut link_cmd, linker)?;
    }
    Ok(())
}

fn is_direct_link_artifact(spec: &str) -> bool {
    spec.contains('/')
        || spec.contains('\\')
        || spec.ends_with(".a")
        || spec.ends_with(".o")
        || spec.ends_with(".so")
        || spec.ends_with(".dylib")
        || spec.ends_with(".lib")
}

fn normalize_short_lib_name(spec: &str) -> &str {
    let stripped = spec.strip_prefix("-l").unwrap_or(spec);
    let stripped = stripped
        .strip_suffix(".dylib")
        .or_else(|| stripped.strip_suffix(".so"))
        .or_else(|| stripped.strip_suffix(".dll"))
        .unwrap_or(stripped);
    stripped.strip_prefix("lib").unwrap_or(stripped)
}

fn resolve_artifact_path(
    spec: &str,
    source_dir: Option<&Path>,
    search_paths: &[PathBuf],
) -> Result<PathBuf> {
    let p = Path::new(spec);
    if p.is_absolute() || p.exists() {
        return Ok(fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
    }
    if let Some(dir) = source_dir {
        let cand = dir.join(p);
        if cand.exists() {
            return Ok(fs::canonicalize(&cand).unwrap_or(cand));
        }
    }
    for dir in search_paths {
        let cand = dir.join(p);
        if cand.exists() {
            return Ok(fs::canonicalize(&cand).unwrap_or(cand));
        }
    }
    bail!(
        "native AOT static/shared FFI library {:?} not found (searched working directory, source directory, and --link-search paths)",
        spec
    );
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
