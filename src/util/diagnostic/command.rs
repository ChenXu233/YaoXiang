use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Safely canonicalize a path, falling back to an absolute path derived
/// from the current directory when `canonicalize` fails (e.g. path does
/// not yet exist on disk).
fn safe_canonicalize(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(path)
        }
    })
}

#[cfg(feature = "cli")]
use super::check_files_with_diagnostics;
#[cfg(feature = "cli")]
use super::{CheckResult, EmitterConfig, TextEmitter};
use super::{ErrorCodeDefinition, ErrorInfo, I18nRegistry, JsonEmitter};

#[cfg(feature = "cli")]
#[allow(clippy::too_many_arguments)]
pub fn run_check_command_once(
    paths: &[PathBuf],
    excludes: &[PathBuf],
    allow: &[String],
    json: bool,
    use_colors: bool,
    no_progress: bool,
    deny_shadowing: bool,
    verify: Option<crate::frontend::config::VerifyLevel>,
) -> Result<(usize, usize)> {
    let paths = normalize_check_paths(paths)?;
    let files = collect_yx_files_from_paths(&paths, excludes)?;
    if files.is_empty() {
        return Err(anyhow::anyhow!("No .yx files found in provided paths"));
    }

    if !json && !no_progress {
        eprintln!("Checking {} file(s)...", files.len());
    }

    // #471：与 run 臂同一份发现规则——读 cwd 的 yaoxiang.toml，把 [mono] 闸门
    // 灌进 check 链。同一 cwd 下 check 与 run 必须读到同一个上限；文件存在但
    // 不可读 = 显式报错（#520 与 run 同口径），不存在 = 合法默认。
    let mut compile_config = crate::util::config::load_project_config_from(std::path::Path::new(
        crate::package::manifest::MANIFEST_FILE,
    ))
    .with_context(|| "读取项目配置 yaoxiang.toml 失败")?
    .compile_config();
    if let Some(level) = verify {
        compile_config.verify = level;
    }

    let mut result = check_files_with_diagnostics(&files, compile_config)?;
    // --allow（issue #499，用户 2026-10-24 裁决 A）：唯一过滤闸，必须先于全部
    // 消费面——文本渲染、JSON 输出、--deny-shadowing 升级判定、返回给 main 的
    // 计数（main.rs 据此做 --deny-warnings 退出码判定）。被允许的码对用户
    // 完全不可见：不输出、不计数、不触发任何升级。allow 为空时是零开销
    // 无操作（不带 --allow 的行为逐字不变）。
    result.suppress_codes(allow);

    if json {
        output_check_json(&result)?;
    } else {
        let emitter = TextEmitter::with_config(EmitterConfig {
            use_colors,
            ..Default::default()
        });
        for entry in &result.diagnostics {
            let source_file = result.source_files.get(&entry.file);
            let output = emitter.render_with_source(&entry.diagnostic, source_file);
            eprintln!("\n{}", output);
        }

        if !no_progress {
            if result.error_count == 0 {
                eprintln!("Type check passed ({} file(s))", files.len());
            }
            eprintln!(
                "Summary: {} error(s), {} warning(s)",
                result.error_count, result.warning_count
            );
        }
    }

    // RFC-014 §项目模式：--deny-shadowing 把 W1006 遮蔽警告升级为失败
    //（诊断保持 W 级输出原文；此处仅决定退出码）
    if deny_shadowing {
        let shadows = result
            .diagnostics
            .iter()
            .filter(|d| d.diagnostic.code == "W1006")
            .count();
        if shadows > 0 {
            anyhow::bail!(
                "check failed: {shadows} local module(s) shadow vendored dependencies (--deny-shadowing)"
            );
        }
    }

    Ok((result.error_count, result.warning_count))
}

