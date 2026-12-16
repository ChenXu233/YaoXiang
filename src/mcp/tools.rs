//! MCP 工具实现与 JSON Schema 定义（RFC-035 + Phase 3 AI 证明修复闭环）。
//!
//! 7 个工具全部复用既有前端/格式化/诊断/LSP 公共 API，不新增阶段手工接线点：
//! - `parse_source`：纯源码词法与语法解析
//! - `format_source`：纯源码格式化
//! - `check_source`：纯源码静态类型与精化/终止验证（返回结构化 Z3 `counterexample`）
//! - `typecheck`：项目/文件级类型与证明检查（带防路径穿越校验）
//! - `lookup_symbol`：工作区符号模糊检索（复用 `lsp::world::World`）
//! - `find_references`：按名查询符号定义与全工作区引用
//! - `explain_diagnostic`：查询错误码详解与修复建议

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use lsp_types::WorkspaceSymbolParams;
use serde::Serialize;
use serde_json::{json, Value};

use crate::ast::StmtKind;
use crate::formatter::{format_source as run_format_source, FormatError, FormatOptions};
use crate::frontend::config::{CompileConfig, VerifyLevel};
use crate::frontend::core::lexer::tokenize;
use crate::frontend::core::parser::parse;
use crate::frontend::module::orchestrator;
use crate::lsp::handlers::workspace_symbol::handle_workspace_symbol;
use crate::lsp::uri::{path_to_uri, uri_to_path};
use crate::lsp::world::World;
use crate::mcp::project::{McpError, ProjectRoot};
use crate::util::diagnostic::{render_explain_output, Counterexample, Diagnostic, Severity};

/// 结构化 MCP 诊断（保留 Z3 反例模型与修复帮助，便于 AI Agent 直接生成补丁）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDiagnostic {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    pub code: String,
    pub severity: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
    /// `[start_line, start_col, end_line, end_col]`（1-based；无位置时为 `None`）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub span: Option<[usize; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterexample: Option<Counterexample>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<McpDiagnostic>,
}

impl McpDiagnostic {
    pub fn from_diagnostic(
        diagnostic: &Diagnostic,
        file: Option<String>,
    ) -> Self {
        let span = diagnostic.span.and_then(|s| {
            if s.is_dummy() {
                None
            } else {
                Some([s.start.line, s.start.column, s.end.line, s.end.column])
            }
        });
        Self {
            file,
            code: diagnostic.code.clone(),
            severity: diagnostic.severity.to_string(),
            message: diagnostic.message.clone(),
            help: (!diagnostic.help.is_empty()).then(|| diagnostic.help.clone()),
            span,
            counterexample: diagnostic.counterexample.clone(),
            related: diagnostic
                .related
                .iter()
                .map(|r| Self::from_diagnostic(r, None))
                .collect(),
        }
    }
}

