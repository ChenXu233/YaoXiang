//! 系统 C 工具链与原子产物替换。这里不负责语言代码生成。

use std::ffi::OsStr;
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
    let runtime_o = work.path().join("yx_runtime.o");
    fs::write(&runtime_c, RUNTIME_C).context("failed to write native runtime source")?;

    run_tool(
        Command::new(linker)
            .arg("-std=c11")
            .arg("-O2")
            .arg("-fPIC")
            .arg("-c")
            .arg(&runtime_c)
            .arg("-o")
            .arg(&runtime_o),
        linker,
    )?;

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

    let mut link_cmd = Command::new(linker);
    link_cmd.arg(object).arg(&runtime_o);

    for dir in search_paths {
        link_cmd.arg("-L").arg(dir);
    }

    // 合并模块声明的 `Native.c(...)` 库与 CLI `-l/--link-lib` 参数（保序去重）：
    // - 含路径分隔符或以 `.a`/`.o`/`.dylib`/`.so`/`.lib` 结尾 → 视为静态归档/对象/库文件路径，
    //   优先按原路径、其次按源文件所在目录解析后直接作为链接输入（支持 C/Rust `.a` 静态链接）；
    // - 其余裸名（如 `sqlite3` / `libsqlite3`）→ 归一化为 `-l<name>`（跳过系统默认 `libc`）。
    let mut seen_libs: Vec<String> = Vec::new();
    for raw in ffi_libs.iter().chain(extra_libs.iter()) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || seen_libs.iter().any(|s| s == trimmed) {
            continue;
        }
        seen_libs.push(trimmed.to_string());
        if is_direct_link_artifact(trimmed) {
            let resolved = resolve_artifact_path(trimmed, source_dir, search_paths)?;
            link_cmd.arg(resolved);
        } else {
            let short = normalize_short_lib_name(trimmed);
            if matches!(short, "" | "c" | "System" | "m") {
                continue;
            }
            link_cmd.arg(format!("-l{short}"));
        }
    }

    // 运行时用到的数学函数（批次 4.5 的 `fmod`）在 libm 里：显式链接，
    // 不依赖目标环境的默认库组合。
    link_cmd.arg("-lm").arg("-o").arg(&temporary_path);

    run_tool(&mut link_cmd, linker)?;
    temporary_path.persist(output).map_err(|e| {
        anyhow!(
            "failed to replace native output {} with completed link result: {}",
            output.display(),
            e.error
        )
    })?;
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
        return Ok(p.to_path_buf());
    }
    if let Some(dir) = source_dir {
        let cand = dir.join(p);
        if cand.exists() {
            return Ok(cand);
        }
    }
    for dir in search_paths {
        let cand = dir.join(p);
        if cand.exists() {
            return Ok(cand);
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
