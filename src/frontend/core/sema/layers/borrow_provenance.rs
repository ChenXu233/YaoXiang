//! 函数返回借用的最小来源摘要 — RFC-009 §2.2 / RFC-009a §所有者、返回来源与字段访问路径。
//!
//! 本切片只解释自由函数直接返回参数投影的形态：`&param` 或 `&param.field...`。
//! 摘要只保存相对参数序号和字段路径，不携带 `BrandId`/CFG，因此可在调用点
//! 替换为实际所有者。控制流、聚合与调用转发均明确返回 `Unproven`，不猜来源。

use crate::ast::{Block, Expr, Param, StmtKind};
use crate::util::span::Span;

/// 从根所有者到被借用位置的字段路径。首切片只认具名字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessPath(Vec<String>);

impl AccessPath {
    pub fn root() -> Self {
        Self(Vec::new())
    }

    pub fn from_segments(segments: Vec<String>) -> Self {
        Self(segments)
    }

    pub fn append(
        &self,
        other: &Self,
    ) -> Self {
        let mut path = self.0.clone();
        path.extend(other.0.iter().cloned());
        Self(path)
    }

    pub fn push_field(
        &mut self,
        field: String,
    ) {
        self.0.push(field);
    }

    /// 两路径是否在根前缀处相交：根覆盖全部后代，兄弟字段互不重叠。
    pub fn overlaps(
        &self,
        other: &Self,
    ) -> bool {
        self.is_prefix_of(other) || other.is_prefix_of(self)
    }

    fn is_prefix_of(
        &self,
        other: &Self,
    ) -> bool {
        self.0.len() <= other.0.len() && self.0.iter().zip(other.0.iter()).all(|(a, b)| a == b)
    }
}

/// 返回值借用的相对来源：第 `param_index` 个参数的 `path` 投影。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorrowOrigin {
    pub param_index: usize,
    pub path: AccessPath,
}

/// 单个直接 `&T` 返回的自由函数摘要。
#[derive(Debug, Clone)]
pub enum FunctionBorrowSummary {
    /// 来源已闭合到唯一参数与字段路径。
    SharedParam(BorrowOrigin),
    /// 返回借用来自局部所有者，离开函数即失效。
    LocalEscape { owner: String, span: Span },
    /// 首切片不能闭合该返回来源，必须按 Unproven 拒绝。
    Unproven { reason: String, span: Span },
}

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
    let projection = projection_of_return_expr(expr, params);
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
        Projection::Param { index, path } => FunctionBorrowSummary::SharedParam(BorrowOrigin {
            param_index: index,
            path,
        }),
        Projection::Local { owner, span } => FunctionBorrowSummary::LocalEscape { owner, span },
        Projection::Unsupported { reason, span } => {
            FunctionBorrowSummary::Unproven { reason, span }
        }
    }
}

fn projection_of_return_expr(
    expr: &Expr,
    params: &[Param],
) -> Projection {
    match expr {
        Expr::Borrow {
            mutable: false,
            expr: inner,
            ..
        } => projection_of_expr(inner, params),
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
        } => match projection_of_expr(inner, params) {
            Projection::Param { index, mut path } => {
                path.push_field(field.clone());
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
    fn walk(
        expr: &Expr,
        fields: &mut Vec<String>,
    ) -> Option<String> {
        match expr {
            Expr::Var(name, _) => Some(name.clone()),
            Expr::FieldAccess { expr, field, .. } => {
                fields.push(field.clone());
                walk(expr, fields)
            }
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
    let mut fields = Vec::new();
    let owner = walk(target, &mut fields)?;
    fields.reverse();
    Some((owner, AccessPath::from_segments(fields)))
}
