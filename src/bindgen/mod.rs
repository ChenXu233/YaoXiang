//! RFC-026b `yx-bindgen`：C 头文件 → YaoXiang `.yx` FFI 绑定生成器。
//!
//! 职责单一：解析 C 头文件、按目标平台 ABI 计算透明结构体布局、生成可审计的 `.yx` 绑定草稿。
//! 不猜测所有权，不绕过类型系统，不依赖外部 `libclang` 动态库即可开箱运行（可选 `--preprocess` 调 `cc -E -P`）。

pub mod emit;
pub mod parser;
pub mod target;

#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

pub use emit::GeneratedBindings;
pub use parser::{parse_c_header, ParsedHeader};
pub use target::{FieldLayout, StructAbiLayout, TargetAbi};

/// `yx-bindgen` 执行配置。
#[derive(Debug, Clone)]
pub struct BindgenConfig {
    /// 输入 C 头文件（`.h`）路径。
    pub header: PathBuf,
    /// 目标库标识（`libsqlite3` / `sqlite3` / 静态库 `libdemo.a` 路径等），写入 `Native.c(...)`。
    pub lib: String,
    /// 可选输出 `.yx` 文件路径（`None` 时输出到 stdout）。
    pub output: Option<PathBuf>,
    /// 目标平台 ABI（默认宿主平台）。
    pub target: TargetAbi,
    /// 可选自定义库绑定变量名（默认按 `--lib` 推导）。
    pub lib_var: Option<String>,
    /// 是否先调用系统 C 预处理器（`cc -E -P`）展开宏与 `#include`。
    pub preprocess: bool,
    /// 预处理时附加的 `-I` 头文件搜索目录。
    pub include_dirs: Vec<PathBuf>,
}

/// 从内存 C 头文件源码直接生成绑定（单测与库调用入口）。
pub fn generate_from_header_text(
    header_text: &str,
    header_display: &str,
    lib: &str,
    lib_var: Option<&str>,
    target: TargetAbi,
) -> Result<GeneratedBindings> {
    if lib.trim().is_empty() {
        bail!("--lib must not be empty");
    }
    let parsed = parse_c_header(header_text);
    emit::emit_yx_bindings(&parsed, header_display, lib, lib_var, target)
}

/// 读取头文件（按需预处理），生成绑定并在指定 `output` 时落盘。
pub fn generate_bindings(config: &BindgenConfig) -> Result<GeneratedBindings> {
    if !config.header.is_file() {
        bail!("header file does not exist: {}", config.header.display());
    }
    let source = if config.preprocess {
        preprocess_header(&config.header, &config.include_dirs)?
    } else {
        fs::read_to_string(&config.header)
            .with_context(|| format!("failed to read C header {}", config.header.display()))?
    };

    let header_display = config
        .header
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("header.h");
    let generated = generate_from_header_text(
        &source,
        header_display,
        &config.lib,
        config.lib_var.as_deref(),
        config.target,
    )?;

    if let Some(output) = &config.output {
        if paths_refer_to_same_file(&config.header, output) {
            bail!(
                "refusing to overwrite input header file {} with generated bindings",
                config.header.display()
            );
        }
        if let Some(parent) = output.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).with_context(|| {
                format!("failed to create output directory {}", parent.display())
            })?;
        }
        fs::write(output, &generated.code)
            .with_context(|| format!("failed to write bindings to {}", output.display()))?;
    }

    Ok(generated)
}

fn paths_refer_to_same_file(
    header: &Path,
    output: &Path,
) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(h_meta), Ok(o_meta)) = (fs::metadata(header), fs::metadata(output)) {
            if h_meta.dev() == o_meta.dev() && h_meta.ino() == o_meta.ino() {
                return true;
            }
        }
    }
    let Ok(canon_header) = fs::canonicalize(header) else {
        return header == output;
    };
    if let Ok(canon_output) = fs::canonicalize(output) {
        return canon_header == canon_output;
    }
    if let (Some(parent), Some(file_name)) = (output.parent(), output.file_name()) {
        let dir = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        if let Ok(canon_parent) = fs::canonicalize(dir) {
            return canon_header == canon_parent.join(file_name);
        }
    }
    false
}

fn preprocess_header(
    header: &Path,
    include_dirs: &[PathBuf],
) -> Result<String> {
    let cc = std::env::var_os("YAOXIANG_CC").unwrap_or_else(|| OsString::from("cc"));
    let mut cmd = Command::new(&cc);
    cmd.arg("-E").arg("-P");
    for inc in include_dirs {
        cmd.arg("-I").arg(inc);
    }
    cmd.arg(header);
    let out = cmd.output().with_context(|| {
        format!(
            "failed to invoke C preprocessor {:?}; omit --preprocess or set YAOXIANG_CC",
            cc
        )
    })?;
    if !out.status.success() {
        bail!(
            "C preprocessor {:?} failed for {}:\n{}",
            cc,
            header.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    String::from_utf8(out.stdout).context("C preprocessor emitted non-UTF-8 output")
}