/// 返回全部 MCP 工具的 JSON Schema 描述（`tools/list` 响应体）。
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "parse_source",
            "description": "Parse a YaoXiang source snippet without saving to disk and return top-level item summary plus structured syntax diagnostics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "description": "Complete YaoXiang source code snippet."
                    }
                },
                "required": ["source"]
            }
        },
        {
            "name": "format_source",
            "description": "Format a YaoXiang source snippet using the canonical YaoXiang formatter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "description": "YaoXiang source code snippet to format."
                    },
                    "indent_size": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 16,
                        "description": "Optional indentation width (defaults to 4)."
                    }
                },
                "required": ["source"]
            }
        },
        {
            "name": "check_source",
            "description": "Type-check and verify a transient YaoXiang source snippet (L0/L1/L2) without touching disk, returning structured diagnostics including Z3 SMT counterexamples (variable assignments) for automated AI repair.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "description": "Complete YaoXiang source code snippet to check."
                    },
                    "verify": {
                        "type": "string",
                        "enum": ["l0", "l1", "l2"],
                        "description": "Verification level: l0 (fast, no Z3), l1 (default refinement proofs), l2 (strict termination + dep_core)."
                    }
                },
                "required": ["source"]
            }
        },
        {
            "name": "typecheck",
            "description": "Run project-aware type checking and verification on one or more .yx files inside the project root, returning structured diagnostics with Z3 counterexamples.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Relative or absolute paths within the project root."
                    },
                    "verify": {
                        "type": "string",
                        "enum": ["l0", "l1", "l2"],
                        "description": "Optional verification level override."
                    }
                },
                "required": ["file_paths"]
            }
        },
        {
            "name": "lookup_symbol",
            "description": "Fuzzy-search symbols (functions, types, bindings, stdlib items) across the indexed project workspace by name.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Symbol name or fuzzy query string (empty returns all indexed symbols)."
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "find_references",
            "description": "Find definitions and references for a symbol name across the indexed project workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Exact symbol name to locate definitions and references for."
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "explain_diagnostic",
            "description": "Explain a YaoXiang error or warning code (e.g., E4018, E1002) with title, template, help text, and example.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "code": {
                        "type": "string",
                        "description": "Diagnostic code such as E4018 or W1001."
                    },
                    "lang": {
                        "type": "string",
                        "description": "Optional language tag (e.g., zh-CN, en-US)."
                    }
                },
                "required": ["code"]
            }
        }
    ])
}

/// 分发执行单次 MCP 工具调用，返回工具特定 JSON 数据。
pub fn dispatch_tool(
    name: &str,
    args: &Value,
    project: &ProjectRoot,
    world: &mut World,
    workspace_loaded: &mut bool,
) -> Result<Value, McpError> {
    match name {
        "parse_source" => tool_parse_source(args),
        "format_source" => tool_format_source(args),
        "check_source" => tool_check_source(args),
        "typecheck" => tool_typecheck(args, project),
        "lookup_symbol" => {
            ensure_workspace_indexed(project, world, workspace_loaded);
            tool_lookup_symbol(args, world)
        }
        "find_references" => {
            ensure_workspace_indexed(project, world, workspace_loaded);
            tool_find_references(args, project, world)
        }
        "explain_diagnostic" => tool_explain_diagnostic(args),
        other => Err(McpError::invalid_input(format!("unknown tool '{other}'"))),
    }
}

fn require_string<'a>(
    args: &'a Value,
    field: &str,
) -> Result<&'a str, McpError> {
    args.get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| McpError::invalid_input(format!("missing string field '{field}'")))
}

fn parse_verify_level(args: &Value) -> Result<VerifyLevel, McpError> {
    let Some(raw) = args.get("verify") else {
        return Ok(VerifyLevel::default());
    };
    let Some(text) = raw.as_str() else {
        return Err(McpError::invalid_input(
            "field 'verify' must be one of 'l0', 'l1', 'l2'",
        ));
    };
    match text.to_ascii_lowercase().as_str() {
        "l0" => Ok(VerifyLevel::L0),
        "l1" => Ok(VerifyLevel::L1),
        "l2" => Ok(VerifyLevel::L2),
        _ => Err(McpError::invalid_input(format!(
            "invalid verify level '{text}'; expected 'l0', 'l1', or 'l2'"
        ))),
    }
}

fn tool_parse_source(args: &Value) -> Result<Value, McpError> {
    let source = require_string(args, "source")?;
    let tokens = match tokenize(source) {
        Ok(tokens) => tokens,
        Err(lex_err) => {
            let diag = McpDiagnostic::from_diagnostic(&lex_err.to_diagnostic(), None);
            return Ok(json!({
                "ok": false,
                "itemCount": 0,
                "items": [],
                "diagnostics": [diag],
            }));
        }
    };
    let parsed = parse(&tokens);
    let diagnostics: Vec<McpDiagnostic> = parsed
        .errors
        .iter()
        .map(|err| McpDiagnostic::from_diagnostic(err, None))
        .collect();
    let items: Vec<Value> = parsed
        .module
        .items
        .iter()
        .map(|stmt| {
            json!({
                "kind": statement_kind_name(&stmt.kind),
                "span": [stmt.span.start.line, stmt.span.start.column, stmt.span.end.line, stmt.span.end.column],
            })
        })
        .collect();
    Ok(json!({
        "ok": !parsed.has_errors,
        "itemCount": items.len(),
        "items": items,
        "diagnostics": diagnostics,
    }))
}

