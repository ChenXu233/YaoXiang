//! MCP 项目根识别与防穿越路径解析（RFC-035）。

use std::path::{Component, Path, PathBuf};

/// MCP 工具级错误（返回 `isError: true`，附带 `MCP-*` 错误码）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpError {
    pub code: &'static str,
    pub message: String,
}

impl McpError {
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self {
            code: "MCP-INVALID-INPUT",
            message: message.into(),
        }
    }

    pub fn path_outside_project(message: impl Into<String>) -> Self {
        Self {
            code: "MCP-PATH-OUTSIDE-PROJECT",
            message: message.into(),
        }
    }

    pub fn project_not_found(message: impl Into<String>) -> Self {
        Self {
            code: "MCP-PROJECT-NOT-FOUND",
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "MCP-INTERNAL",
            message: message.into(),
        }
    }
}

impl std::fmt::Display for McpError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for McpError {}

/// 项目根识别来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectRootSource {
    /// 命令行 `--project-root` 显式指定
    CliFlag,
    /// 从当前工作目录向上自动发现 `yaoxiang.toml`
    AutoDetected,
    /// 回退到当前工作目录
    FallbackCwd,
}

/// 经防穿越校验后的项目内安全路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPath {
    /// 相对项目根的规范相对路径（POSIX 斜杠，便于 AI Agent 阅读）
    pub relative: String,
    /// 规范化后的绝对路径
    pub absolute: PathBuf,
}

/// MCP 会话绑定的项目根目录。
#[derive(Debug, Clone)]
pub struct ProjectRoot {
    /// 规范化绝对路径
    pub root: PathBuf,
    /// 识别来源
    pub source: ProjectRootSource,
}

impl ProjectRoot {
    /// 按 RFC-035 优先级识别项目根：`--project-root` > 向上查找 `yaoxiang.toml` > cwd。
    pub fn detect(cli_override: Option<PathBuf>) -> Result<Self, McpError> {
        if let Some(dir) = cli_override {
            let canonical = std::fs::canonicalize(&dir).map_err(|err| {
                McpError::project_not_found(format!(
                    "cannot access project root '{}': {err}",
                    dir.display()
                ))
            })?;
            if !canonical.is_dir() {
                return Err(McpError::project_not_found(format!(
                    "project root '{}' is not a directory",
                    canonical.display()
                )));
            }
            return Ok(Self {
                root: canonical,
                source: ProjectRootSource::CliFlag,
            });
        }

        let cwd = std::env::current_dir()
            .and_then(std::fs::canonicalize)
            .map_err(|err| {
                McpError::internal(format!("failed to determine current directory: {err}"))
            })?;

        for ancestor in cwd.ancestors() {
            if ancestor
                .join(crate::package::manifest::MANIFEST_FILE)
                .is_file()
            {
                return Ok(Self {
                    root: ancestor.to_path_buf(),
                    source: ProjectRootSource::AutoDetected,
                });
            }
        }

        Ok(Self {
            root: cwd,
            source: ProjectRootSource::FallbackCwd,
        })
    }

    /// 将用户输入路径解析并约束在项目根以内；越界（含 `..` 与符号链接逃逸）一律拒绝。
    pub fn resolve(
        &self,
        file_path: &str,
    ) -> Result<ResolvedPath, McpError> {
        if file_path.trim().is_empty() {
            return Err(McpError::invalid_input("file_path must not be empty"));
        }
        let raw = Path::new(file_path);
        let candidate = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            self.root.join(raw)
        };

        // 先词法规约消解 `missing/../` 等路径折叠，再解析真实符号链接（文件尚未创建时解析最近存在的祖先），
        // 防止通过不存在前段拼接 `../symlink/outside.yx` 绕过 canonicalize。
        let lexically_clean = lexical_normalize(&candidate);
        let normalized = canonicalize_with_existing_ancestor(&lexically_clean)?;

        if !normalized.starts_with(&self.root) {
            return Err(McpError::path_outside_project(format!(
                "path '{}' resolves outside project root '{}'",
                file_path,
                self.root.display()
            )));
        }

        let rel = normalized
            .strip_prefix(&self.root)
            .unwrap_or(&normalized)
            .to_string_lossy()
            .replace('\\', "/");

        Ok(ResolvedPath {
            relative: rel,
            absolute: normalized,
        })
    }
}

fn canonicalize_with_existing_ancestor(path: &Path) -> Result<PathBuf, McpError> {
    if let Ok(abs) = std::fs::canonicalize(path) {
        return Ok(abs);
    }
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path;
    while let Some(parent) = current.parent() {
        if let Some(name) = current.file_name() {
            suffix.push(name.to_os_string());
        }
        if let Ok(canon_parent) = std::fs::canonicalize(parent) {
            let mut resolved = canon_parent;
            for seg in suffix.into_iter().rev() {
                resolved.push(seg);
            }
            return Ok(resolved);
        }
        current = parent;
    }
    Err(McpError::path_outside_project(format!(
        "failed to resolve canonical ancestor for '{}'",
        path.display()
    )))
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}
