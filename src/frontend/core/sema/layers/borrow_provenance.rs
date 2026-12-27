//! 函数返回借用的最小来源摘要 — RFC-009 §2.2 / RFC-009a §所有者、返回来源与字段访问路径。
//!
//! 本切片只解释自由函数直接返回参数投影的形态：`&param` 或 `&param.field...`。
//! 摘要只保存相对参数序号和字段路径，不携带 `BrandId`/CFG，因此可在调用点
//! 替换为实际所有者。控制流、聚合与调用转发均明确返回 `Unproven`，不猜来源。

use crate::ast::{Block, Expr, Param, StmtKind};
use crate::frontend::core::types::eval::written_table::TypeTable;
use crate::frontend::core::types::MonoType;
use crate::util::span::Span;

pub use crate::frontend::module::{AccessPath, BorrowOrigin, FunctionBorrowSummary};

enum Projection {
    Param { index: usize, path: AccessPath },
    Local { owner: String, span: Span },
    Unsupported { reason: String, span: Span },
}

/// 识别单返回 `&param.field...`；不解析函数签名，调用方只对直接返回 `Ref` 的 Lambda 调用。
pub fn summarize_single_shared_return(
    params: &[Param],
    body: &Block,
) -> FunctionBorrowSummary {
    summarize_single_shared_return_with_types(params, body, None, None)
}

pub fn summarize_single_shared_return_with_types(
    params: &[Param],
    body: &Block,
    function_type: Option<&MonoType>,
    type_table: Option<&TypeTable>,
) -> FunctionBorrowSummary {
    let Some(stmt) = body.stmts.as_slice().last() else {
        return FunctionBorrowSummary::Unproven {
            reason: "empty function body has no return origin".to_string(),
            span: body.span,
        };
    };
    let expr = match &stmt.kind {
        StmtKind::Return(Some(expr)) => expr.as_ref(),
        StmtKind::Expr(expr) => match expr.as_ref() {
            Expr::Return(Some(inner), _) => inner.as_ref(),
            other => other,
        },
        _ => {
            return FunctionBorrowSummary::Unproven {
                reason: "single return value is not a direct expression".to_string(),
                span: stmt.span,
            };
        }
    };
    let projection = projection_of_return_expr(expr, params, function_type, type_table);
    if body.stmts.len() != 1 {
        // 多个前置语句可能是控制流/重赋值：参数来源暂不闭合；但最终返回局部
        // 所有者的投影无论前缀如何都必然逃逸，保留确定的反例。
        return match projection {
            Projection::Local { owner, span } => {
                FunctionBorrowSummary::LocalEscape { owner, span }
            }
            _ => FunctionBorrowSummary::Unproven {
                reason:
                    "multiple statements or control-flow returns are not supported by the first slice"
                        .to_string(),
                span: stmt.span,
            },
        };
    }
    match projection {
        Projection::Param { index, path } => {
            FunctionBorrowSummary::SharedParam(BorrowOrigin { param: index, path })
        }
        Projection::Local { owner, span } => FunctionBorrowSummary::LocalEscape { owner, span },
        Projection::Unsupported { reason, span } => {
            FunctionBorrowSummary::Unproven { reason, span }
        }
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
            mutable: false,
            expr: inner,
            ..
        } => projection_of_expr(inner, params, function_type, type_table),
        Expr::Var(..) | Expr::FieldAccess { .. } => {
            projection_of_expr(expr, params, function_type, type_table)
        }
        Expr::Borrow {
            mutable: true,
            span,
            ..
        } => Projection::Unsupported {
            reason: "returning &mut borrows is outside the first slice".to_string(),
            span: *span,
        },
        other => Projection::Unsupported {
            reason: "return value is not a direct &parameter projection".to_string(),
            span: other.span(),
        },
    }
}

fn projection_of_expr(
    expr: &Expr,
    params: &[Param],
    function_type: Option<&MonoType>,
    type_table: Option<&TypeTable>,
) -> Projection {
    match expr {
        Expr::Var(name, span) => match params.iter().position(|param| param.name == *name) {
            Some(index) => Projection::Param {
                index,
                path: AccessPath::root(),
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

/// 调用实参是否为可解析到稳定所有者绑定的直接借用/字段投影。
pub fn borrowed_owner_projection(expr: &Expr) -> Option<(String, AccessPath)> {
    fn walk(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Var(name, _) => Some(name.clone()),
            Expr::FieldAccess { .. } => None,
            _ => None,
        }
    }
    let target = match expr {
        Expr::Borrow {
            mutable: false,
            expr,
            ..
        } => expr.as_ref(),
        Expr::Var(..) | Expr::FieldAccess { .. } => expr,
        _ => return None,
    };
    let owner = walk(target)?;
    Some((owner, AccessPath::root()))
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
    for index in &path.0 {
        current = deref_field_type(&current, type_table)?
            .get(*index)?
            .ty
            .clone();
    }
    deref_field_type(&current, type_table)?
        .iter()
        .position(|candidate| candidate.name == field)
}

fn deref_field_type(
    ty: &MonoType,
    type_table: Option<&TypeTable>,
) -> Option<Vec<crate::frontend::core::types::mono::StructFieldInfo>> {
    match ty {
        MonoType::Ref { inner, .. } => deref_field_type(inner, type_table),
        MonoType::Struct(structure) => Some(structure.instantiated_fields()),
        MonoType::TypeRef(name) => type_table
            .and_then(|table| table.get(name.bare()))
            .and_then(|poly| deref_field_type(&poly.body, type_table)),
        _ => None,
    }
}