fn statement_kind_name(kind: &StmtKind) -> &'static str {
    match kind {
        StmtKind::Expr(_) => "Expr",
        StmtKind::Assign { .. } => "Assign",
        StmtKind::For { .. } => "For",
        StmtKind::TypeDefinition { .. } => "TypeDefinition",
        StmtKind::Use { .. } => "Use",
        StmtKind::If { .. } => "If",
        StmtKind::DestructureAssign { .. } => "DestructureAssign",
        StmtKind::Return(_) => "Return",
        StmtKind::Error(_) => "Error",
    }
}

fn tool_format_source(args: &Value) -> Result<Value, McpError> {
    let source = require_string(args, "source")?;
    let mut options = FormatOptions::default();
    if let Some(indent) = args.get("indent_size") {
        let Some(width) = indent.as_u64() else {
            return Err(McpError::invalid_input(
                "field 'indent_size' must be a positive integer",
            ));
        };
        if !(1..=16).contains(&width) {
            return Err(McpError::invalid_input(
                "field 'indent_size' must be between 1 and 16",
            ));
        }
        options.indent_width = width as usize;
    }

    match run_format_source(source, &options) {
        Ok(formatted) => Ok(json!({
            "ok": true,
            "changed": formatted != source,
            "formatted": formatted,
            "diagnostics": [],
        })),
        Err(FormatError::Semantic(diags)) => {
            let rendered: Vec<McpDiagnostic> = diags
                .iter()
                .map(|d| McpDiagnostic::from_diagnostic(d, None))
                .collect();
            Ok(json!({
                "ok": false,
                "changed": false,
                "formatted": source,
                "diagnostics": rendered,
            }))
        }
        Err(FormatError::FormatterBug { output, .. }) => {
            let rendered: Vec<McpDiagnostic> = output
                .iter()
                .map(|d| McpDiagnostic::from_diagnostic(d, None))
                .collect();
            Ok(json!({
                "ok": false,
                "changed": false,
                "formatted": source,
                "diagnostics": rendered,
            }))
        }
    }
}

fn tool_check_source(args: &Value) -> Result<Value, McpError> {
    let source = require_string(args, "source")?;
    let verify = parse_verify_level(args)?;
    // 独立临时目录（隔离宿主项目的 yaoxiang.toml，退出作用域自动清理），复用 Driver 的 Lsp 分析管线，
    // 并将磁盘发现沙箱收敛在临时目录内。
    let tmp_dir = tempfile::TempDir::new().map_err(|err| {
        McpError::internal(format!("failed to create transient check dir: {err}"))
    })?;
    let snippet_path = tmp_dir.path().join("snippet.yx");
    std::fs::write(&snippet_path, source)
        .map_err(|err| McpError::internal(format!("failed to stage transient snippet: {err}")))?;
    let mut config = CompileConfig {
        verify,
        ..CompileConfig::default()
    };
    config.allowed_root = Some(
        std::fs::canonicalize(tmp_dir.path()).unwrap_or_else(|_| tmp_dir.path().to_path_buf()),
    );
    let analysis = orchestrator::analyze_source_in_project(&snippet_path, source, config)
        .map_err(|err| McpError::internal(format!("source analysis failed: {err}")))?;

    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let diagnostics: Vec<McpDiagnostic> = analysis
        .diagnostics
        .iter()
        .map(|d| {
            if d.severity.is_error() {
                error_count += 1;
            } else if matches!(d.severity, Severity::Warning) {
                warning_count += 1;
            }
            McpDiagnostic::from_diagnostic(d, None)
        })
        .collect();

    Ok(json!({
        "ok": error_count == 0,
        "verifyLevel": format!("{verify:?}").to_lowercase(),
        "errorCount": error_count,
        "warningCount": warning_count,
        "diagnostics": diagnostics,
    }))
}

