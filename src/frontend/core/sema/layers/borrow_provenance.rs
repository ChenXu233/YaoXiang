//! 函数返回借用的最小来源摘要 — RFC-009 §2.2 / RFC-009a §所有者、返回来源与字段访问路径。
//!
//! 摘要只解释自由函数直接返回参数投影的形态：`&param` 或 `&param.field...`。
//! 多个显式返回与 `if` 分支只有在投影到同一参数和同一路径时才合并；不同来源、
//! 不同路径、无法闭合的表达式以及尚未建模的控制流一律 `Unproven`，不猜来源。

use crate::ast::{Block, Expr, Param, Stmt, StmtKind};
use crate::util::span::Span;

/// 从根所有者到被借用位置的字段路径。本切片只认具名字段。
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

/// 返回值借用的相对来源：第 `param_index` 个形参（名为 `param_name`）的 `path` 投影。
///
/// 保存形参名是为了在调用点同时支持按位置与具名实参，不能按调用实参顺序猜。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BorrowOrigin {
    pub param_index: usize,
    pub param_name: String,
    pub path: AccessPath,
}

/// 单个直接 `&T` 返回的自由函数摘要。
#[derive(Debug, Clone)]
pub enum FunctionBorrowSummary {
    /// 所有已建模返回路径闭合到同一参数与字段路径。
    SharedParam(BorrowOrigin),
    /// 返回借用来自局部所有者，离开函数即失效。
    LocalEscape { owner: String, span: Span },
    /// 首切片不能闭合该返回来源，必须按 Unproven 拒绝。
    Unproven { reason: String, span: Span },
}

#[derive(Debug, Clone)]
enum Projection {
    Param {
        index: usize,
        path: AccessPath,
        span: Span,
    },
    Local {
        owner: String,
        span: Span,
    },
    Unsupported {
        reason: String,
        span: Span,
    },
}

/// 一条路径分析的返回出口集合，以及当前语句序列是否还能继续到后继。
/// 控制流只建立这一份结构；每个分支共用同一个表达式投影函数。
#[derive(Debug, Default)]
struct ReturnFlow {
    exits: Vec<Projection>,
    may_continue: bool,
    unknown: Option<(String, Span)>,
}

impl ReturnFlow {
    fn from_exit(exit: Projection) -> Self {
        Self {
            exits: vec![exit],
            may_continue: false,
            unknown: None,
        }
    }

    fn opaque_continue(
        reason: &str,
        span: Span,
    ) -> Self {
        Self {
            exits: Vec::new(),
            may_continue: true,
            unknown: Some((reason.to_string(), span)),
        }
    }
}

/// 识别函数所有已建模返回路径共享的 `&param.field...`；调用方只对直接返回 `Ref` 的自由函数调用。
pub fn summarize_shared_return(
    params: &[Param],
    body: &Block,
) -> FunctionBorrowSummary {
    let flow = analyze_statements(&body.stmts, params, true);
    // 任一确定返回局部所有者的路径都足以判定逃逸；即便其他路径仍未知，
    // 报具体 E2018 比泛化的“不能证明”更能指出真实缺陷。
    if let Some(Projection::Local { owner, span }) = flow
        .exits
        .iter()
        .find(|exit| matches!(exit, Projection::Local { .. }))
    {
        return FunctionBorrowSummary::LocalEscape {
            owner: owner.clone(),
            span: *span,
        };
    }
    if let Some((reason, span)) = flow.unknown {
        return FunctionBorrowSummary::Unproven { reason, span };
    }
    let mut shared: Option<BorrowOrigin> = None;
    for exit in &flow.exits {
        match exit {
            Projection::Unsupported { reason, span } => {
                return FunctionBorrowSummary::Unproven {
                    reason: reason.clone(),
                    span: *span,
                };
            }
            Projection::Param { index, path, span } => {
                let origin = BorrowOrigin {
                    param_index: *index,
                    param_name: params[*index].name.clone(),
                    path: path.clone(),
                };
                if let Some(first) = &shared {
                    if first.param_index != origin.param_index || first.path != origin.path {
                        return FunctionBorrowSummary::Unproven {
                            reason:
                                "return paths disagree on parameter or access path; cannot select one owner"
                                    .to_string(),
                            span: *span,
                        };
                    }
                } else {
                    shared = Some(origin);
                }
            }
            // 上面已经单独处理了任一 Local 出口。
            Projection::Local { .. } => unreachable!("local exits handled above"),
        }
    }
    if flow.may_continue {
        return FunctionBorrowSummary::Unproven {
            reason: "not every return path yields a tracked borrow origin".to_string(),
            span: body.span,
        };
    }
    match shared {
        Some(origin) => FunctionBorrowSummary::SharedParam(origin),
        None => FunctionBorrowSummary::Unproven {
            reason: "function has no return path producing a direct borrow projection".to_string(),
            span: body.span,
        },
    }
}

