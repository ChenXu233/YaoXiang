//! RFC-026b `.yx` 绑定代码生成器。
//!
//! 核心原则（RFC-026b）：
//! 1. **机械输出草稿，不猜所有权**：生成可直接编译的库绑定、不透明句柄、透明结构体布局与函数声明，
//!    所有权析构（`.drop`）与含裸指针的高危签名以注释草稿列出供用户确认；
//! 2. **平台正确的布局担保**：每个透明结构体附逐字段 `offset / size / align` 与总大小/总对齐注释。

use std::collections::HashMap;
use std::fmt::Write as _;

use anyhow::Result;

use super::parser::{ParsedHeader, SkippedDecl};
use super::target::{to_pascal_case, CType, StructAbiLayout, TargetAbi};

/// 生成的绑定产物与审计摘要。
#[derive(Debug, Clone)]
pub struct GeneratedBindings {
    pub code: String,
    pub target: TargetAbi,
    pub opaque_count: usize,
    pub struct_count: usize,
    pub struct_layouts: HashMap<String, StructAbiLayout>,
    pub function_count: usize,
    pub skipped: Vec<SkippedDecl>,
}

/// 将解析后的 C 头文件模型发射为 YaoXiang `.yx` 绑定源码。
pub fn emit_yx_bindings(
    parsed: &ParsedHeader,
    header_display: &str,
    lib_spec: &str,
    lib_var_override: Option<&str>,
    target: TargetAbi,
) -> Result<GeneratedBindings> {
    let lib_var = lib_var_override
        .map(sanitize_ident)
        .unwrap_or_else(|| derive_lib_var_name(lib_spec));

    // 建立 C 名 → YaoXiang 大驼峰类型名映射（先收不透明句柄与透明结构体，保证函数签名解析一致）。
    let mut opaque_map: HashMap<String, String> = HashMap::new();
    for op in &parsed.opaques {
        let yx_name = to_pascal_case(&op.name);
        opaque_map.insert(op.name.clone(), yx_name.clone());
        opaque_map.insert(op.c_symbol.clone(), yx_name);
    }

    let mut struct_map: HashMap<String, String> = HashMap::new();
    for st in &parsed.structs {
        let yx_name = to_pascal_case(&st.name);
        struct_map.insert(st.name.clone(), yx_name.clone());
        if let Some(tag) = &st.c_tag {
            struct_map.insert(tag.clone(), yx_name);
        }
    }

    let mut struct_layouts: HashMap<String, StructAbiLayout> = HashMap::new();
    let mut emitted_structs: Vec<(String, String, StructAbiLayout)> = Vec::new();
    let mut skipped = parsed.skipped.clone();

    for st in &parsed.structs {
        let yx_name = struct_map
            .get(&st.name)
            .cloned()
            .unwrap_or_else(|| to_pascal_case(&st.name));
        match target.compute_struct_layout(&st.fields, &struct_layouts, &opaque_map, &struct_map) {
            Ok(layout) => {
                struct_layouts.insert(st.name.clone(), layout.clone());
                if let Some(tag) = &st.c_tag {
                    struct_layouts.insert(tag.clone(), layout.clone());
                }
                emitted_structs.push((yx_name, st.name.clone(), layout));
            }
            Err(err) => {
                skipped.push(SkippedDecl {
                    name: st.name.clone(),
                    reason: format!("struct layout calculation failed: {err}"),
                });
            }
        }
    }

    let mut out = String::new();
    writeln!(
        out,
        "// 自动生成自 {header_display} (yx-bindgen / RFC-026b)"
    )
    .expect("write to String");
    writeln!(
        out,
        "// 目标平台 ABI: {} (long={}B, ptr={}B)",
        target.triple(),
        target.c_long_size(),
        target.pointer_size()
    )
    .expect("write to String");
    writeln!(
        out,
        "// 注意：布局由 yx-bindgen 按目标 ABI 机械计算；所有权语义（.drop / 裸指针）请人工确认。"
    )
    .expect("write to String");
    writeln!(out).expect("write to String");

    // 1. 库绑定头
    writeln!(
        out,
        "// ============================================================================"
    )
    .expect("write to String");
    writeln!(out, "// 库绑定").expect("write to String");
    writeln!(
        out,
        "// ============================================================================"
    )
    .expect("write to String");
    writeln!(
        out,
        "{lib_var} = Native.c(\"{}\")",
        escape_yx_string(lib_spec)
    )
    .expect("write to String");
    writeln!(out).expect("write to String");

    // 2. 不透明句柄类型（RFC-026 §2.1）
    if !parsed.opaques.is_empty() {
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        writeln!(out, "// 不透明句柄类型（布局归外部 C 库）").expect("write to String");
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        for op in &parsed.opaques {
            let yx_name = opaque_map
                .get(&op.name)
                .cloned()
                .unwrap_or_else(|| to_pascal_case(&op.name));
            writeln!(
                out,
                "{yx_name}: Type = {lib_var}(\"{}\")",
                escape_yx_string(&op.c_symbol)
            )
            .expect("write to String");
        }
        writeln!(out).expect("write to String");
    }

    // 3. 透明结构体类型（RFC-026 §2.2 / RFC-026b §4）
    if !emitted_structs.is_empty() {
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        writeln!(out, "// 透明结构体类型（布局由目标平台 ABI 机械担保）").expect("write to String");
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        for (yx_name, c_name, layout) in &emitted_structs {
            writeln!(
                out,
                "// C struct {c_name} — total size {}B, align {}B ({})",
                layout.size,
                layout.align,
                target.triple()
            )
            .expect("write to String");
            writeln!(out, "{yx_name}: Type = {{").expect("write to String");
            for (idx, field) in layout.fields.iter().enumerate() {
                let comma = if idx + 1 < layout.fields.len() {
                    ","
                } else {
                    ""
                };
                let field_ident = sanitize_ident(&field.name);
                writeln!(
                    out,
                    "    {field_ident}: {}{comma}  // offset {}, size {}, align {}",
                    field.yx_type, field.offset, field.size, field.align
                )
                .expect("write to String");
            }
            writeln!(out, "}}").expect("write to String");
            writeln!(out).expect("write to String");
        }
    }

    // 4. 外部函数绑定（RFC-026 §1.2）
    let mut function_count = 0usize;
    let mut drop_suggestions: Vec<(String, String)> = Vec::new();
    let mut emitted_fn_lines: Vec<String> = Vec::new();

    for func in &parsed.functions {
        let mut param_strs = Vec::with_capacity(func.params.len());
        let mut unsupported_reason: Option<String> = None;

        for param in &func.params {
            let yx_ty = match target.yx_type_name(&param.ty, &opaque_map, &struct_map) {
                Ok(t) => t,
                Err(e) => {
                    unsupported_reason = Some(e.to_string());
                    break;
                }
            };
            if is_raw_pointer_draft(&yx_ty) {
                unsupported_reason = Some(format!(
                    "parameter {:?} maps to raw pointer {yx_ty} (confirm ownership manually)",
                    param.name
                ));
                break;
            }
            let pname = sanitize_ident(&param.name);
            param_strs.push(format!("{pname}: {yx_ty}"));
        }

        let ret_ty = match target.yx_type_name(&func.return_type, &opaque_map, &struct_map) {
            Ok(t) => t,
            Err(e) => {
                unsupported_reason = Some(e.to_string());
                String::new()
            }
        };
        if unsupported_reason.is_none() && is_raw_pointer_draft(&ret_ty) {
            unsupported_reason = Some(format!(
                "return type maps to raw pointer {ret_ty} (confirm ownership manually)"
            ));
        }

        if let Some(reason) = unsupported_reason {
            skipped.push(SkippedDecl {
                name: func.name.clone(),
                reason,
            });
            continue;
        }

        let yx_fn_name = sanitize_ident(&func.name);
        emitted_fn_lines.push(format!(
            "{yx_fn_name}: ({}) -> {ret_ty} = {lib_var}(\"{}\")",
            param_strs.join(", "),
            escape_yx_string(&func.name)
        ));
        function_count += 1;

        // 启发式析构建议（仅写注释，不猜所有权）：单参为不透明句柄且函数名以 _close/_free/_destroy 结尾
        if func.params.len() == 1 {
            if let CType::Pointer { pointee, .. } = &func.params[0].ty {
                if let CType::Named(handle_c) = pointee.as_ref() {
                    if let Some(handle_yx) = opaque_map.get(handle_c) {
                        if func.name.ends_with("_close")
                            || func.name.ends_with("_free")
                            || func.name.ends_with("_destroy")
                        {
                            drop_suggestions.push((handle_yx.clone(), yx_fn_name));
                        }
                    }
                }
            }
        }
    }

    if !emitted_fn_lines.is_empty() {
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        writeln!(out, "// 外部函数绑定").expect("write to String");
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        for line in emitted_fn_lines {
            writeln!(out, "{line}").expect("write to String");
        }
        writeln!(out).expect("write to String");
    }

    if !drop_suggestions.is_empty() {
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        writeln!(out, "// 析构建议（人工确认所有权后按需启用）").expect("write to String");
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        for (handle, fn_name) in drop_suggestions {
            writeln!(out, "// {handle}.drop = {fn_name}[0]").expect("write to String");
        }
        writeln!(out).expect("write to String");
    }

    if !skipped.is_empty() {
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        writeln!(out, "// 需人工确认的跳过条目").expect("write to String");
        writeln!(
            out,
            "// ============================================================================"
        )
        .expect("write to String");
        for item in &skipped {
            writeln!(out, "// [skipped] {}: {}", item.name, item.reason).expect("write to String");
        }
    }

    Ok(GeneratedBindings {
        code: out,
        target,
        opaque_count: parsed.opaques.len(),
        struct_count: emitted_structs.len(),
        struct_layouts,
        function_count,
        skipped,
    })
}

