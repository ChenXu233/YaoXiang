//! 函数返回借用的来源摘要 — RFC-009 §2.2 / RFC-009a §所有者、返回来源与字段访问路径。
//!
//! 摘要只保存相对参数序号和字段路径。记录根引用可从多个形参之一返回；
//! 无法验证的转发与更复杂的投影保持 `Unproven`。

use crate::ast::{Block, Expr, Param, Stmt, StmtKind};
use crate::frontend::core::types::eval::written_table::TypeTable;
use crate::frontend::core::types::MonoType;
use crate::util::span::Span;

pub use crate::frontend::module::{AccessPath, BorrowOrigin, FunctionBorrowSummary};

/// 方法声明（Type.method: ...）的公开摘要输入：类型名、方法名、实现体与声明位置。
pub struct MethodDeclaration<'a> {
    pub type_name: &'a str,
    pub method_name: &'a str,
    pub value: Option<&'a Expr>,
    pub span: Span,
}

/// 方法返回借用的来源摘要及显式实参名（不含接收者）。
pub struct MethodBorrowSummary {
    pub summary: FunctionBorrowSummary,
    pub formals: Vec<String>,
}

/// 从模块项识别方法声明；非方法声明返回 None。
pub fn method_declaration(stmt: &Stmt) -> Option<MethodDeclaration<'_>> {
    let StmtKind::Assign { target, value, .. } = &stmt.kind else {
        return None;
    };
    let Expr::FieldAccess {
        expr, field, span, ..
    } = target.as_ref()
    else {
        return None;
    };
    let Expr::Var(type_name, _) = expr.as_ref() else {
        return None;
    };
    Some(MethodDeclaration {
        type_name,
        method_name: field,
        value: value.as_deref(),
        span: *span,
    })
}

/// 方法返回借用摘要的唯一计算入口：只看已解析签名与声明体，
/// 返回非 Ref 或签名不是 Fn 时不产生摘要；缺直接 lambda 体时保留 Unproven。
pub fn summarize_method_declaration(
    signature: &MonoType,
    value: Option<&Expr>,
    declaration_span: Span,
    type_table: &TypeTable,
) -> Option<MethodBorrowSummary> {
    let MonoType::Fn { return_type, .. } = signature else {
        return None;
    };
    if !matches!(return_type.as_ref(), MonoType::Ref { .. }) {
        return None;
    }
    if let Some(Expr::Lambda { params, body, .. }) = value {
        let summary = summarize_return_borrow(params, body, Some(signature), Some(type_table));
        let formals = params
            .iter()
            .skip(1)
            .map(|param| param.name.clone())
            .collect();
        return Some(MethodBorrowSummary { summary, formals });
    }
    Some(MethodBorrowSummary {
        summary: FunctionBorrowSummary::Unproven {
            reason: "method body is not a direct lambda declaration".to_string(),
            span: declaration_span,
        },
        formals: Vec::new(),
    })
}

enum Projection {
    Param { index: usize, path: AccessPath },
    Local { owner: String, span: Span },
    Unsupported { reason: String, span: Span },
}

/// 只从声明的借用形参及已经解析的字段路径导出来源。
pub fn summarize_return_borrow(
    params: &[Param],
    body: &Block,
    function_type: Option<&MonoType>,
    type_table: Option<&TypeTable>,
) -> FunctionBorrowSummary {
    let mut origins = Vec::new();
    let mut failure = None;
    let mut record = |expr: Option<&Expr>, span| {
        let exit =
            match expr.map(|e| projection_of_return_expr(e, params, function_type, type_table)) {
                Some(Projection::Param { index, path }) => {
                    origins.push(BorrowOrigin { param: index, path });
                    return;
                }
                Some(Projection::Local { owner, span }) => {
                    FunctionBorrowSummary::LocalEscape { owner, span }
                }
                Some(Projection::Unsupported { reason, span }) => {
                    FunctionBorrowSummary::Unproven { reason, span }
                }
                None => FunctionBorrowSummary::Unproven {
                    reason: "cannot determine the returned owner on this path".into(),
                    span,
                },
            };
        if failure.is_none() || matches!(exit, FunctionBorrowSummary::LocalEscape { .. }) {
            failure = Some(exit);
        }
    };
    visit_exits(body, true, &mut record);
    if let Some(failure) = failure {
        return failure;
    }
    origins.sort_unstable();
    origins.dedup();
    if origins.is_empty() {
        return FunctionBorrowSummary::Unproven {
            reason: "no closed borrow origin at function exit".into(),
            span: body.span,
        };
    }
    if origins.len() > 1 {
        let record_return = match (function_type, type_table) {
            (Some(MonoType::Fn { return_type, .. }), Some(table)) => {
                resolved_fields(return_type, table).is_some()
            }
            _ => false,
        };
        if !record_return || origins.iter().any(|origin| !origin.path.0.is_empty()) {
            return FunctionBorrowSummary::Unproven {
                reason: "multiple return borrow origins must address whole record parameters"
                    .into(),
                span: body.span,
            };
        }
    }
    FunctionBorrowSummary::Parameters(origins)
}

