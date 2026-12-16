//! C 头文件轻量声明解析器（RFC-026b）。
//!
//! 职责单一：将 C 头文件文本（或经系统 `cc -E -P` 预处理后的文本）解析为结构化声明表：
//! - 不透明前向声明（`typedef struct Foo Foo;` / `struct Foo;`）
//! - 完整透明结构体定义（`struct Bar { ... };` / `typedef struct [Bar] { ... } Bar;`）
//! - `typedef` 别名映射（自动解析 `typedef int my_int;` 等）
//! - 外部函数原型声明（含可变参数 `...` 与函数指针参数检测，安全标记跳过项）

use std::collections::{HashMap, HashSet};

use super::target::CType;

/// 完整定义的结构体声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CStructDecl {
    /// 对外可见名（`typedef` 名优先于 `struct` tag 名）。
    pub name: String,
    /// C 源码中的 struct tag 名（如有）。
    pub c_tag: Option<String>,
    pub fields: Vec<(String, CType)>,
}

/// 不完整类型前向声明（黑盒不透明句柄）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct COpaqueDecl {
    /// 对外可见名（如 `sqlite3` / `demo_counter`）。
    pub name: String,
    /// C 符号标识名。
    pub c_symbol: String,
}

/// 单个函数形参。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CParamDecl {
    pub name: String,
    pub ty: CType,
}

/// C 函数原型声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CFuncDecl {
    pub name: String,
    pub params: Vec<CParamDecl>,
    pub return_type: CType,
    pub is_variadic: bool,
}

/// 解析阶段未能安全映射而跳过的声明条目（输出为注释供人工审计）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedDecl {
    pub name: String,
    pub reason: String,
}

/// 解析后的 C 头文件完整模型。
#[derive(Debug, Clone, Default)]
pub struct ParsedHeader {
    pub opaques: Vec<COpaqueDecl>,
    pub structs: Vec<CStructDecl>,
    pub functions: Vec<CFuncDecl>,
    pub skipped: Vec<SkippedDecl>,
}

#[derive(Clone, Copy)]
struct StructStatement<'a> {
    declaration: &'a str,
    has_layout_affecting_attributes: bool,
}

/// 解析 C 头文件源码文本。
pub fn parse_c_header(source: &str) -> ParsedHeader {
    let has_pragma_pack = source.lines().any(is_pragma_pack_directive);
    let cleaned = strip_comments_and_directives(source);
    let unwrapped = unwrap_extern_c_blocks(&cleaned);
    let statements = split_top_level_decls(&unwrapped);

    let mut typedefs: HashMap<String, CType> = HashMap::new();
    let mut opaques: Vec<COpaqueDecl> = Vec::new();
    let mut opaque_names: HashSet<String> = HashSet::new();
    let mut structs: Vec<CStructDecl> = Vec::new();
    let mut struct_names: HashSet<String> = HashSet::new();
    let mut functions: Vec<CFuncDecl> = Vec::new();
    let mut func_names: HashSet<String> = HashSet::new();
    let mut skipped: Vec<SkippedDecl> = Vec::new();

    for raw_stmt in statements {
        let (stmt, has_layout_affecting_attributes) =
            strip_attributes_and_detect_layout(raw_stmt.trim());
        let stmt = stmt.trim();
        if stmt.is_empty() {
            continue;
        }
        // 跳过函数实现体（如 `static inline int f(...) { return 1; }`）但保留 struct/enum/typedef 定义
        if is_inline_function_def(stmt) {
            continue;
        }
        // 跳过 enum 定义（后续可按需扩展常量导出）
        if stmt.starts_with("enum ")
            || stmt.starts_with("enum{")
            || stmt.starts_with("typedef enum")
        {
            continue;
        }

        if let Some(rest) = stmt.strip_prefix("typedef") {
            if rest.chars().next().is_some_and(|c| c.is_whitespace()) {
                parse_typedef(
                    StructStatement {
                        declaration: rest.trim(),
                        has_layout_affecting_attributes,
                    },
                    &mut typedefs,
                    &mut opaques,
                    &mut opaque_names,
                    &mut structs,
                    &mut struct_names,
                    &mut skipped,
                );
                continue;
            }
        }

        if let Some(rest) = stmt.strip_prefix("struct") {
            if rest
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace() || c == '{')
            {
                parse_bare_struct(
                    StructStatement {
                        declaration: rest.trim(),
                        has_layout_affecting_attributes,
                    },
                    &typedefs,
                    &mut opaques,
                    &mut opaque_names,
                    &mut structs,
                    &mut struct_names,
                    &mut skipped,
                );
                continue;
            }
        }

        // 其余顶层声明尝试按函数原型解析
        if stmt.contains('(') && stmt.contains(')') {
            parse_function_decl(
                stmt,
                &typedefs,
                &mut functions,
                &mut func_names,
                &mut skipped,
            );
        }
    }

    // 若同一类型先后既有前向声明又有完整 struct 定义，自动晋级为透明结构体（RFC-026b §3）
    opaques.retain(|op| !struct_names.contains(&op.name) && !struct_names.contains(&op.c_symbol));

    // 若头文件包含 `#pragma pack`，默认自然对齐算法无法担保结构体偏移精确性：
    // 保守跳过全部透明结构体并记录原因，绝不输出错误布局（RFC-026b 布局担保原则）。
    if has_pragma_pack && !structs.is_empty() {
        for st in structs.drain(..) {
            skipped.push(SkippedDecl {
                name: st.name,
                reason: "header contains #pragma pack; custom struct packing requires manual layout verification".to_string(),
            });
        }
    }

    ParsedHeader {
        opaques,
        structs,
        functions,
        skipped,
    }
}