fn analyze_statements(
    stmts: &[Stmt],
    params: &[Param],
    tail_value: bool,
) -> ReturnFlow {
    let mut exits = Vec::new();
    let mut unknown = None;
    let mut may_continue = true;
    for (index, stmt) in stmts.iter().enumerate() {
        if !may_continue {
            break;
        }
        let is_tail = tail_value && index + 1 == stmts.len();
        let flow = analyze_statement(stmt, params, is_tail);
        exits.extend(flow.exits);
        if unknown.is_none() {
            unknown = flow.unknown;
        }
        may_continue = flow.may_continue;
    }
    ReturnFlow {
        exits,
        may_continue,
        unknown,
    }
}

fn analyze_statement(
    stmt: &Stmt,
    params: &[Param],
    is_tail: bool,
) -> ReturnFlow {
    match &stmt.kind {
        StmtKind::Return(Some(expr)) => analyze_value_expr(expr, params),
        StmtKind::Return(None) => ReturnFlow::from_exit(Projection::Unsupported {
            reason: "bare return does not produce a borrow value".to_string(),
            span: stmt.span,
        }),
        StmtKind::Expr(expr) => match expr.as_ref() {
            Expr::Return(Some(inner), _) => analyze_value_expr(inner, params),
            Expr::Return(None, _) => ReturnFlow::from_exit(Projection::Unsupported {
                reason: "bare return does not produce a borrow value".to_string(),
                span: stmt.span,
            }),
            // `if` 无论作为语句还是尾值都走同一个分支汇合器；尾值位置才把
            // 分支块最后的裸表达式解释为结果。
            Expr::If {
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => analyze_if(
                then_branch,
                else_if_branches,
                else_branch.as_deref(),
                params,
                is_tail,
            ),
            other if is_tail => analyze_value_expr(other, params),
            // 非尾的普通语句不提供返回值；但赋值可能改变参数绑定、其他表达式
            // 可能隐藏控制流，首切片不据此宣称所有返回路径已覆盖。
            _ => ReturnFlow::opaque_continue(
                "non-tail statement may alter or bypass return flow; not modeled by this slice",
                stmt.span,
            ),
        },
        StmtKind::If {
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => analyze_if(
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            params,
            is_tail,
        ),
        _ => ReturnFlow::opaque_continue(
            "local declarations/assignments are not modeled for parameter return flow",
            stmt.span,
        ),
    }
}

fn analyze_value_expr(
    expr: &Expr,
    params: &[Param],
) -> ReturnFlow {
    if let Expr::If {
        then_branch,
        else_if_branches,
        else_branch,
        ..
    } = expr
    {
        return analyze_if(
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            params,
            true,
        );
    }
    ReturnFlow::from_exit(projection_of_return_expr(expr, params))
}

fn analyze_if(
    then_branch: &Block,
    else_if_branches: &[(Box<Expr>, Box<Block>)],
    else_branch: Option<&Block>,
    params: &[Param],
    tail_value: bool,
) -> ReturnFlow {
    let mut exits = Vec::new();
    let mut unknown = None;
    let mut may_continue = false;
    let mut absorb = |branch: ReturnFlow| {
        exits.extend(branch.exits);
        if unknown.is_none() {
            unknown = branch.unknown;
        }
        may_continue |= branch.may_continue;
    };
    absorb(analyze_statements(&then_branch.stmts, params, tail_value));
    for (_condition, branch) in else_if_branches {
        absorb(analyze_statements(&branch.stmts, params, tail_value));
    }
    match else_branch {
        Some(branch) => absorb(analyze_statements(&branch.stmts, params, tail_value)),
        None => may_continue = true,
    }
    ReturnFlow {
        exits,
        may_continue,
        unknown,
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
            span,
        } => attach_borrow_span(projection_of_expr(inner, params), *span),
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

fn attach_borrow_span(
    projection: Projection,
    span: Span,
) -> Projection {
    match projection {
        Projection::Param { index, path, .. } => Projection::Param { index, path, span },
        Projection::Local { owner, .. } => Projection::Local { owner, span },
        Projection::Unsupported { reason, .. } => Projection::Unsupported { reason, span },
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
                span: *span,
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
            Projection::Param {
                index, mut path, ..
            } => {
                path.push_field(field.clone());
                Projection::Param {
                    index,
                    path,
                    span: *span,
                }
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

/// 调用实参是否为可解析到绑定或字段投影的表达式；引用别名的底层所有者由调用上下文解析。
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