fn tool_typecheck(
    args: &Value,
    project: &ProjectRoot,
) -> Result<Value, McpError> {
    let Some(raw_paths) = args.get("file_paths").and_then(Value::as_array) else {
        return Err(McpError::invalid_input("missing array field 'file_paths'"));
    };
    if raw_paths.is_empty() {
        return Err(McpError::invalid_input(
            "field 'file_paths' must not be empty",
        ));
    }

    let verify = parse_verify_level(args)?;
    let mut config = crate::util::config::load_project_config_from(
        &project.root.join(crate::package::manifest::MANIFEST_FILE),
    )
    .map(|cfg| cfg.compile_config())
    .unwrap_or_default();
    config.verify = verify;
    config.allowed_root = Some(project.root.clone());

    let mut resolved_files = Vec::with_capacity(raw_paths.len());
    for item in raw_paths {
        let Some(p) = item.as_str() else {
            return Err(McpError::invalid_input(
                "every entry in 'file_paths' must be a string",
            ));
        };
        let resolved = project.resolve(p)?;
        let Ok(canon) = std::fs::canonicalize(&resolved.absolute) else {
            return Err(McpError::invalid_input(format!(
                "file does not exist: '{}'",
                resolved.relative
            )));
        };
        if !canon.starts_with(&project.root) {
            return Err(McpError::path_outside_project(format!(
                "path '{}' resolves outside project root '{}'",
                p,
                project.root.display()
            )));
        }
        if !canon.is_file() {
            return Err(McpError::invalid_input(format!(
                "file does not exist: '{}'",
                resolved.relative
            )));
        }
        resolved_files.push(resolved);
    }

    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut diagnostics: Vec<McpDiagnostic> = Vec::new();
    let mut error_count = 0usize;
    let mut warning_count = 0usize;

    for resolved in &resolved_files {
        let per_file =
            orchestrator::check_project(&resolved.absolute, config.clone()).map_err(|err| {
                let msg = err.to_string();
                if msg.contains("outside allowed project root") {
                    McpError::path_outside_project(msg)
                } else {
                    McpError::internal(format!("typecheck failed: {msg}"))
                }
            })?;
        for (path, file_diags) in per_file {
            let canon_diag_path = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !canon_diag_path.starts_with(&project.root) {
                continue;
            }
            if !seen.insert(canon_diag_path.clone()) {
                continue;
            }
            let display = canon_diag_path
                .strip_prefix(&project.root)
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .unwrap_or_else(|_| canon_diag_path.display().to_string());
            for d in file_diags {
                if d.severity.is_error() {
                    error_count += 1;
                } else if matches!(d.severity, Severity::Warning) {
                    warning_count += 1;
                }
                diagnostics.push(McpDiagnostic::from_diagnostic(&d, Some(display.clone())));
            }
        }
    }

    Ok(json!({
        "ok": error_count == 0,
        "projectRoot": project.root.display().to_string(),
        "errorCount": error_count,
        "warningCount": warning_count,
        "diagnostics": diagnostics,
    }))
}

fn tool_lookup_symbol(
    args: &Value,
    world: &World,
) -> Result<Value, McpError> {
    let query = require_string(args, "query")?;
    #[allow(deprecated)]
    let params = WorkspaceSymbolParams {
        query: query.to_string(),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    };
    let symbols: Vec<Value> = handle_workspace_symbol(world, params)
        .unwrap_or_default()
        .into_iter()
        .map(|sym| {
            json!({
                "name": sym.name,
                "kind": format!("{:?}", sym.kind),
                "uri": sym.location.uri.as_str(),
                "range": {
                    "startLine": sym.location.range.start.line + 1,
                    "startColumn": sym.location.range.start.character + 1,
                    "endLine": sym.location.range.end.line + 1,
                    "endColumn": sym.location.range.end.character + 1,
                }
            })
        })
        .collect();
    Ok(json!({
        "count": symbols.len(),
        "symbols": symbols,
    }))
}