/// 外部绑定到被绑函数时的来源参数重排。
///
/// 只接受单个绑定位置（负索引按总形参数归一）：接收者占据被绑位，
/// 其余形参保持原序成为方法的显式实参。返回借用来源与形参名表同步重排；
/// 多绑定位置无法唯一对应方法接收者，保守返回 `None`。
pub fn adapt_external_binding_summary(
    summary: &FunctionBorrowSummary,
    formals: &[String],
    positions: &[i64],
    total: usize,
) -> Option<(FunctionBorrowSummary, Vec<String>)> {
    if positions.len() != 1 || total == 0 {
        return None;
    }
    let raw = positions[0];
    let bound = if raw < 0 { raw + total as i64 } else { raw };
    let bound = usize::try_from(bound).ok()?;
    if bound >= total {
        return None;
    }
    if !formals.is_empty() && formals.len() != total {
        return None;
    }
    let mapped_formals = if formals.is_empty() {
        Vec::new()
    } else {
        formals
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != bound)
            .map(|(_, name)| name.clone())
            .collect()
    };
    let mapped_summary = match summary {
        FunctionBorrowSummary::Parameters(origins) => {
            let mut mapped = origins.clone();
            for origin in &mut mapped {
                if origin.param >= total {
                    return None;
                }
                origin.param = if origin.param == bound {
                    0
                } else if origin.param < bound {
                    origin.param + 1
                } else {
                    origin.param
                };
            }
            mapped.sort_unstable();
            FunctionBorrowSummary::Parameters(mapped)
        }
        other => other.clone(),
    };
    Some((mapped_summary, mapped_formals))
}

/// 只有处于返回位置的块才贡献隐式尾值。循环体只贡献显式返回，另保留零轮路径。
fn visit_exits(
    block: &Block,
    tail: bool,
    record: &mut impl FnMut(Option<&Expr>, Span),
) {
    if tail && block.stmts.is_empty() {
        record(None, block.span);
    }
    for (i, stmt) in block.stmts.iter().enumerate() {
        let value = tail && i + 1 == block.stmts.len();
        match &stmt.kind {
            StmtKind::Expr(expr) => visit_value(expr, value, record),
            StmtKind::Return(Some(expr)) => visit_value(expr, true, record),
            StmtKind::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => visit_branches(
                condition,
                then_branch,
                else_if_branches,
                else_branch.as_deref(),
                value,
                record,
            ),
            StmtKind::For { iterable, body, .. } if !value => {
                visit_value(iterable, false, record);
                visit_exits(body, false, record);
            }
            // 重新绑定可能使参数名不再代表入口处的所有者，不从最后一条语句猜来源。
            _ => record(None, stmt.span),
        }
        if crate::ast::block_diverges(std::slice::from_ref(stmt)) {
            break;
        }
    }
}

fn visit_value(
    expr: &Expr,
    tail: bool,
    record: &mut impl FnMut(Option<&Expr>, Span),
) {
    match expr {
        Expr::Return(Some(value), _) => visit_value(value, true, record),
        Expr::Block(block) => visit_exits(block, tail, record),
        Expr::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => visit_branches(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            tail,
            record,
        ),
        Expr::While {
            condition, body, ..
        }
        | Expr::For {
            iterable: condition,
            body,
            ..
        } if !tail => {
            visit_value(condition, false, record);
            visit_exits(body, false, record);
        }
        _ if tail => record(Some(expr), expr.span()),
        Expr::Var(..) | Expr::Lit(..) | Expr::Lambda { .. } => {}
        Expr::BinOp {
            op, left, right, ..
        } if *op != crate::ast::BinOp::Assign => {
            visit_value(left, false, record);
            visit_value(right, false, record);
        }
        Expr::FieldAccess { expr, .. } | Expr::UnOp { expr, .. } => {
            visit_value(expr, false, record)
        }
        _ => record(None, expr.span()),
    }
}

fn visit_branches(
    condition: &Expr,
    then_branch: &Block,
    alternatives: &[(Box<Expr>, Box<Block>)],
    fallback: Option<&Block>,
    tail: bool,
    record: &mut impl FnMut(Option<&Expr>, Span),
) {
    for (guard, branch) in std::iter::once((condition, then_branch))
        .chain(alternatives.iter().map(|(g, b)| (g.as_ref(), b.as_ref())))
    {
        visit_value(guard, false, record);
        if !matches!(guard, Expr::Lit(crate::ast::Literal::Bool(false), _)) {
            visit_exits(branch, tail, record);
        }
        if matches!(guard, Expr::Lit(crate::ast::Literal::Bool(true), _)) {
            return;
        }
    }
    if let Some(block) = fallback {
        visit_exits(block, tail, record);
    } else if tail {
        record(None, condition.span());
    }
}