/// 识别允许在 `#` 后留空白的 `# pragma pack` 指令。
fn is_pragma_pack_directive(line: &str) -> bool {
    let Some(after_hash) = line.trim_start().strip_prefix('#') else {
        return false;
    };
    let Some(after_pragma) = after_hash.trim_start().strip_prefix("pragma") else {
        return false;
    };
    if !after_pragma
        .chars()
        .next()
        .is_some_and(|c| c.is_whitespace())
    {
        return false;
    }
    let Some(after_pack) = after_pragma.trim_start().strip_prefix("pack") else {
        return false;
    };
    after_pack.is_empty()
        || after_pack
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == '(')
}

/// 剥离 `/* ... */`、`// ...` 注释以及 `#...` 预处理指令行（含 `\` 续行）。
/// 全程基于原始 UTF-8 字节缓冲切分 ASCII 边界，保留任意非 ASCII UTF-8 内容且绝不触发切片 panic。
fn strip_comments_and_directives(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut no_comments: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    no_comments.push(b'\n');
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            no_comments.push(b' ');
        } else if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            no_comments.push(quote);
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                no_comments.push(c);
                i += 1;
                if c == b'\\' && i < bytes.len() {
                    no_comments.push(bytes[i]);
                    i += 1;
                } else if c == quote {
                    break;
                }
            }
        } else {
            no_comments.push(bytes[i]);
            i += 1;
        }
    }
    let no_comments = String::from_utf8_lossy(&no_comments);

    let mut out = String::with_capacity(no_comments.len());
    let mut in_continuation = false;
    for line in no_comments.lines() {
        let trimmed = line.trim();
        if in_continuation {
            in_continuation = trimmed.ends_with('\\');
            continue;
        }
        if trimmed.starts_with('#') {
            in_continuation = trimmed.ends_with('\\');
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// 剥离 `extern "C" { ... }` 包装块，使其内部声明提升至顶层。
fn unwrap_extern_c_blocks(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"extern")
            && i + 6 < bytes.len()
            && bytes[i + 6].is_ascii_whitespace()
        {
            let mut k = i + 6;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if bytes[k..].starts_with(b"\"C\"") {
                k += 3;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'{' {
                    let start_idx = k + 1;
                    let mut depth = 1usize;
                    let mut j = start_idx;
                    while j < bytes.len() && depth > 0 {
                        if bytes[j] == b'{' {
                            depth += 1;
                        } else if bytes[j] == b'}' {
                            depth -= 1;
                        }
                        j += 1;
                    }
                    let inner_end = if depth == 0 { j - 1 } else { j };
                    out.extend_from_slice(&bytes[start_idx..inner_end]);
                    out.push(b'\n');
                    i = j;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 按顶层 `;` 与函数体 `{ ... }` 切分声明列表。
fn split_top_level_decls(src: &str) -> Vec<String> {
    let mut decls = Vec::new();
    let mut cur = String::new();
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;

    for ch in src.chars() {
        match ch {
            '{' => {
                brace_depth += 1;
                cur.push(ch);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                cur.push(ch);
                // 若是函数定义尾 `}`（前面是 `)` 且非 struct/typedef），直接截断
                if brace_depth == 0 && paren_depth == 0 && is_inline_function_def(cur.trim()) {
                    decls.push(std::mem::take(&mut cur));
                }
            }
            '(' => {
                paren_depth += 1;
                cur.push(ch);
            }
            ')' => {
                paren_depth = paren_depth.saturating_sub(1);
                cur.push(ch);
            }
            ';' if brace_depth == 0 && paren_depth == 0 => {
                let finished = std::mem::take(&mut cur);
                if !finished.trim().is_empty() {
                    decls.push(finished);
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.trim().is_empty() {
        decls.push(cur);
    }
    decls
}

/// 清理 `__attribute__((...))`、`__declspec(...)` 与常见导出宏修饰。
fn strip_attributes(input: &str) -> String {
    strip_attributes_and_detect_layout(input).0
}

/// 清理属性，同时报告其中是否含有改变结构体布局的 `packed` / `aligned` / `align`。
fn strip_attributes_and_detect_layout(input: &str) -> (String, bool) {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut has_layout_affecting_attributes = false;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"__attribute__") || bytes[i..].starts_with(b"__declspec") {
            let keyword = if bytes[i..].starts_with(b"__attribute__") {
                "__attribute__"
            } else {
                "__declspec"
            };
            let kw_len = keyword.len();
            let mut j = i + kw_len;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'(' {
                let body_start = j + 1;
                let mut body_end = bytes.len();
                let mut depth = 0usize;
                while j < bytes.len() {
                    if bytes[j] == b'(' {
                        depth += 1;
                    } else if bytes[j] == b')' {
                        depth -= 1;
                        if depth == 0 {
                            body_end = j;
                            j += 1;
                            break;
                        }
                    }
                    j += 1;
                }
                if attribute_affects_layout(keyword, &input[body_start..body_end]) {
                    has_layout_affecting_attributes = true;
                }
                i = j;
                out.push(b' ');
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    (
        String::from_utf8_lossy(&out).into_owned(),
        has_layout_affecting_attributes,
    )
}

fn attribute_affects_layout(
    keyword: &str,
    body: &str,
) -> bool {
    body.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|token| !token.is_empty())
        .any(|token| match keyword {
            "__attribute__" => matches!(
                token,
                "packed" | "__packed__" | "aligned" | "__aligned__" | "align" | "__align__"
            ),
            "__declspec" => token == "align",
            _ => false,
        })
}

fn is_inline_function_def(stmt: &str) -> bool {
    if !stmt.contains('{') || !stmt.contains(')') {
        return false;
    }
    let trimmed = stmt.trim_start();
    if trimmed.starts_with("struct")
        || trimmed.starts_with("typedef")
        || trimmed.starts_with("enum")
        || trimmed.starts_with("union")
    {
        return false;
    }
    // 函数定义特征：`)` 出现在首个 `{` 之前
    match (stmt.find(')'), stmt.find('{')) {
        (Some(rp), Some(lb)) => rp < lb,
        _ => false,
    }
}

fn parse_typedef(
    statement: StructStatement<'_>,
    typedefs: &mut HashMap<String, CType>,
    opaques: &mut Vec<COpaqueDecl>,
    opaque_names: &mut HashSet<String>,
    structs: &mut Vec<CStructDecl>,
    struct_names: &mut HashSet<String>,
    skipped: &mut Vec<SkippedDecl>,
) {
    let rest = statement.declaration;
    // 1. 完整 struct typedef：`typedef struct [Tag] { fields } Alias`
    if let Some(after_struct) = rest.strip_prefix("struct") {
        if after_struct
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == '{')
        {
            let after_struct = after_struct.trim();
            if let (Some(lb), Some(rb)) = (after_struct.find('{'), after_struct.rfind('}')) {
                if lb < rb {
                    let tag = after_struct[..lb].trim();
                    let body = &after_struct[lb + 1..rb];
                    let alias = after_struct[rb + 1..].trim();
                    if alias.contains('*') || alias.is_empty() {
                        skipped.push(SkippedDecl {
                            name: if tag.is_empty() {
                                alias.to_string()
                            } else {
                                tag.to_string()
                            },
                            reason: "pointer/unnamed struct typedef requires manual review"
                                .to_string(),
                        });
                        return;
                    }
                    let c_tag = (!tag.is_empty()).then(|| tag.to_string());
                    if statement.has_layout_affecting_attributes {
                        skip_layout_affecting_struct(alias, struct_names, skipped);
                        if let Some(t) = c_tag {
                            typedefs.insert(t, CType::Named(alias.to_string()));
                        }
                        typedefs.insert(alias.to_string(), CType::Named(alias.to_string()));
                        return;
                    }
                    match parse_struct_fields(body, typedefs) {
                        Ok(fields) if !fields.is_empty() => {
                            if struct_names.insert(alias.to_string()) {
                                structs.push(CStructDecl {
                                    name: alias.to_string(),
                                    c_tag: c_tag.clone(),
                                    fields,
                                });
                            }
                            if let Some(t) = c_tag {
                                typedefs.insert(t, CType::Named(alias.to_string()));
                            }
                            typedefs.insert(alias.to_string(), CType::Named(alias.to_string()));
                        }
                        Ok(_) => {
                            register_opaque(
                                alias,
                                c_tag.as_deref().unwrap_or(alias),
                                opaques,
                                opaque_names,
                                typedefs,
                            );
                        }
                        Err(reason) => skipped.push(SkippedDecl {
                            name: alias.to_string(),
                            reason,
                        }),
                    }
                    return;
                }
            }
            // 2. 不完整 struct typedef：`typedef struct Foo Foo;` 或 `typedef struct Foo *FooHandle;`
            let tokens: Vec<&str> = after_struct.split_whitespace().collect();
            if tokens.len() == 2 && !tokens[1].contains('*') {
                let c_tag = tokens[0];
                let alias = tokens[1];
                register_opaque(alias, c_tag, opaques, opaque_names, typedefs);
                return;
            }
            if let Some(star_pos) = after_struct.find('*') {
                let c_tag = after_struct[..star_pos].trim();
                let alias = after_struct[star_pos + 1..].trim();
                if !c_tag.is_empty() && is_c_ident(alias) {
                    typedefs.insert(
                        alias.to_string(),
                        CType::Pointer {
                            pointee: Box::new(CType::Named(c_tag.to_string())),
                            is_const: false,
                        },
                    );
                    register_opaque(c_tag, c_tag, opaques, opaque_names, typedefs);
                    return;
                }
            }
            return;
        }
    }

    // 函数指针 typedef 跳过
    if rest.contains("(*") {
        skipped.push(SkippedDecl {
            name: rest.to_string(),
            reason: "function pointer typedef requires manual binding".to_string(),
        });
        return;
    }

    // 3. 普通 typedef：`typedef unsigned long my_size_t;`
    if let Some((ty_part, alias)) = split_type_and_name(rest) {
        if let Ok(base_ty) = parse_c_type(ty_part, typedefs) {
            typedefs.insert(alias.to_string(), base_ty);
        }
    }
}

fn parse_bare_struct(
    statement: StructStatement<'_>,
    typedefs: &HashMap<String, CType>,
    opaques: &mut Vec<COpaqueDecl>,
    opaque_names: &mut HashSet<String>,
    structs: &mut Vec<CStructDecl>,
    struct_names: &mut HashSet<String>,
    skipped: &mut Vec<SkippedDecl>,
) {
    let rest = statement.declaration;
    if let (Some(lb), Some(rb)) = (rest.find('{'), rest.rfind('}')) {
        if lb < rb {
            let tag = rest[..lb].trim();
            if tag.is_empty() {
                return;
            }
            let body = &rest[lb + 1..rb];
            if statement.has_layout_affecting_attributes {
                skip_layout_affecting_struct(tag, struct_names, skipped);
                return;
            }
            match parse_struct_fields(body, typedefs) {
                Ok(fields) if !fields.is_empty() => {
                    if struct_names.insert(tag.to_string()) {
                        structs.push(CStructDecl {
                            name: tag.to_string(),
                            c_tag: Some(tag.to_string()),
                            fields,
                        });
                    }
                }
                Ok(_) => {
                    if opaque_names.insert(tag.to_string()) {
                        opaques.push(COpaqueDecl {
                            name: tag.to_string(),
                            c_symbol: tag.to_string(),
                        });
                    }
                }
                Err(reason) => skipped.push(SkippedDecl {
                    name: tag.to_string(),
                    reason,
                }),
            }
            return;
        }
    }
    // `struct Foo;` 前向声明
    let tag = rest.trim();
    if is_c_ident(tag) && opaque_names.insert(tag.to_string()) {
        opaques.push(COpaqueDecl {
            name: tag.to_string(),
            c_symbol: tag.to_string(),
        });
    }
}

fn skip_layout_affecting_struct(
    name: &str,
    struct_names: &mut HashSet<String>,
    skipped: &mut Vec<SkippedDecl>,
) {
    struct_names.insert(name.to_string());
    skipped.push(SkippedDecl {
        name: name.to_string(),
        reason: "layout-affecting struct attribute requires manual layout verification".to_string(),
    });
}

fn register_opaque(
    alias: &str,
    c_sym: &str,
    opaques: &mut Vec<COpaqueDecl>,
    opaque_names: &mut HashSet<String>,
    typedefs: &mut HashMap<String, CType>,
) {
    if opaque_names.insert(alias.to_string()) {
        opaques.push(COpaqueDecl {
            name: alias.to_string(),
            c_symbol: c_sym.to_string(),
        });
    }
    typedefs.insert(alias.to_string(), CType::Named(alias.to_string()));
    if c_sym != alias {
        typedefs.insert(c_sym.to_string(), CType::Named(alias.to_string()));
    }
}

fn parse_struct_fields(
    body: &str,
    typedefs: &HashMap<String, CType>,
) -> std::result::Result<Vec<(String, CType)>, String> {
    let mut fields = Vec::new();
    for raw in body.split(';') {
        let decl = strip_attributes(raw.trim());
        let decl = decl.trim();
        if decl.is_empty() {
            continue;
        }
        if decl.contains(':') {
            return Err(format!("bitfield {decl:?} is not supported automatically"));
        }
        if decl.contains("(*") {
            return Err(format!(
                "function pointer field {decl:?} is not supported automatically"
            ));
        }
        // 支持定长数组字段 `char buf[16]`
        if let (Some(lb), Some(rb)) = (decl.find('['), decl.rfind(']')) {
            let before = decl[..lb].trim();
            let len_str = decl[lb + 1..rb].trim();
            let len: usize = len_str
                .parse()
                .map_err(|_| format!("non-constant array length in field {decl:?}"))?;
            let (ty_part, name) = split_type_and_name(before)
                .ok_or_else(|| format!("cannot split array field {decl:?}"))?;
            let elem = parse_c_type(ty_part, typedefs)?;
            fields.push((
                name.to_string(),
                CType::Array {
                    elem: Box::new(elem),
                    len,
                },
            ));
            continue;
        }
        let (ty_part, name) = split_type_and_name(decl)
            .ok_or_else(|| format!("cannot parse struct field {decl:?}"))?;
        let ty = parse_c_type(ty_part, typedefs)?;
        fields.push((name.to_string(), ty));
    }
    Ok(fields)
}

fn parse_function_decl(
    stmt: &str,
    typedefs: &HashMap<String, CType>,
    functions: &mut Vec<CFuncDecl>,
    func_names: &mut HashSet<String>,
    skipped: &mut Vec<SkippedDecl>,
) {
    let Some(open_paren) = stmt.find('(') else {
        return;
    };
    let Some(close_paren) = stmt.rfind(')') else {
        return;
    };
    if open_paren >= close_paren {
        return;
    }
    let prefix = stmt[..open_paren].trim();
    let params_raw = stmt[open_paren + 1..close_paren].trim();

    // 剥离 `extern` / `static` / `inline` / 常见 DLL 导出修饰
    let prefix_clean = strip_storage_specifiers(prefix);
    let Some((ret_part, fn_name)) = split_type_and_name(&prefix_clean) else {
        return;
    };
    if !is_c_ident(fn_name) {
        return;
    }

    let return_type = match parse_c_type(ret_part, typedefs) {
        Ok(ty) => ty,
        Err(reason) => {
            skipped.push(SkippedDecl {
                name: fn_name.to_string(),
                reason: format!("unsupported return type: {reason}"),
            });
            return;
        }
    };

    let mut params = Vec::new();
    let mut is_variadic = false;
    if !params_raw.is_empty() && params_raw != "void" {
        for (idx, raw_param) in split_params(params_raw).into_iter().enumerate() {
            let p = strip_attributes(raw_param.trim());
            let p = p.trim();
            if p.is_empty() {
                continue;
            }
            if p == "..." {
                is_variadic = true;
                continue;
            }
            if p.contains("(*") {
                skipped.push(SkippedDecl {
                    name: fn_name.to_string(),
                    reason: format!(
                        "callback function pointer parameter {p:?} requires manual binding"
                    ),
                });
                return;
            }
            // 先尝试带参数名拆分，失败则当作无名参数自动补 `arg{idx}`
            let (ty, name) = match split_type_and_name(p) {
                Some((ty_s, name_s)) if is_c_ident(name_s) && !is_c_type_keyword(name_s) => {
                    match parse_c_type(ty_s, typedefs) {
                        Ok(ty) => (ty, name_s.to_string()),
                        Err(_) => match parse_c_type(p, typedefs) {
                            Ok(ty) => (ty, format!("arg{idx}")),
                            Err(reason) => {
                                skipped.push(SkippedDecl {
                                    name: fn_name.to_string(),
                                    reason: format!("parameter #{idx} ({p:?}): {reason}"),
                                });
                                return;
                            }
                        },
                    }
                }
                _ => match parse_c_type(p, typedefs) {
                    Ok(ty) => (ty, format!("arg{idx}")),
                    Err(reason) => {
                        skipped.push(SkippedDecl {
                            name: fn_name.to_string(),
                            reason: format!("parameter #{idx} ({p:?}): {reason}"),
                        });
                        return;
                    }
                },
            };
            params.push(CParamDecl { name, ty });
        }
    }

    if is_variadic {
        skipped.push(SkippedDecl {
            name: fn_name.to_string(),
            reason: "variadic C function (...) is not supported automatically".to_string(),
        });
        return;
    }

    if func_names.insert(fn_name.to_string()) {
        functions.push(CFuncDecl {
            name: fn_name.to_string(),
            params,
            return_type,
            is_variadic,
        });
    }
}

fn split_params(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, ch) in raw.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&raw[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&raw[start..]);
    parts
}

fn strip_storage_specifiers(prefix: &str) -> String {
    let mut words: Vec<&str> = prefix.split_whitespace().collect();
    while let Some(&first) = words.first() {
        if matches!(
            first,
            "extern"
                | "static"
                | "inline"
                | "__inline"
                | "__inline__"
                | "SQLITE_API"
                | "CURL_EXTERN"
        ) {
            words.remove(0);
        } else {
            break;
        }
    }
    words.join(" ")
}

/// 将 `const char *filename` 拆分为 `("const char *", "filename")`。
fn split_type_and_name(decl: &str) -> Option<(&str, &str)> {
    let trimmed = decl.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut end = bytes.len();
    while end > 0 && (bytes[end - 1].is_ascii_alphanumeric() || bytes[end - 1] == b'_') {
        end -= 1;
    }
    if end == bytes.len() || end == 0 {
        return None;
    }
    let name = &trimmed[end..];
    let ty_part = trimmed[..end].trim();
    if ty_part.is_empty() || !is_c_ident(name) {
        return None;
    }
    Some((ty_part, name))
}

/// 解析 C 类型表达式（含指针层数、`const`/`volatile`/`restrict`、`struct` 前缀与 `typedef` 展开）。
pub fn parse_c_type(
    raw: &str,
    typedefs: &HashMap<String, CType>,
) -> std::result::Result<CType, String> {
    let mut s = raw.trim().to_string();
    let mut ptr_depth = 0usize;
    let mut is_const = false;

    // 剥离尾部指针星号（含 `const` / `restrict` 修饰，如 `char * const`）
    loop {
        let trimmed = s.trim_end();
        if let Some(before) = trimmed.strip_suffix('*') {
            ptr_depth += 1;
            s = before.trim_end().to_string();
            continue;
        }
        if let Some(before) = trimmed.strip_suffix("const") {
            if before.is_empty()
                || before
                    .chars()
                    .last()
                    .is_some_and(|c| c.is_whitespace() || c == '*')
            {
                s = before.trim_end().to_string();
                continue;
            }
        }
        if let Some(before) = trimmed.strip_suffix("restrict") {
            if before.is_empty()
                || before
                    .chars()
                    .last()
                    .is_some_and(|c| c.is_whitespace() || c == '*')
            {
                s = before.trim_end().to_string();
                continue;
            }
        }
        break;
    }

    // 过滤前缀修饰词
    let mut tokens: Vec<&str> = Vec::new();
    for tok in s.split_whitespace() {
        match tok {
            "const" => is_const = true,
            "volatile" | "restrict" | "__restrict" | "__restrict__" => {}
            other => tokens.push(other),
        }
    }
    if tokens.is_empty() {
        return Err(format!("empty C type {raw:?}"));
    }

    // `struct Foo` 去掉 `struct` 关键字
    if tokens[0] == "struct" && tokens.len() >= 2 {
        tokens.remove(0);
    }

    let base = match tokens.as_slice() {
        ["void"] => CType::Void,
        ["bool"] | ["_Bool"] => CType::Bool,
        ["char"] => CType::Char,
        ["signed", "char"] => CType::SChar,
        ["unsigned", "char"] => CType::UChar,
        ["short"] | ["short", "int"] | ["signed", "short"] | ["signed", "short", "int"] => {
            CType::Short
        }
        ["unsigned", "short"] | ["unsigned", "short", "int"] => CType::UShort,
        ["int"] | ["signed"] | ["signed", "int"] => CType::Int,
        ["unsigned"] | ["unsigned", "int"] => CType::UInt,
        ["long"] | ["long", "int"] | ["signed", "long"] | ["signed", "long", "int"] => CType::Long,
        ["unsigned", "long"] | ["unsigned", "long", "int"] => CType::ULong,
        ["long", "long"]
        | ["long", "long", "int"]
        | ["signed", "long", "long"]
        | ["signed", "long", "long", "int"] => CType::LongLong,
        ["unsigned", "long", "long"] | ["unsigned", "long", "long", "int"] => CType::ULongLong,
        ["int8_t"] => CType::Int8,
        ["uint8_t"] => CType::UInt8,
        ["int16_t"] => CType::Int16,
        ["uint16_t"] => CType::UInt16,
        ["int32_t"] => CType::Int32,
        ["uint32_t"] => CType::UInt32,
        ["int64_t"] => CType::Int64,
        ["uint64_t"] => CType::UInt64,
        ["size_t"] => CType::SizeT,
        ["ssize_t"] | ["ptrdiff_t"] => CType::SSizeT,
        ["intptr_t"] => CType::IntPtr,
        ["uintptr_t"] => CType::UIntPtr,
        ["time_t"] => CType::TimeT,
        ["float"] => CType::Float,
        ["double"] => CType::Double,
        ["long", "double"] => CType::LongDouble,
        [single] if is_c_ident(single) => typedefs
            .get(*single)
            .cloned()
            .unwrap_or_else(|| CType::Named((*single).to_string())),
        _ => return Err(format!("unrecognized C type {raw:?}")),
    };

    if ptr_depth == 0 {
        return Ok(base);
    }
    if ptr_depth == 1 {
        return Ok(match base {
            CType::Char => CType::CString { is_const },
            CType::Void => CType::VoidPtr { is_const },
            other => CType::Pointer {
                pointee: Box::new(other),
                is_const,
            },
        });
    }
    let mut wrapped = base;
    for _ in 0..ptr_depth {
        wrapped = CType::Pointer {
            pointee: Box::new(wrapped),
            is_const,
        };
    }
    Ok(wrapped)
}

fn is_c_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_c_type_keyword(s: &str) -> bool {
    matches!(
        s,
        "void"
            | "bool"
            | "_Bool"
            | "char"
            | "short"
            | "int"
            | "long"
            | "float"
            | "double"
            | "signed"
            | "unsigned"
            | "const"
            | "volatile"
            | "restrict"
            | "struct"
            | "enum"
            | "union"
            | "int8_t"
            | "uint8_t"
            | "int16_t"
            | "uint16_t"
            | "int32_t"
            | "uint32_t"
            | "int64_t"
            | "uint64_t"
            | "size_t"
            | "ssize_t"
            | "time_t"
    )
}