fn tool_find_references(
    args: &Value,
    project: &ProjectRoot,
    world: &World,
) -> Result<Value, McpError> {
    let query = require_string(args, "query")?;
    if query.trim().is_empty() {
        return Err(McpError::invalid_input("field 'query' must not be empty"));
    }
    let db = world.semantic_db();
    let mut locations: Vec<Value> = Vec::new();
    let format_file = |raw: &str| -> String {
        let path = uri_to_path(raw).unwrap_or_else(|| PathBuf::from(raw));
        project
            .resolve(&path.to_string_lossy())
            .map(|resolved| resolved.relative)
            .unwrap_or_else(|_| raw.to_string())
    };

    for file_path in db.file_paths() {
        let display_file = format_file(file_path);
        for def in db.get_definitions(file_path) {
            if def.name == query {
                locations.push(json!({
                    "role": "definition",
                    "file": display_file,
                    "span": [def.span.start.line, def.span.start.column, def.span.end.line, def.span.end.column],
                }));
            }
        }
        for r in db.get_references(file_path) {
            if r.name == query {
                locations.push(json!({
                    "role": "reference",
                    "file": display_file,
                    "span": [r.span.start.line, r.span.start.column, r.span.end.line, r.span.end.column],
                }));
            }
        }
    }

    Ok(json!({
        "symbol": query,
        "count": locations.len(),
        "locations": locations,
    }))
}

fn tool_explain_diagnostic(args: &Value) -> Result<Value, McpError> {
    let code = require_string(args, "code")?;
    let lang = args.get("lang").and_then(Value::as_str);
    let rendered = render_explain_output(code, true, lang)
        .map_err(|err| McpError::internal(format!("explain_diagnostic failed: {err}")))?;
    let Some(json_str) = rendered else {
        return Err(McpError::invalid_input(format!(
            "unknown diagnostic code '{code}'"
        )));
    };
    serde_json::from_str(&json_str)
        .map_err(|err| McpError::internal(format!("failed to parse explain JSON: {err}")))
}

fn ensure_workspace_indexed(
    project: &ProjectRoot,
    world: &mut World,
    workspace_loaded: &mut bool,
) {
    if *workspace_loaded {
        return;
    }
    world.reset_for_new_session(Some(&project.root));

    let mut files = Vec::new();
    collect_workspace_yx_files(project, &project.root, &mut files);
    let config = CompileConfig {
        verify: VerifyLevel::L0,
        allowed_root: Some(project.root.clone()),
        ..CompileConfig::default()
    };
    let mut all_ok = true;
    for path in files {
        match std::fs::read_to_string(&path) {
            Ok(source) => {
                match orchestrator::analyze_source_in_project(&path, &source, config.clone()) {
                    Ok(analysis) => {
                        let mut semantic_db = analysis.semantic_db;
                        semantic_db.remap_file_paths(&|file| path_to_uri(Path::new(file)));
                        world.update_semantic_db(semantic_db);
                    }
                    Err(_) => all_ok = false,
                }
            }
            Err(_) => all_ok = false,
        }
    }
    if all_ok {
        *workspace_loaded = true;
    }
}

pub(super) fn collect_workspace_yx_files(
    project: &ProjectRoot,
    dir: &Path,
    out: &mut Vec<PathBuf>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(name, ".git" | "target" | ".yaoxiang" | "node_modules") {
            continue;
        }
        // 不跟踪任何符号链接（防止工作区索引越界读取项目根外部目录或陷入符号链接环）。
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_workspace_yx_files(project, &path, out);
        } else if meta.is_file() && path.extension().is_some_and(|ext| ext == "yx") {
            if let Some(path_str) = path.to_str() {
                if let Ok(resolved) = project.resolve(path_str) {
                    out.push(resolved.absolute);
                }
            }
        }
    }
}