fn is_raw_pointer_draft(yx_ty: &str) -> bool {
    yx_ty.starts_with('*')
}

fn escape_yx_string(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"")
}

fn derive_lib_var_name(lib_spec: &str) -> String {
    let file_name = std::path::Path::new(lib_spec)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(lib_spec);
    let stem = file_name
        .strip_suffix(".dylib")
        .or_else(|| file_name.strip_suffix(".so"))
        .or_else(|| file_name.strip_suffix(".a"))
        .or_else(|| file_name.strip_suffix(".lib"))
        .or_else(|| file_name.strip_suffix(".dll"))
        .unwrap_or(file_name);
    let stem = stem.strip_prefix("lib").unwrap_or(stem);
    let mut ident = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            ident.push(ch.to_ascii_lowercase());
        } else {
            ident.push('_');
        }
    }
    let ident = ident.trim_matches('_');
    if ident.is_empty() {
        "c_lib".to_string()
    } else if ident.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("lib_{ident}")
    } else {
        sanitize_ident(ident)
    }
}

/// 规避 YaoXiang 关键字标识符（如 C 参数名 `type` / `match` / `in` / `ref` / `mut`）。
fn sanitize_ident(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "arg".to_string();
    }
    if matches!(
        trimmed,
        "type"
            | "Type"
            | "match"
            | "if"
            | "elif"
            | "else"
            | "while"
            | "for"
            | "in"
            | "return"
            | "break"
            | "continue"
            | "mut"
            | "ref"
            | "use"
            | "pub"
            | "as"
            | "and"
            | "or"
            | "not"
            | "true"
            | "false"
            | "unsafe"
            | "spawn"
            | "Native"
    ) {
        format!("{trimmed}_")
    } else {
        trimmed.to_string()
    }
}