fn projection_of_return_expr(
    expr: &Expr,
    params: &[Param],
    function_type: Option<&MonoType>,
    type_table: Option<&TypeTable>,
) -> Projection {
    match expr {
        Expr::Borrow {
            mutable,
            expr: inner,
            span,
        } => {
            if *mutable == return_is_mutable_borrow(function_type) {
                projection_of_expr(inner, params, function_type, type_table)
            } else {
                Projection::Unsupported {
                    reason: "returned borrow mutability does not match the signature".to_string(),
                    span: *span,
                }
            }
        }
        Expr::Var(..) | Expr::FieldAccess { .. } => {
            projection_of_expr(expr, params, function_type, type_table)
        }
        other => Projection::Unsupported {
            reason: "return value is not a direct &parameter projection".to_string(),
            span: other.span(),
        },
    }
}

fn return_is_mutable_borrow(function_type: Option<&MonoType>) -> bool {
    matches!(
        function_type,
        Some(MonoType::Fn { return_type, .. })
            if matches!(return_type.as_ref(), MonoType::Ref { mutable: true, .. })
    )
}

fn projection_of_expr(
    expr: &Expr,
    params: &[Param],
    function_type: Option<&MonoType>,
    type_table: Option<&TypeTable>,
) -> Projection {
    match expr {
        Expr::Var(name, span) => match params.iter().position(|param| param.name == *name) {
            Some(index) => match function_type {
                Some(MonoType::Fn {
                    params: signature, ..
                }) => match signature.get(index) {
                    Some(MonoType::Ref { mutable, .. })
                        if *mutable == return_is_mutable_borrow(function_type) =>
                    {
                        Projection::Param {
                            index,
                            path: AccessPath::root(),
                        }
                    }
                    Some(MonoType::Ref { .. }) => Projection::Unsupported {
                        reason: "borrow source mutability does not match return type".to_string(),
                        span: *span,
                    },
                    None => Projection::Unsupported {
                        reason: "missing source parameter".to_string(),
                        span: *span,
                    },
                    Some(_) => Projection::Local {
                        owner: name.clone(),
                        span: *span,
                    },
                },
                _ => Projection::Unsupported {
                    reason: "unresolved borrow parameter signature".to_string(),
                    span: *span,
                },
            },
            None => Projection::Local {
                owner: name.clone(),
                span: *span,
            },
        },
        Expr::FieldAccess {
            expr: inner,
            field,
            span,
        } => match projection_of_expr(inner, params, function_type, type_table) {
            Projection::Param { index, mut path } => {
                let Some(field_index) =
                    field_index_at_path(function_type, type_table, index, &path, field)
                else {
                    return Projection::Unsupported {
                        reason: "field projection lacks a resolved numeric field index".to_string(),
                        span: *span,
                    };
                };
                path.push_field(field_index);
                Projection::Param { index, path }
            }
            // 局部投影仍归属局部所有者；字段名不改变它离开函数即失效的事实。
            Projection::Local { owner, .. } => Projection::Local { owner, span: *span },
            unsupported => unsupported,
        },
        other => Projection::Unsupported {
            reason: "borrow projection is not rooted directly at a parameter".to_string(),
            span: other.span(),
        },
    }
}

fn field_index_at_path(
    function_type: Option<&MonoType>,
    type_table: Option<&TypeTable>,
    param: usize,
    path: &AccessPath,
    field: &str,
) -> Option<usize> {
    let MonoType::Fn { params, .. } = function_type? else {
        return None;
    };
    let mut current = params.get(param)?.clone();
    let table = type_table?;
    for &index in &path.0 {
        current = resolved_fields(&current, table)?.get(index)?.ty.clone();
    }
    resolve_field(&current, table, field).map(|(index, _)| index)
}

pub(in crate::frontend::core::sema) fn resolve_field(
    ty: &MonoType,
    table: &TypeTable,
    field: &str,
) -> Option<(usize, MonoType)> {
    resolved_fields(ty, table)?
        .into_iter()
        .enumerate()
        .find(|(_, member)| member.name == field)
        .map(|(index, member)| (index, member.ty))
}

/// 被引用类型按声明身份展开；递归别名不产生字段证据。
pub(in crate::frontend::core::sema) fn resolved_fields<'a>(
    mut ty: &'a MonoType,
    table: &'a TypeTable,
) -> Option<Vec<crate::frontend::core::types::mono::StructFieldInfo>> {
    let mut seen = std::collections::HashSet::new();
    loop {
        match ty {
            MonoType::Ref { inner, .. } => ty = inner,
            MonoType::TypeRef(name) => {
                if !seen.insert(name.clone()) {
                    return None;
                }
                let declaration = if name.module().is_empty() {
                    table.get(name.bare())
                } else {
                    table.get_by_identity(name)
                }?;
                ty = &declaration.body;
            }
            MonoType::Struct(st) => return Some(st.instantiated_fields()),
            _ => return None,
        }
    }
}