pub fn render_explain_output(
    code: &str,
    json: bool,
    lang_code: Option<&str>,
) -> Result<Option<String>> {
    let Some(definition) = ErrorCodeDefinition::find(code) else {
        return Ok(None);
    };

    // 语言解析：显式传入的 --lang 优先；未传时用 i18n 解析出的**诊断语言**
    // （env YAOXIANG_LANG > 配置 error-lang > lang > fallback）。
    //
    // 顶层 `-L/--lang` 在 main() 开头经 `set_lang_from_string` 写入
    // YAOXIANG_LANG，而这里此前硬编码 `unwrap_or("zh")`，于是 explain
    // 子命令把顶层 -L 与 YAOXIANG_LANG 一起丢弃：`-L en explain <码>`
    // 实测 145/150 个码输出中文。
    // RFC-013「yaoxiang explain Command」规定 `--lang` 默认 en-US，
    // 且不带 --lang 的 `yaoxiang explain E1001` 示例即为英文输出。
    let lang_code: &str = match lang_code {
        Some(explicit) => explicit,
        None => crate::util::i18n::error_lang(),
    };
    let i18n = I18nRegistry::new(lang_code);
    let info = i18n.get_info(code).unwrap_or(ErrorInfo {
        title: "",
        help: "",
        example: None,
        error_output: None,
    });
    let template = i18n.get_template(code).unwrap_or("");

    if json {
        #[derive(Serialize)]
        struct ExplainOutput<'a> {
            code: &'static str,
            category: String,
            title: &'a str,
            template: &'a str,
            help: &'a str,
            example: Option<&'a str>,
            error_output: Option<&'a str>,
            // RFC-013「JSON 输出格式」最后一个字段：语言是运行期由
            // CLI > env > 配置 > 默认链解析出来的，JSON 消费者需要知道
            // 上面各文本字段实际用的语言，故输出解析结果而非请求值。
            language: &'a str,
        }

        let output = ExplainOutput {
            code: definition.code,
            category: definition.category.to_string(),
            title: info.title,
            template,
            help: info.help,
            example: info.example,
            error_output: info.error_output,
            language: lang_code,
        };

        Ok(Some(serde_json::to_string_pretty(&output)?))
    } else {
        let mut lines = vec![
            format!("Error {}", definition.code),
            format!("Category: {}", definition.category),
            format!("Title: {}", info.title),
            format!("Message Template: {}", template),
        ];
        if !info.help.is_empty() {
            lines.push(format!("Help: {}", info.help));
        }
        if let Some(example) = info.example {
            lines.push(format!("\nExample:\n{}", example));
        }
        if let Some(output) = info.error_output {
            lines.push(format!("\nExpected Output:\n{}", output));
        }
        Ok(Some(lines.join("\n")))
    }
}

fn collect_yx_files_from_paths(
    paths: &[PathBuf],
    excludes: &[PathBuf],
) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let excludes = normalize_exclude_paths(excludes)?;

    for path in paths {
        if !path.exists() {
            return Err(anyhow::anyhow!("Path does not exist: {}", path.display()));
        }
        // issue #463：显式给出的路径只受 `--exclude` 约束。默认排除表（`.git` /
        // `.yaoxiang` / `target`）描述的是「遍历时该跳过哪些子项」，不是「用户点名
        // 要看的路径也要拒绝」——否则 AGENTS.md 团队编排约定「验证证据」指定的探针位置
        // （`target/yx-scratch/<batch>/`）无法直接跑。判据序：`--exclude` >
        // 显式路径 > 默认排除表。
        if is_user_excluded(path, &excludes) {
            continue;
        }

        if path.is_file() {
            if path.extension().map(|e| e == "yx").unwrap_or(false) {
                files.push(safe_canonicalize(path));
            }
        } else if path.is_dir() {
            collect_yx_files_recursive_with_excludes(path, &excludes, &mut files)?;
        }
    }

    files.sort();
    files.dedup();
    Ok(files)
}

/// 递归收集目录下的 `.yx`。**入口目录由调用方判定**（显式路径只受 `--exclude`
/// 约束，见上），递归过程中遇到的默认排除目录（`.git` / `.yaoxiang` / `target`）
/// 仍照旧跳过——「探针放 `target/` 下不进语料」这条性质由它保证。
fn collect_yx_files_recursive_with_excludes(
    dir: &Path,
    excludes: &[PathBuf],
    files: &mut Vec<PathBuf>,
) -> Result<()> {
    for entry in std::fs::read_dir(dir)
        .with_context(|| format!("Failed to read directory: {}", dir.display()))?
    {
        let entry = entry?;
        let path = entry.path();

        if is_default_excluded_child(&path) || is_user_excluded(&path, excludes) {
            continue;
        }

        if path.is_dir() {
            collect_yx_files_recursive_with_excludes(&path, excludes, files)?;
        } else if path.extension().map(|e| e == "yx").unwrap_or(false) {
            files.push(safe_canonicalize(&path));
        }
    }

    Ok(())
}

#[cfg(feature = "cli")]
fn default_check_path() -> Result<PathBuf> {
    let cwd = std::env::current_dir().context("Failed to get current directory")?;

    for dir in cwd.ancestors() {
        if dir.join(crate::package::manifest::MANIFEST_FILE).exists() {
            return Ok(dir.to_path_buf());
        }
    }

    Ok(cwd)
}

