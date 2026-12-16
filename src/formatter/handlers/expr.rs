//! 表达式格式化处理器

use crate::ast::*;

use super::super::context::FormatContext;
use super::super::source_map::SourceMap;

/// 格式化表达式
pub fn format_expr(
    expr: &Expr,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    match expr {
        Expr::Lit(lit, _span) => format_literal(lit, ctx),
        Expr::Var(name, _span) => name.clone(),
        Expr::BinOp {
            op,
            left,
            right,
            span: _,
        } => format_binop(op, left, right, ctx, source_map),
        Expr::In {
            elem,
            container,
            span: _,
        } => format!(
            "{} in {}",
            format_expr(elem, ctx, source_map),
            format_expr(container, ctx, source_map)
        ),
        Expr::UnOp {
            op,
            expr: inner,
            span: _,
        } => format_unop(op, inner, ctx, source_map),
        Expr::Call {
            func,
            args,
            named_args,
            ..
        } => format_call(func, args, named_args, ctx, source_map),
        Expr::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            span: _,
        } => super::common::format_if(
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ctx,
            source_map,
        ),
        Expr::Match {
            expr: match_expr,
            arms,
            span: _,
        } => format_match_expr(match_expr, arms, ctx, source_map),
        Expr::While {
            condition,
            body,
            span: _,
        } => super::common::format_while_loop(condition, body, ctx, source_map),
        Expr::For {
            var,
            var_mut,
            iterable,
            body,
            span: _,
        } => super::common::format_for_loop(var, *var_mut, iterable, body, ctx, source_map),
        Expr::Block(block) => format_block(block, ctx, source_map),
        Expr::Return(expr_opt, _span) => {
            if let Some(e) = expr_opt {
                format!("return {}", format_expr(e, ctx, source_map))
            } else {
                "return".to_string()
            }
        }
        Expr::Break(_span) => "break".to_string(),
        Expr::Continue(_span) => "continue".to_string(),
        Expr::Cast {
            expr: inner,
            target_type,
            span: _,
        } => {
            format!(
                "{} as {}",
                format_expr(inner, ctx, source_map),
                super::types::format_type(target_type, ctx, source_map)
            )
        }
        Expr::Tuple(exprs, _span) => {
            let items: Vec<String> = exprs
                .iter()
                .map(|e| format_expr(e, ctx, source_map))
                .collect();
            format!("({})", items.join(", "))
        }
        Expr::List(exprs, _span) => format_list(exprs, ctx, source_map),
        Expr::ListComp {
            element,
            generators,
            span: _,
        } => {
            let clauses = generators
                .iter()
                .map(|gen| {
                    let base = format!(
                        "for {} in {}",
                        gen.var,
                        format_expr(&gen.iterable, ctx, source_map)
                    );
                    if let Some(cond) = &gen.condition {
                        format!("{} if {}", base, format_expr(cond, ctx, source_map))
                    } else {
                        base
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            format!("[{} {}]", format_expr(element, ctx, source_map), clauses)
        }
        Expr::Dict(pairs, _span) => format_dict(pairs, ctx, source_map),
        Expr::Index {
            expr: inner,
            index,
            span: _,
        } => {
            format!(
                "{}[{}]",
                format_expr(inner, ctx, source_map),
                format_expr(index, ctx, source_map)
            )
        }
        Expr::FieldAccess {
            expr: inner,
            field,
            span: _,
        } => format_field_access(inner, field, ctx, source_map),
        Expr::Try {
            expr: inner,
            span: _,
        } => {
            format!("{}?", format_expr(inner, ctx, source_map))
        }
        Expr::Ref {
            expr: inner,
            span: _,
        } => {
            format!("ref {}", format_expr(inner, ctx, source_map))
        }
        Expr::Unsafe { body, span: _ } => {
            format!("unsafe {}", format_block(body, ctx, source_map))
        }
        Expr::Spawn { body, .. } => {
            format!("spawn {}", format_block(body, ctx, source_map))
        }
        Expr::Lambda {
            params,
            body,
            span: _,
            plan_id: _,
        } => format_lambda(params, body, ctx, source_map),
        Expr::FString { segments, span: _ } => format_fstring(segments, ctx, source_map),
        Expr::Borrow {
            mutable,
            expr: inner,
            span: _,
        } => {
            if *mutable {
                format!("&mut {}", format_expr(inner, ctx, source_map))
            } else {
                format!("&{}", format_expr(inner, ctx, source_map))
            }
        }
        Expr::Error(_span) => "/* error */".to_string(),
        Expr::SpawnFor {
            var,
            var_mut,
            iterable,
            body,
            ..
        } => {
            let mut_str = if *var_mut { "mut " } else { "" };
            format!(
                "spawn for {}{} in {} {}",
                mut_str,
                var,
                format_expr(iterable, ctx, source_map),
                format_block(body, ctx, source_map)
            )
        }
    }
}

/// 格式化字面量
pub(crate) fn format_literal(
    lit: &Literal,
    ctx: &FormatContext,
) -> String {
    match lit {
        Literal::Int(n) => n.to_string(),
        Literal::Float(f) => {
            let s = f.to_string();
            // 确保浮点数总是有小数点
            if s.contains('.') {
                s
            } else {
                format!("{}.0", s)
            }
        }
        Literal::Bool(b) => b.to_string(),
        Literal::Char(c) => {
            let escaped = match c {
                '\'' => "\\'".to_string(),
                '\\' => "\\\\".to_string(),
                '\n' => "\\n".to_string(),
                '\r' => "\\r".to_string(),
                '\t' => "\\t".to_string(),
                '\0' => "\\0".to_string(),
                _ => c.to_string(),
            };
            format!("'{}'", escaped)
        }
        Literal::String(s) => {
            let escaped = s
                .replace('\\', "\\\\")
                .replace('\n', "\\n")
                .replace('\r', "\\r")
                .replace('\t', "\\t")
                .replace('\0', "\\0");
            if ctx.options.single_quote {
                let escaped = escaped.replace('\'', "\\'");
                format!("'{}'", escaped)
            } else {
                let escaped = escaped.replace('"', "\\\"");
                format!("\"{}\"", escaped)
            }
        }
        Literal::Void => "void".to_string(),
    }
}

/// 格式化二元运算
pub(crate) fn format_binop(
    op: &BinOp,
    left: &Expr,
    right: &Expr,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let op_str = match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Eq => "==",
        BinOp::Neq => "!=",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::And => "and",
        BinOp::Or => "or",
        BinOp::Range => "..",
        BinOp::Assign => "=",
        // #285: 位运算/移位（SPEC §2.2 级 7/8）
        BinOp::BitAnd => "&",
        BinOp::BitOr => "|",
        BinOp::BitXor => "^",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
    };

    let left_str = format_expr(left, ctx, source_map);
    let right_str = format_expr(right, ctx, source_map);

    // 计算完整表达式的预估长度
    let total_len = left_str.len() + op_str.len() + right_str.len() + ctx.indent_width();

    // 如果不超过行宽，使用单行格式
    if total_len <= ctx.options.line_width {
        return format!("{} {} {}", left_str, op_str, right_str);
    }

    // 需要换行时，根据运算符优先级决定换行位置
    let indent = ctx.indent_str();
    let inner_indent = format!("{}{}", indent, " ".repeat(ctx.options.indent_width));

    // §2.2 换行策略优先级：
    // 1. 低优先级运算符后（+、-、or、and、=）
    // 2. 函数参数列表（已在 format_call 中实现）
    // 3. 列表/字典元素（已在 format_list/format_dict 中实现）
    // 4. 高优先级运算符后（*、/、%、==、!=）

    let is_low_priority = matches!(
        op,
        BinOp::Add | BinOp::Sub | BinOp::Or | BinOp::And | BinOp::Assign
    );

    if is_low_priority {
        // 低优先级运算符：运算符放在新行行首
        format!("{}\n{}{} {}", left_str, inner_indent, op_str, right_str)
    } else {
        // 高优先级运算符：运算符放在新行行首
        format!("{}\n{}{} {}", left_str, inner_indent, op_str, right_str)
    }
}

/// 格式化一元运算
fn format_unop(
    op: &UnOp,
    inner: &Expr,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    match op {
        UnOp::Neg => format!("-{}", format_expr(inner, ctx, source_map)),
        UnOp::Pos => format!("+{}", format_expr(inner, ctx, source_map)),
        UnOp::Not => {
            // `!` 紧绑定；操作数是二元运算时仍需括号保形
            //（否则 !(a == b) 重解析会变成 (!a) == b）
            let needs_paren = matches!(*inner, Expr::BinOp { .. });
            let inner_str = format_expr(inner, ctx, source_map);
            if needs_paren {
                format!("!({})", inner_str)
            } else {
                format!("!{}", inner_str)
            }
        }
        UnOp::Deref => format!("*{}", format_expr(inner, ctx, source_map)),
    }
}

/// 格式化函数调用
pub(crate) fn format_call(
    func: &Expr,
    args: &[Expr],
    named_args: &[(String, Expr)],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let func_str = format_expr(func, ctx, source_map);
    let mut all_args: Vec<String> = args
        .iter()
        .map(|a| format_expr(a, ctx, source_map))
        .collect();
    for (name, expr) in named_args {
        all_args.push(format!("{}={}", name, format_expr(expr, ctx, source_map)));
    }
    super::delimited::format_delimited_list("(", ")", &all_args, Some(&func_str), ctx)
}

/// 渲染**一个形参项**（形参列表与签名参数列表共用的唯一实现）：
/// `mut`? + 名字（有名才写）+ `: 类型`（有类型才写）。
///
/// 未命名形参（裸类型项：`(Int, Int) -> Int` 的裸类型项，名字槽是空串）
/// 只写类型：空名字槽不是可打印写法，写成 `(: Int)` 会产出无法再解析的源码。
fn render_param(
    name: &str,
    is_mut: bool,
    ty: Option<&Type>,
    render_ty: &dyn Fn(&Type) -> String,
) -> String {
    let mut s = String::new();
    if is_mut {
        s.push_str("mut ");
    }
    match ty {
        Some(ty) if name.is_empty() => s + &render_ty(ty),
        Some(ty) => {
            s.push_str(name);
            s.push_str(": ");
            s.push_str(&render_ty(ty));
            s
        }
        None => {
            s.push_str(name);
            s
        }
    }
}

/// 格式化参数列表
pub fn format_params(
    params: &[Param],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let render_ty = |ty: &Type| super::types::format_type(ty, ctx, source_map);
    let items: Vec<String> = params
        .iter()
        .map(|p| render_param(&p.name, p.is_mut, p.ty.as_ref(), &render_ty))
        .collect();
    super::delimited::format_delimited_list("(", ")", &items, None, ctx)
}

/// 格式化签名参数列表（类型定义/函数签名位置）
///
/// 与 format_params 的区别：签名位置的 Type::Tuple 是多约束容器
/// （parser 将 `T: A + B` 存为 Tuple），须渲染为 `A + B` 而非元组。
pub fn format_decl_params(
    params: &[Param],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let render_ty = |ty: &Type| format_signature_param_ty(ty, ctx, source_map);
    let items: Vec<String> = params
        .iter()
        .map(|p| render_param(&p.name, p.is_mut, p.ty.as_ref(), &render_ty))
        .collect();
    super::delimited::format_delimited_list("(", ")", &items, None, ctx)
}

/// 签名参数类型的渲染：Tuple 容器 → 约束 join，其余 → format_type
fn format_signature_param_ty(
    ty: &Type,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    if let Type::Tuple(items) = ty {
        return items
            .iter()
            .map(|t| super::types::format_type(t, ctx, source_map))
            .collect::<Vec<_>>()
            .join(" + ");
    }
    super::types::format_type(ty, ctx, source_map)
}

/// 格式化函数完整签名：(第一组带名参数) -> 返回类型
///
/// 首组切分规则：返回类型会消费签名参数时（裸 Fn 的 curried 嵌套组，或
/// Paren/NamedParen 包 Fn——RFC-004 括号内是完整类型值，参数名不外拍但
/// 括号内按名渲染要从剩余参数取），按 `params.len()` 切出首组；否则
/// （非 curried）首组即全部 `decl_params`。
///
/// 形参项的渲染走 `render_param`：该规则之后，裸类型项是**未命名带型参数**
///（名字槽空串、`ty` 有值），必须只渲染类型——空名字槽写成 `: Int` 会产出
/// 无法再解析的源码。
pub fn format_fn_signature(
    decl_params: &[Param],
    fn_type: &Type,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    if let Type::Fn {
        params,
        return_type,
    } = fn_type
    {
        let return_consumes = match return_type.as_ref() {
            Type::Fn { .. } => true,
            Type::Paren(inner) | Type::NamedParen { inner, .. } => {
                matches!(inner.as_ref(), Type::Fn { .. })
            }
            _ => false,
        };
        let (first, rest) = if return_consumes {
            split_params_at(decl_params, params.len())
        } else {
            (decl_params, &[][..])
        };
        let params_str = format_decl_params(first, ctx, source_map);
        let ret = format_return_with_names(return_type, rest, ctx, source_map);
        format!("{} -> {}", params_str, ret)
    } else {
        format_decl_params(decl_params, ctx, source_map)
    }
}

/// 递归格式化返回类型：按嵌套 Fn 结构逐层取参数名补全
///
/// RFC-004 括号语义：遇 `Paren` 即原样输出括号——它声明“这是完整类型（值）”，
/// 括号内的参数名不能再往外层拍平（否则 `((x: Int) -> Int)` 会退化成
/// `(Int) -> Int` 并丢掉 `x`，即 #349）。
fn format_return_with_names(
    ty: &Type,
    params: &[Param],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    // RFC-027 §3：具名括号（`-> (r: P(r))`）与 `Paren` 同款终止链条，
    // 只是多一层声明的 binder 名——同样不得把括号内的参数名往外层拍平。
    if let Type::NamedParen { param, inner, .. } = ty {
        let inner_str = format_paren_inner_with_names(inner, params, ctx, source_map);
        return format!("({param}: {inner_str})");
    }
    if let Type::Paren(inner) = ty {
        let inner_str = format_paren_inner_with_names(inner, params, ctx, source_map);
        return format!("({inner_str})");
    }

    if let Type::Fn {
        params: inner_params,
        return_type,
    } = ty
    {
        // 名字取拍平的签名形参（params）；类型取本层 Type::Fn.params
        // 中带类型的形参——输出口径与 reshape 前逐字一致。
        let typed: Vec<&Param> = inner_params.iter().filter(|p| p.ty.is_some()).collect();
        let count = typed.len();
        let (group, rest) = split_params_at(params, count);
        if !group.is_empty() && group.len() == count {
            let render_ty = |ty: &Type| super::types::format_type(ty, ctx, source_map);
            let named: Vec<String> = typed
                .iter()
                .zip(group.iter())
                .filter_map(|(t, p)| {
                    let ty = t.ty.as_ref()?;
                    Some(render_param(&p.name, p.is_mut, Some(ty), &render_ty))
                })
                .collect();
            let ret = format_return_with_names(return_type, rest, ctx, source_map);
            return format!("({}) -> {}", named.join(", "), ret);
        }
    }
    super::types::format_type(ty, ctx, source_map)
}

/// 括号内层的返回类型格式化：`Fn` 内层要按签名参数名补全（`Paren` 与 RFC-027 §3
/// 的 `NamedParen` 共用——两者都声明「括号内是完整类型（值）」，参数名不得外拍）。
fn format_paren_inner_with_names(
    inner: &Type,
    params: &[Param],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    match inner {
        Type::Fn {
            params: inner_params,
            return_type,
        } => {
            // 口径同 format_return_with_names：名字取拍平签名形参，
            // 类型取本层 Type::Fn.params 的带类型项（无类型形参不进类型位）。
            let typed: Vec<&Param> = inner_params.iter().filter(|p| p.ty.is_some()).collect();
            let count = typed.len();
            let (group, rest) = split_params_at(params, count);
            if !group.is_empty() && group.len() == count {
                let render_ty = |ty: &Type| super::types::format_type(ty, ctx, source_map);
                let named: Vec<String> = typed
                    .iter()
                    .zip(group.iter())
                    .filter_map(|(t, p)| {
                        let ty = t.ty.as_ref()?;
                        Some(render_param(&p.name, p.is_mut, Some(ty), &render_ty))
                    })
                    .collect();
                let ret = format_return_with_names(return_type, rest, ctx, source_map);
                format!("({}) -> {}", named.join(", "), ret)
            } else {
                super::types::format_type(inner, ctx, source_map)
            }
        }
        other => super::types::format_type(other, ctx, source_map),
    }
}

/// 按 count 切分参数切片
fn split_params_at(
    params: &[Param],
    count: usize,
) -> (&[Param], &[Param]) {
    let count = count.min(params.len());
    params.split_at(count)
}

/// 格式化 match 表达式
fn format_match_expr(
    match_expr: &Expr,
    arms: &[MatchArm],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let indent = ctx.indent_str();
    let mut inner_ctx = ctx.clone();
    inner_ctx.indent();
    let inner_indent = inner_ctx.indent_str();

    // 计算最长的 pattern 长度，用于对齐
    let max_pattern_len = arms
        .iter()
        .map(|arm| format_pattern(&arm.pattern, ctx, source_map).len())
        .max()
        .unwrap_or(0);

    let mut result = format!("match {} {{\n", format_expr(match_expr, ctx, source_map));

    for arm in arms {
        let pattern_str = format_pattern(&arm.pattern, ctx, source_map);
        let body_str = format_block_inline(&arm.body, &inner_ctx, source_map);
        let pattern_len = pattern_str.len();

        // 超过行宽时 pattern 换行
        let line_len = inner_indent.len() + pattern_len + 4 + body_str.len();
        if line_len > ctx.options.line_width && pattern_len > 10 {
            // pattern 过长，换行
            result.push_str(&format!(
                "{}{}\n{}    -> {},\n",
                inner_indent, pattern_str, inner_indent, body_str
            ));
        } else {
            // 对齐 pattern
            let padding = " ".repeat(max_pattern_len.saturating_sub(pattern_len));
            result.push_str(&format!(
                "{}{}{} -> {},\n",
                inner_indent, pattern_str, padding, body_str
            ));
        }
    }

    result.push_str(&indent);
    result.push('}');
    result
}

/// 格式化模式
pub fn format_pattern(
    pat: &Pattern,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    match pat {
        Pattern::Wildcard => "_".to_string(),
        Pattern::Identifier(name) => name.clone(),
        Pattern::Literal(lit) => format_literal(lit, ctx),
        Pattern::Tuple(pats) => {
            let items: Vec<String> = pats
                .iter()
                .map(|p| format_pattern(p, ctx, source_map))
                .collect();
            format!("({})", items.join(", "))
        }
        Pattern::Struct { name, fields, rest } => {
            let mut field_strs: Vec<String> = fields
                .iter()
                .map(|(field_name, is_mut, pat)| {
                    // 简写绑定还原：解析器把 `x` 展开成 `x: Identifier(x)`，
                    // 输出侧写回 `x`（`x: x` 与 `x` 同义，简写才是幂等形态）。
                    if !*is_mut
                        && matches!(
                            pat.as_ref(),
                            Pattern::Identifier(bound) if bound == field_name
                        )
                    {
                        return field_name.clone();
                    }
                    let mut_str = if *is_mut { "mut " } else { "" };
                    format!(
                        "{}{}: {}",
                        mut_str,
                        field_name,
                        format_pattern(pat, ctx, source_map)
                    )
                })
                .collect();
            if *rest {
                field_strs.push("..".to_string());
            }
            if field_strs.is_empty() {
                format!("{} {{}}", name)
            } else {
                format!("{} {{ {} }}", name, field_strs.join(", "))
            }
        }
        Pattern::Union {
            name,
            variant,
            pattern,
        } => {
            if name.is_empty() {
                if let Some(pat) = pattern {
                    format!("{}({})", variant, format_pattern(pat, ctx, source_map))
                } else {
                    format!("{}()", variant)
                }
            } else if let Some(pat) = pattern {
                format!(
                    "{}::{} ({})",
                    name,
                    variant,
                    format_pattern(pat, ctx, source_map)
                )
            } else {
                format!("{}::{}", name, variant)
            }
        }
        Pattern::Or(pats) => {
            let items: Vec<String> = pats
                .iter()
                .map(|p| format_pattern(p, ctx, source_map))
                .collect();
            items.join(" | ")
        }
        // 范围模式（issue #405）：端点是归一化后的字面量（负端点已带负号，
        // Int 的 to_string 直出 "-5"），双闭区间写法还原 `lo..hi`
        Pattern::Range { lo, hi } => {
            format!("{}..{}", format_literal(lo, ctx), format_literal(hi, ctx))
        }
        Pattern::Guard { pattern, condition } => {
            format!(
                "{} if {}",
                format_pattern(pattern, ctx, source_map),
                format_expr(condition, ctx, source_map)
            )
        }
    }
}

/// 格式化代码块
pub fn format_block(
    block: &Block,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let mut inner_ctx = ctx.clone();
    inner_ctx.indent();
    let inner_indent = inner_ctx.indent_str();
    let outer_indent = ctx.indent_str();

    // §6.3 空代码块：输出 {}
    if block.stmts.is_empty() {
        return "{}".to_string();
    }

    // §6.2 单行代码块：检查是否可以使用单行格式
    // 条件：只有一个语句，且块内没有注释
    if block.stmts.len() == 1 {
        let stmt = &block.stmts[0];
        // 检查是否有前导注释（上界用语句起点偏移：与语句同行的行末注释不算前导注释）
        let leading_comments =
            source_map.comments_before_offset(block.span.start.line, stmt.span.start.offset);
        // 检查块内是否夹着注释——只要有，折叠就会把注释挪位或丢掉，必须撑开。
        //
        // 判据用 `{`/`}` 配对（偏移口径），而不是只看「语句行末那一条注释」：
        // 语句自身的 span 可能不覆盖它的 body（Binding 的 span 只到声明头），
        // 用语句结束偏移切片会把 body 里的 `}` 误判成「块外」，于是
        // `{ f = (x) => { x * 2 } // c }` 这种块会被折叠、注释随之丢失。
        // `{ x * 2 } // c` 的注释在配对 `}` 之外，故仍允许折叠（注释由外层输出）。
        //
        // 配对失败时（解析器合成的块，如单表达式 lambda 体）退化为原行号判据。
        let comment_inside = match source_map.block_close_offset(block.span.start.offset) {
            Some(close) => source_map.comments.iter().any(|c| {
                c.span.start.offset > block.span.start.offset && c.span.end.offset <= close
            }),
            None => source_map
                .trailing_comment_on_line(stmt.span.end.line)
                .map(|c| {
                    source_map.comment_is_inside_block(stmt.span.end.offset, c.span.start.offset)
                })
                .unwrap_or(false),
        };

        if leading_comments.is_empty() && !comment_inside {
            let stmt_str = super::stmt::format_stmt(&stmt.kind, &inner_ctx, source_map);
            let single_line = format!("{{ {} }}", stmt_str);

            // 检查单行格式是否超过行宽
            if ctx.indent_width() + single_line.len() <= ctx.options.line_width {
                return single_line;
            }
        }
    }

    // §6.2 单行代码块（多语句）：源里块体在同一行且无内部注释时，保持单行
    // 并用 `; ` 分隔——「同行多语句用分号」（syntax.md §3.1）的 formatter 面。
    if block.stmts.len() > 1
        && source_map
            .block_close_offset(block.span.start.offset)
            .is_some()
    {
        let first_line = block.stmts[0].span.start.line;
        let all_on_first_line = block.stmts.iter().all(|s| s.span.start.line == first_line);
        let close = source_map
            .block_close_offset(block.span.start.offset)
            .unwrap_or(usize::MAX);
        let comment_inside = source_map
            .comments
            .iter()
            .any(|c| c.span.start.offset > block.span.start.offset && c.span.end.offset <= close);
        if all_on_first_line && !comment_inside {
            let parts: Vec<String> = block
                .stmts
                .iter()
                .map(|stmt| super::stmt::format_stmt(&stmt.kind, &inner_ctx, source_map))
                .collect();
            let single_line = format!("{{ {} }}", parts.join("; "));
            if ctx.indent_width() + single_line.len() <= ctx.options.line_width {
                return single_line;
            }
        }
    }

    let mut result = "{\n".to_string();

    for (i, stmt) in block.stmts.iter().enumerate() {
        // 输出语句前的注释
        if i == 0 {
            // 第一个语句：输出块开始到第一个语句之间的注释
            // （上界用语句起点偏移，避免把语句自身的行末注释当作前导注释重复输出）
            let comments = source_map.claim_unemitted(
                source_map.comments_before_offset(block.span.start.line, stmt.span.start.offset),
            );
            for comment in &comments {
                result.push_str(&inner_indent);
                result.push_str(&comment.content);
                result.push('\n');
            }
        } else {
            // 下界用上一条语句的**起始行**：与 module.rs 同理，lambda 单表达式体的
            // 合成语句 span 不可靠，用它算下界会跳过其后的注释；重复由账本兜底。
            let prev_start = block.stmts[i - 1].span.start.line;
            let comments = source_map.claim_unemitted(
                source_map.comments_before_offset(prev_start, stmt.span.start.offset),
            );
            for comment in &comments {
                result.push_str(&inner_indent);
                result.push_str(&comment.content);
                result.push('\n');
            }
        }

        let stmt_str = super::stmt::format_stmt(&stmt.kind, &inner_ctx, source_map);
        result.push_str(&inner_indent);
        result.push_str(&stmt_str);
        result.push('\n');

        // 处理行末注释
        source_map.append_trailing_comment(&mut result, stmt.span.end.line, stmt.span.end.offset);
    }

    result.push_str(&outer_indent);
    result.push('}');
    result
}

/// 格式化内联块（用于 match arm 等场景）
fn format_block_inline(
    block: &Block,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    format_block(block, ctx, source_map)
}

/// 格式化 lambda 表达式
fn format_lambda(
    params: &[Param],
    body: &Block,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let params_str = format_params(params, ctx, source_map);
    // 如果 body 只有一条 return 语句，使用简洁形式 => expr
    if body.stmts.len() == 1 {
        if let Stmt {
            kind: StmtKind::Return(Some(expr)),
            ..
        } = &body.stmts[0]
        {
            return format!("{} => {}", params_str, format_expr(expr, ctx, source_map));
        }
    }
    format!("{} => {}", params_str, format_block(body, ctx, source_map))
}

/// 格式化 f-string
fn format_fstring(
    segments: &[FStringSegment],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let mut result = "f\"".to_string();
    for seg in segments {
        match seg {
            FStringSegment::Text(text) => {
                // Text 段持有解码后的字面内容（#402）：重转义为合法的
                // f-string 源码——控制字符回到 \n 等形式（与字符串字面量
                // 输出一致），花括号翻倍避免被重新解析为插值
                for c in text.chars() {
                    match c {
                        '{' | '}' => {
                            result.push(c);
                            result.push(c);
                        }
                        '\n' => result.push_str("\\n"),
                        '\r' => result.push_str("\\r"),
                        '\t' => result.push_str("\\t"),
                        '\0' => result.push_str("\\0"),
                        '\\' => result.push_str("\\\\"),
                        '"' => result.push_str("\\\""),
                        c => result.push(c),
                    }
                }
            }
            FStringSegment::Interpolation { expr, format_spec } => {
                result.push('{');
                result.push_str(&format_expr(expr, ctx, source_map));
                if let Some(spec) = format_spec {
                    result.push(':');
                    result.push_str(spec);
                }
                result.push('}');
            }
        }
    }
    result.push('"');
    result
}

/// 格式化列表，支持元素过多时换行
pub(crate) fn format_list(
    exprs: &[Expr],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let items: Vec<String> = exprs
        .iter()
        .map(|e| format_expr(e, ctx, source_map))
        .collect();
    super::delimited::format_delimited_list("[", "]", &items, None, ctx)
}

/// 格式化字典，支持元素过多时换行
pub(crate) fn format_dict(
    pairs: &[(Expr, Expr)],
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let items: Vec<String> = pairs
        .iter()
        .map(|(k, v)| {
            format!(
                "{}: {}",
                format_expr(k, ctx, source_map),
                format_expr(v, ctx, source_map)
            )
        })
        .collect();
    super::delimited::format_delimited_list("{", "}", &items, None, ctx)
}

/// 格式化字段访问，处理链式调用换行
fn format_field_access(
    inner: &Expr,
    field: &str,
    ctx: &FormatContext,
    source_map: &SourceMap,
) -> String {
    let inner_str = format_expr(inner, ctx, source_map);
    let field_str = format!(".{}", field);

    // 计算完整表达式的长度
    let total_len = inner_str.len() + field_str.len() + ctx.indent_width();

    // 如果不超过行宽，使用单行格式
    if total_len <= ctx.options.line_width {
        return format!("{}{}", inner_str, field_str);
    }

    // 需要换行时，每行一个方法调用，保持缩进
    let indent = ctx.indent_str();
    let inner_indent = format!("{}{}", indent, " ".repeat(ctx.options.indent_width));

    // 检查是否是链式调用（FieldAccess 嵌套）
    if let Expr::FieldAccess { .. } = inner {
        // 链式调用：换行并增加缩进
        return format!("{}\n{}{}", inner_str, inner_indent, field_str);
    }

    // 普通字段访问
    format!("{}{}", inner_str, field_str)
}