#[cfg(feature = "cli")]
fn normalize_check_paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if paths.is_empty() {
        return Ok(vec![default_check_path()?]);
    }

    let cwd = std::env::current_dir().context("Failed to get current directory")?;
    Ok(paths
        .iter()
        .map(|p| {
            if p.is_absolute() {
                p.clone()
            } else {
                cwd.join(p)
            }
        })
        .collect())
}

/// 规范化 `--exclude` 路径：与 [`is_user_excluded`] 的比较基准**同源**。
///
/// 两侧都必须过 [`safe_canonicalize`]：Windows 上 `canonicalize` 产出 `\\?\` 前缀的
/// verbatim 路径，而 `cwd.join(p)` 是平面路径，`starts_with` 永不成立——排除表会
/// 恒空（`--exclude` 静默失效，issue `#463` 顺路发现并一并修）。
fn normalize_exclude_paths(excludes: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let cwd = std::env::current_dir().context("Failed to get current directory")?;
    Ok(excludes
        .iter()
        .map(|p| {
            let absolute = if p.is_absolute() {
                p.clone()
            } else {
                cwd.join(p)
            };
            safe_canonicalize(&absolute)
        })
        .collect())
}

/// 默认排除的目录名判据——只看**子项自己的名字**，不看祖先路径。
///
/// 两条边界（issue `#463`）：
/// - 不作用于用户显式给出的路径（`collect_yx_files_from_paths` 只对它套 `--exclude`）；
/// - 遍历时判的是 `file_name`，否则「显式给出 `target/…` 下的目录」时，其所有后代
///   都会因绝对路径含 `target` 而被连带跳过（首版修法即栽在这里）。
///
/// 于是「探针放 `target/yx-scratch/<batch>/` 下不进语料」仍成立：项目根遍历到
/// `target/` 这一级就停了。
fn is_default_excluded_child(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        let name = name.to_string_lossy();
        name == ".git" || name == ".yaoxiang" || name == "target"
    })
}

/// 用户 `--exclude` 判据（规范化前后缀比对）。
///
/// 与默认排除表的分工见 [`is_default_excluded_child`]：本判据对**显式路径与
/// 遍历子项一视同仁**，默认排除表只作用于遍历子项（issue #463）。
fn is_user_excluded(
    path: &Path,
    excludes: &[PathBuf],
) -> bool {
    let absolute = safe_canonicalize(path);

    excludes
        .iter()
        .any(|excluded| absolute.starts_with(excluded))
}

#[derive(Serialize)]
struct CheckJsonDiagnostic {
    file: String,
    severity: String,
    code: String,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    help: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    counterexample: Option<crate::util::diagnostic::Counterexample>,
    line: usize,
    column: usize,
    end_line: usize,
    end_column: usize,
    lsp: Value,
}

#[derive(Serialize)]
struct CheckJsonOutput {
    error_count: usize,
    warning_count: usize,
    diagnostics: Vec<CheckJsonDiagnostic>,
}

#[cfg(feature = "cli")]
fn output_check_json(result: &CheckResult) -> Result<()> {
    let diagnostics = result
        .diagnostics
        .iter()
        .map(|entry| {
            let (line, column, end_line, end_column) = entry
                .diagnostic
                .span
                .map(|span| {
                    (
                        span.start.line,
                        span.start.column,
                        span.end.line,
                        span.end.column,
                    )
                })
                .unwrap_or((0, 0, 0, 0));

            let lsp: Value = serde_json::from_str(&JsonEmitter::render(&entry.diagnostic))
                .unwrap_or_else(|e| {
                    tracing::warn!("Failed to serialize diagnostic to JSON: {}", e);
                    serde_json::json!({})
                });

            CheckJsonDiagnostic {
                file: entry.file.clone(),
                severity: entry.diagnostic.severity.to_string(),
                code: entry.diagnostic.code.clone(),
                message: entry.diagnostic.message.clone(),
                help: (!entry.diagnostic.help.is_empty()).then(|| entry.diagnostic.help.clone()),
                counterexample: entry.diagnostic.counterexample.clone(),
                line,
                column,
                end_line,
                end_column,
                lsp,
            }
        })
        .collect();

    let payload = CheckJsonOutput {
        error_count: result.error_count,
        warning_count: result.warning_count,
        diagnostics,
    };

    println!("{}", serde_json::to_string_pretty(&payload)?);
    Ok(())
}
