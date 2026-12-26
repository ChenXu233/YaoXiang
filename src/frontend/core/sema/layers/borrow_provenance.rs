//! 函数返回借用的最小来源摘要 — RFC-009 §2.2 / RFC-009a §所有者、返回来源与字段访问路径。
//!
//! 摘要解释自由函数返回参数投影或转发同模块已知自由函数借用的形态：
//! `&param`、`&param.field...`、`callee(actual...)` 的相对来源替换。
//! 多个显式返回、`if` 分支与可枚举 `match` arm 只有在投影到同一参数和同一路径时
//! 才合并；不同来源、不同路径、无法闭合的表达式以及尚未建模的控制流一律
//! `Unproven`，不猜来源。

use crate::ast::{Block, Expr, MatchArm, Module, Param, Pattern, Stmt, StmtKind};
use crate::util::span::Span;
use std::collections::{HashMap, HashSet};

pub use crate::frontend::module::{AccessPath, BorrowOrigin, FunctionBorrowSummary};

/// 方法摘要的稳定身份键：`{module}.{Type}.{method}`（经 DefPath 唯一投影）。
/// 定义模块键为空时是单模块局部键 `{Type}.{method}`；跨模块键含模块路径，
/// 同名类型/同名方法不会因全局裸名而互相覆盖。
pub fn method_borrow_summary_key(
    module: &str,
    type_name: &str,
    method: &str,
) -> String {
    crate::frontend::core::types::identity::DefPath::method(module, type_name, method).project()
}

/// 摘要定义目标的规范键：自由函数取绑定名，`Type.method` 显式目标取方法键。
/// 这里只做语法层候选定位；该目标是否真为已声明方法/函数由调用方的类型环境筛选。
pub fn borrow_summary_target_key(target: &Expr) -> Option<String> {
    match target {
        Expr::Var(name, _) => Some(name.clone()),
        Expr::FieldAccess { expr, field, .. } => {
            let Expr::Var(type_name, _) = expr.as_ref() else {
                return None;
            };
            Some(method_borrow_summary_key("", type_name, field))
        }
        _ => None,
    }
}

/// 顶层返回借用摘要候选：规范键、可选形参/体、定义位置与缺失原因。
type BorrowSummaryCandidate<'a> = (String, Option<(&'a [Param], &'a Block)>, Span, &'a str);

/// 为一个模块的自由函数与方法定义计算返回借用摘要固定点（导出提取与所有权层共用）。
///
/// `returns_shared_ref(key)` 筛选声明直接返回共享 `&T` 的已声明目标：自由函数键为
/// 裸名，方法键为 `Type.method`。候选的逆序定义/多级转发在 ≤ 候选数轮内收敛，
/// 递归、重复候选或缺失可见形参的候选不会取得 `SharedParams`。无法闭合的结果
/// 仍保留为 `Unproven` 条目，以便导出方或调用点响亮拒绝。
pub fn summarize_module_borrows<F>(
    module: &Module,
    mut returns_shared_ref: F,
) -> HashMap<String, FunctionBorrowSummary>
where
    F: FnMut(&str) -> bool,
{
    let mut candidates: Vec<BorrowSummaryCandidate<'_>> = Vec::new();
    for stmt in &module.items {
        let StmtKind::Assign {
            target,
            type_annotation,
            value,
            ..
        } = &stmt.kind
        else {
            continue;
        };
        let Some(key) = borrow_summary_target_key(target) else {
            continue;
        };
        if !returns_shared_ref(&key) {
            continue;
        }
        let annotated_params = match type_annotation {
            Some(crate::ast::Type::Fn { params, .. }) => Some(params.as_slice()),
            _ => None,
        };
        let (body, missing_reason) = match value.as_deref() {
            Some(Expr::Lambda { params, body, .. }) => {
                (Some((params.as_slice(), body.as_ref())), "")
            }
            Some(Expr::Block(body)) => match annotated_params {
                Some(params) => (Some((params, body)), ""),
                None => (
                    None,
                    "block-bodied free function has no visible formal parameter names",
                ),
            },
            _ => (
                None,
                "first slice requires a direct function body with visible parameters",
            ),
        };
        candidates.push((key, body, stmt.span, missing_reason));
    }
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    for (name, _, _, _) in &candidates {
        *name_counts.entry(name.clone()).or_default() += 1;
    }
    let duplicate_names: HashSet<String> = name_counts
        .into_iter()
        .filter(|(_, count)| *count > 1)
        .map(|(name, _)| name)
        .collect();
    let mut computed: HashMap<String, FunctionBorrowSummary> = HashMap::new();
    for _round in 0..=candidates.len() {
        let previous = computed.clone();
        let mut next = HashMap::with_capacity(candidates.len());
        for (name, body, span, missing_reason) in &candidates {
            let summary = if duplicate_names.contains(name) {
                FunctionBorrowSummary::Unproven {
                    reason:
                        "multiple same-module candidate definitions make return provenance ambiguous"
                            .to_string(),
                    span: *span,
                }
            } else if let Some((params, body)) = *body {
                summarize_shared_return(params, body, &previous)
            } else {
                FunctionBorrowSummary::Unproven {
                    reason: (*missing_reason).to_string(),
                    span: *span,
                }
            };
            next.insert(name.clone(), summary);
        }
        let stable = next == previous;
        computed = next;
        if stable {
            break;
        }
    }
    computed
}

#[derive(Debug, Clone)]
enum Projection {
    Param { index: usize, path: AccessPath },
    Local { owner: String, span: Span },
    Unsupported { reason: String, span: Span },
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
    fn completes_normally() -> Self {
        Self {
            exits: Vec::new(),
            may_continue: true,
            unknown: None,
        }
    }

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
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> FunctionBorrowSummary {
    let flow = analyze_statements(&body.stmts, params, true, summaries);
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
    let mut shared: Vec<BorrowOrigin> = Vec::new();
    for exit in &flow.exits {
        match exit {
            Projection::Unsupported { reason, span } => {
                // 未知/不支持分支使整条摘要失败，绝不只留下其余已知来源。
                return FunctionBorrowSummary::Unproven {
                    reason: reason.clone(),
                    span: *span,
                };
            }
            Projection::Param { index, path, .. } => {
                shared.push(BorrowOrigin {
                    param_index: *index,
                    param_name: params[*index].name.clone(),
                    path: path.clone(),
                });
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
    if shared.is_empty() {
        return FunctionBorrowSummary::Unproven {
            reason: "function has no return path producing a direct borrow projection".to_string(),
            span: body.span,
        };
    }
    // 排序使固定点/导出/诊断不依赖 AST 分支或 HashMap 遍历顺序；相同来源去重。
    shared.sort();
    shared.dedup();
    FunctionBorrowSummary::SharedParams(shared)
}

fn analyze_statements(
    stmts: &[Stmt],
    params: &[Param],
    tail_value: bool,
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    let mut exits = Vec::new();
    let mut unknown = None;
    let mut may_continue = true;
    for (index, stmt) in stmts.iter().enumerate() {
        if !may_continue {
            break;
        }
        let is_tail = tail_value && index + 1 == stmts.len();
        let flow = analyze_statement(stmt, params, is_tail, summaries);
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
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    match &stmt.kind {
        StmtKind::Return(Some(expr)) => analyze_value_expr(expr, params, summaries),
        StmtKind::Return(None) => ReturnFlow::from_exit(Projection::Unsupported {
            reason: "bare return does not produce a borrow value".to_string(),
            span: stmt.span,
        }),
        StmtKind::Expr(expr) => match expr.as_ref() {
            Expr::Return(Some(inner), _) => analyze_value_expr(inner, params, summaries),
            Expr::Return(None, _) => ReturnFlow::from_exit(Projection::Unsupported {
                reason: "bare return does not produce a borrow value".to_string(),
                span: stmt.span,
            }),
            // `if` 无论作为语句还是尾值都走同一个分支汇合器；尾值位置才把
            // 分支块最后的裸表达式解释为结果。
            Expr::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => analyze_if(
                condition,
                then_branch,
                else_if_branches,
                else_branch.as_deref(),
                params,
                is_tail,
                summaries,
            ),
            other if is_tail => analyze_value_expr(other, params, summaries),
            // 非尾表达式不提供函数返回值，但求值条件/实参里仍可能提前返回。
            other => condition_expr_flow(other, params, summaries),
        },
        StmtKind::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => analyze_if(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            params,
            is_tail,
            summaries,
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
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    if let Expr::If {
        condition,
        then_branch,
        else_if_branches,
        else_branch,
        ..
    } = expr
    {
        return analyze_if(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            params,
            true,
            summaries,
        );
    }
    if let Expr::Match {
        expr: scrutinee,
        arms,
        ..
    } = expr
    {
        return analyze_match(scrutinee, arms, params, true, summaries);
    }
    projection_of_return_expr(expr, params, summaries)
}

fn analyze_if(
    condition: &Expr,
    then_branch: &Block,
    else_if_branches: &[(Box<Expr>, Box<Block>)],
    else_branch: Option<&Block>,
    params: &[Param],
    tail_value: bool,
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    // 每个实际求值的条件（外层与各 else-if）都可能提前返回或绕过 Bool 值；
    // 它们的出口与所有可执行分支结果同属函数可能返回来源。静态 Bool 为真/假的
    // 条件只让可执行分支贡献来源，死分支（含其局部逃逸/未知表达式）不参与摘要。
    let condition_flow = condition_expr_flow(condition, params, summaries);
    let mut conditions_may_continue = condition_flow.may_continue;
    let mut exits = condition_flow.exits;
    let mut unknown = condition_flow.unknown;
    let mut branches_may_continue = false;
    let mut branch_chain_selected = false;
    let outer_static = static_bool(condition);
    if outer_static != Some(false) {
        let then_flow = analyze_statements(&then_branch.stmts, params, tail_value, summaries);
        branches_may_continue |= then_flow.may_continue;
        union_flow(&mut exits, &mut unknown, then_flow);
        if outer_static == Some(true) {
            branch_chain_selected = true;
        }
    }
    if !branch_chain_selected {
        for (elif_condition, branch) in else_if_branches {
            match static_bool(elif_condition) {
                Some(false) => continue,
                Some(true) => {
                    let elif_flow = condition_expr_flow(elif_condition, params, summaries);
                    conditions_may_continue &= elif_flow.may_continue;
                    union_flow(&mut exits, &mut unknown, elif_flow);
                    let branch_flow =
                        analyze_statements(&branch.stmts, params, tail_value, summaries);
                    branches_may_continue |= branch_flow.may_continue;
                    union_flow(&mut exits, &mut unknown, branch_flow);
                    branch_chain_selected = true;
                    break;
                }
                None => {
                    let elif_flow = condition_expr_flow(elif_condition, params, summaries);
                    conditions_may_continue &= elif_flow.may_continue;
                    union_flow(&mut exits, &mut unknown, elif_flow);
                    let branch_flow =
                        analyze_statements(&branch.stmts, params, tail_value, summaries);
                    branches_may_continue |= branch_flow.may_continue;
                    union_flow(&mut exits, &mut unknown, branch_flow);
                }
            }
        }
    }
    if !branch_chain_selected {
        match else_branch {
            Some(branch) => {
                let else_flow = analyze_statements(&branch.stmts, params, tail_value, summaries);
                branches_may_continue |= else_flow.may_continue;
                union_flow(&mut exits, &mut unknown, else_flow);
            }
            None => branches_may_continue = true,
        }
    }
    ReturnFlow {
        exits,
        may_continue: conditions_may_continue && branches_may_continue,
        unknown,
    }
}
/// 仅识别由 Bool 字面量、`!`、静态短路 `and`/`or` 构成的纯静态布尔值；
/// 其他表达式一律未知，避免把运行期条件误当常量。
fn static_bool(expr: &Expr) -> Option<bool> {
    match expr {
        Expr::Lit(crate::ast::Literal::Bool(value), _) => Some(*value),
        Expr::UnOp {
            op: crate::ast::UnOp::Not,
            expr: inner,
            ..
        } => static_bool(inner).map(|value| !value),
        Expr::BinOp {
            op: crate::ast::BinOp::And,
            left,
            right,
            ..
        } => match static_bool(left) {
            Some(false) => Some(false),
            Some(true) => static_bool(right),
            None => None,
        },
        Expr::BinOp {
            op: crate::ast::BinOp::Or,
            left,
            right,
            ..
        } => match static_bool(left) {
            Some(true) => Some(true),
            Some(false) => static_bool(right),
            None => None,
        },
        _ => None,
    }
}

/// 逻辑运算只在语义保证右侧求值时才并入 RHS 的提前退出：`false and RHS`、
/// `true or RHS` 跳过死 RHS；非静态 LHS 仍可能落入 RHS，必须保守求值并并入。
fn condition_logical_flow(
    left: &Expr,
    right: &Expr,
    is_or: bool,
    params: &[Param],
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    let left_flow = condition_expr_flow(left, params, summaries);
    let rhs_is_dead = if is_or {
        static_bool(left) == Some(true)
    } else {
        static_bool(left) == Some(false)
    };
    if rhs_is_dead || !left_flow.may_continue {
        return left_flow;
    }
    let right_flow = condition_expr_flow(right, params, summaries);
    sequence_flows([left_flow, right_flow])
}

fn pattern_binds_value(pattern: &Pattern) -> bool {
    match pattern {
        Pattern::Identifier(_) => true,
        Pattern::Guard { pattern: inner, .. } => pattern_binds_value(inner),
        Pattern::Tuple(patterns) => patterns.iter().any(pattern_binds_value),
        Pattern::Struct { fields, .. } => fields
            .iter()
            .any(|(_, _, field_pattern)| pattern_binds_value(field_pattern)),
        Pattern::Union {
            pattern: Some(inner),
            ..
        } => pattern_binds_value(inner),
        Pattern::Or(alternatives) => alternatives.iter().any(pattern_binds_value),
        Pattern::Union { pattern: None, .. }
        | Pattern::Wildcard
        | Pattern::Literal(_)
        | Pattern::Range { .. } => false,
    }
}

fn collect_pattern_guard_conditions<'a>(
    pattern: &'a Pattern,
    out: &mut Vec<&'a Expr>,
) {
    match pattern {
        Pattern::Guard {
            pattern: inner,
            condition,
        } => {
            out.push(condition);
            collect_pattern_guard_conditions(inner, out);
        }
        Pattern::Tuple(patterns) | Pattern::Or(patterns) => {
            for item in patterns {
                collect_pattern_guard_conditions(item, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, _, field_pattern) in fields {
                collect_pattern_guard_conditions(field_pattern, out);
            }
        }
        Pattern::Union {
            pattern: Some(inner),
            ..
        } => collect_pattern_guard_conditions(inner, out),
        Pattern::Wildcard
        | Pattern::Identifier(_)
        | Pattern::Literal(_)
        | Pattern::Union { pattern: None, .. }
        | Pattern::Range { .. } => {}
    }
}

/// Guard 总是跟在完整模式后；只把最外层连续 Guard 下的 Wildcard 当作必然
/// 匹配所有剩余值，用于静态 true / 恒提前返回时停止后续 arm，复杂模式保守不截断。
fn pattern_is_wildcard_under_guards(pattern: &Pattern) -> bool {
    match pattern {
        Pattern::Guard { pattern: inner, .. } => pattern_is_wildcard_under_guards(inner),
        Pattern::Wildcard => true,
        _ => false,
    }
}

/// 已知 scrutinee 为 Bool 时判断模式是否必然匹配/必然不匹配；复杂模式交回保守
/// 路径（None），门控/非 Bool 字面量绝不参与静态裁剪。
fn pattern_matches_static_bool(
    pattern: &Pattern,
    value: bool,
) -> Option<bool> {
    match pattern {
        Pattern::Wildcard => Some(true),
        Pattern::Literal(crate::ast::Literal::Bool(pattern_value)) => Some(*pattern_value == value),
        Pattern::Guard { pattern: inner, .. } => pattern_matches_static_bool(inner, value),
        Pattern::Or(alternatives) => {
            let mut saw_unknown = false;
            for alternative in alternatives {
                match pattern_matches_static_bool(alternative, value) {
                    Some(true) => return Some(true),
                    Some(false) => {}
                    None => saw_unknown = true,
                }
            }
            if saw_unknown {
                None
            } else {
                Some(false)
            }
        }
        _ => None,
    }
}

/// 按 arm 顺序合并返回值；guard 静态 false 是死臂（不分析它的条件/body），
/// guard 求值必然提前退出时 body 不可达；必然匹配的 wildcard 在无失败 guard
/// 或恒退出 guard 后截断后续臂。动态 guard 仍保守并入 body 与后续臂。
fn analyze_match(
    scrutinee: &Expr,
    arms: &[MatchArm],
    params: &[Param],
    tail_value: bool,
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    let scrutinee_flow = condition_expr_flow(scrutinee, params, summaries);
    let mut conditions_may_continue = scrutinee_flow.may_continue;
    let mut exits = scrutinee_flow.exits;
    let mut unknown = scrutinee_flow.unknown;
    let mut arms_may_continue = false;
    let static_scrutinee = static_bool(scrutinee);
    if arms.is_empty() && unknown.is_none() {
        unknown = Some((
            "match has no arms to yield a return value".to_string(),
            scrutinee.span(),
        ));
    }
    for arm in arms {
        if pattern_binds_value(&arm.pattern) {
            if unknown.is_none() {
                unknown = Some((
                    "match arm pattern bindings are not modeled for return provenance".to_string(),
                    arm.span,
                ));
            }
            arms_may_continue = true;
            continue;
        }
        let definite_match =
            static_scrutinee.and_then(|value| pattern_matches_static_bool(&arm.pattern, value));
        if definite_match == Some(false) {
            // 静态 scrutinee 证明该 arm 模式永不能匹配：guard/body 都不执行。
            continue;
        }
        let mut guard_conditions = Vec::new();
        collect_pattern_guard_conditions(&arm.pattern, &mut guard_conditions);
        let mut dead_guard = false;
        let mut guard_always_exits = false;
        let mut all_guards_static_true = true;
        for condition in guard_conditions {
            match static_bool(condition) {
                Some(false) => {
                    dead_guard = true;
                }
                Some(true) => {}
                None => {
                    all_guards_static_true = false;
                    let flow = condition_expr_flow(condition, params, summaries);
                    if !flow.may_continue {
                        guard_always_exits = true;
                    }
                    union_flow(&mut exits, &mut unknown, flow);
                }
            }
        }
        if dead_guard {
            // 该 arm 的守卫永不成立；它的 body 与条件流都不构成返回来源。
            continue;
        }
        let covers_all_remaining = definite_match == Some(true)
            || (static_scrutinee.is_none() && pattern_is_wildcard_under_guards(&arm.pattern));
        if guard_always_exits {
            // 进入该 arm 的 guard 时必然已从外层函数返回；body 不可达。
            // 只有覆盖全部剩余值的 wildcard 且此前没有能正常完成的 arm，才让
            // 整个 match 无法正常完成；可反驳模式的 guard 未执行（pattern 不
            // 匹配）或此前 arm 已可能完成，都仍须保留 match 后的继续路径。
            if covers_all_remaining {
                if !arms_may_continue {
                    conditions_may_continue = false;
                }
                break;
            }
            continue;
        }
        let arm_flow = analyze_statements(&arm.body.stmts, params, tail_value, summaries);
        arms_may_continue |= arm_flow.may_continue;
        union_flow(&mut exits, &mut unknown, arm_flow);
        if covers_all_remaining && all_guards_static_true {
            // 无守卫或守卫恒真的 wildcard 捕获所有剩余值，顺序靠后的 arm 均不可达。
            break;
        }
    }
    ReturnFlow {
        exits,
        may_continue: conditions_may_continue && arms_may_continue,
        unknown,
    }
}
/// 合并不相交路径（条件分支/提前退出）的出口集合；任一未知都保留。
fn union_flow(
    exits: &mut Vec<Projection>,
    unknown: &mut Option<(String, Span)>,
    flow: ReturnFlow,
) {
    exits.extend(flow.exits);
    if unknown.is_none() {
        *unknown = flow.unknown;
    }
}

/// 对一个条件/实参表达式求值，只收集可能提前退出外层函数的路径；普通值完成
/// 返回 `may_continue = true`。未建模的循环/匹配等控制结构保守置 unknown。
fn condition_expr_flow(
    expr: &Expr,
    params: &[Param],
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    match expr {
        Expr::Lit(..) | Expr::Var(..) | Expr::Lambda { .. } => ReturnFlow::completes_normally(),
        Expr::Return(Some(inner), _) => analyze_value_expr(inner, params, summaries),
        Expr::Return(None, _) => ReturnFlow::from_exit(Projection::Unsupported {
            reason: "bare return in evaluated expression has no borrow origin".to_string(),
            span: expr.span(),
        }),
        Expr::BinOp {
            op: crate::ast::BinOp::And,
            left,
            right,
            ..
        } => condition_logical_flow(left, right, false, params, summaries),
        Expr::BinOp {
            op: crate::ast::BinOp::Or,
            left,
            right,
            ..
        } => condition_logical_flow(left, right, true, params, summaries),
        Expr::BinOp { left, right, .. } => {
            sequence_flows([condition_expr_flow(left, params, summaries), condition_expr_flow(right, params, summaries)])
        }
        Expr::In { elem, container, .. } => sequence_flows([
            condition_expr_flow(elem, params, summaries),
            condition_expr_flow(container, params, summaries),
        ]),
        Expr::UnOp { expr: inner, .. }
        | Expr::Cast { expr: inner, .. }
        | Expr::FieldAccess { expr: inner, .. }
        | Expr::Ref { expr: inner, .. }
        | Expr::Borrow { expr: inner, .. } => condition_expr_flow(inner, params, summaries),
        Expr::Index { expr: base, index, .. } => sequence_flows([
            condition_expr_flow(base, params, summaries),
            condition_expr_flow(index, params, summaries),
        ]),
        Expr::Call {
            func,
            args,
            named_args,
            ..
        } => {
            let mut flows = vec![condition_expr_flow(func, params, summaries)];
            flows.extend(args.iter().map(|arg| condition_expr_flow(arg, params, summaries)));
            flows.extend(
                named_args
                    .iter()
                    .map(|(_, arg)| condition_expr_flow(arg, params, summaries)),
            );
            sequence_flows(flows)
        }
        Expr::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => analyze_if(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            params,
            false,
            summaries,
        ),
        Expr::Block(block) => analyze_statements(&block.stmts, params, false, summaries),
        Expr::Tuple(elements, _) | Expr::List(elements, _) => {
            sequence_flows(elements.iter().map(|element| condition_expr_flow(element, params, summaries)))
        }
        Expr::Dict(entries, _) => {
            let mut flows = Vec::new();
            for (key, value) in entries {
                flows.push(condition_expr_flow(key, params, summaries));
                flows.push(condition_expr_flow(value, params, summaries));
            }
            sequence_flows(flows)
        }
        Expr::FString { segments, .. } => {
            let flows = segments.iter().filter_map(|segment| match segment {
                crate::ast::FStringSegment::Interpolation { expr, .. } => {
                    Some(condition_expr_flow(expr, params, summaries))
                }
                crate::ast::FStringSegment::Text(_) => None,
            });
            sequence_flows(flows)
        }
        Expr::Match { expr, arms, .. } => {
            analyze_match(expr, arms, params, false, summaries)
        }
        Expr::While { .. }
        | Expr::For { .. }
        | Expr::SpawnFor { .. }
        | Expr::ListComp { .. }
        | Expr::Try { .. }
        | Expr::Unsafe { .. }
        | Expr::Spawn { .. }
        | Expr::Break(_)
        | Expr::Continue(_)
        | Expr::Error(_) => ReturnFlow::opaque_continue(
            "condition/argument contains control flow whose early exits are not modeled by this slice",
            expr.span(),
        ),
    }
}

/// 顺序求值：前面的子表达式若能提前退出，那些出口并入结果；仅在还能正常完成时
/// 才继续求后面的子表达式。
fn sequence_flows<I>(flows: I) -> ReturnFlow
where
    I: IntoIterator<Item = ReturnFlow>,
{
    let mut out = ReturnFlow::completes_normally();
    for flow in flows {
        if !out.may_continue {
            break;
        }
        out.exits.extend(flow.exits);
        if out.unknown.is_none() {
            out.unknown = flow.unknown;
        }
        out.may_continue = flow.may_continue;
    }
    out
}

fn projection_of_return_expr(
    expr: &Expr,
    params: &[Param],
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    match expr {
        Expr::Borrow {
            mutable: false,
            expr: inner,
            span,
        } => ReturnFlow::from_exit(attach_borrow_span(projection_of_expr(inner, params), *span)),
        Expr::Call {
            func,
            args,
            named_args,
            span,
            ..
        } => returned_call_flow(func, args, named_args, *span, params, summaries),
        Expr::Borrow {
            mutable: true,
            span,
            ..
        } => ReturnFlow::from_exit(Projection::Unsupported {
            reason: "returning &mut borrows is outside this slice".to_string(),
            span: *span,
        }),
        other => ReturnFlow::from_exit(Projection::Unsupported {
            reason: "return value is not a direct &parameter projection".to_string(),
            span: other.span(),
        }),
    }
}

/// 把已知被调摘要的每个可能来源分别映射到调用者形参。一个来源失败即使整条
/// 调用摘要不可用（返回单个 Unsupported），不保留部分已映射来源。多个来源可
/// 映射到相同或不同调用者参数/路径，交上层集合去重。
fn returned_call_flow(
    func: &Expr,
    args: &[Expr],
    named_args: &[(String, Expr)],
    call_span: Span,
    params: &[Param],
    summaries: &HashMap<String, FunctionBorrowSummary>,
) -> ReturnFlow {
    let unsupported = |reason: String, span: Span| {
        ReturnFlow::from_exit(Projection::Unsupported { reason, span })
    };
    let Expr::Var(callee, _) = func else {
        return unsupported(
            "only a direct same-module free-function call can forward a returned borrow"
                .to_string(),
            call_span,
        );
    };
    let Some(summary) = summaries.get(callee) else {
        return unsupported(
            "callee return provenance is unavailable, recursive, or not a known same-module free function"
                .to_string(),
            call_span,
        );
    };
    let FunctionBorrowSummary::SharedParams(origins) = summary else {
        return unsupported(
            "callee return provenance is unproven or returns a local owner".to_string(),
            call_span,
        );
    };
    if origins.is_empty() {
        return unsupported(
            "callee return provenance contains no shared origins".to_string(),
            call_span,
        );
    }
    let mut exits = Vec::new();
    for origin in origins {
        let actual = match select_borrow_actual_argument(args, named_args, origin) {
            Ok(actual) => actual,
            Err(reason) => return unsupported(reason.to_string(), call_span),
        };
        match projection_of_call_argument(actual, params) {
            Projection::Param { index, path } => exits.push(Projection::Param {
                index,
                path: path.append(&origin.path),
            }),
            Projection::Local { owner, .. } => exits.push(Projection::Local {
                owner,
                span: call_span,
            }),
            Projection::Unsupported { reason, .. } => {
                return unsupported(
                    format!("forwarded borrow actual argument: {reason}"),
                    call_span,
                );
            }
        }
    }
    ReturnFlow {
        exits,
        may_continue: false,
        unknown: None,
    }
}
fn projection_of_call_argument(
    expr: &Expr,
    params: &[Param],
) -> Projection {
    let (target, explicit_borrow) = match expr {
        Expr::Borrow {
            mutable: false,
            expr: inner,
            ..
        } => (inner.as_ref(), true),
        Expr::Borrow { mutable: true, .. } => {
            return Projection::Unsupported {
                reason: "forwarding a &mut borrow is outside this slice".to_string(),
                span: expr.span(),
            };
        }
        Expr::Var(..) | Expr::FieldAccess { .. } => (expr, false),
        other => {
            return Projection::Unsupported {
                reason: "actual argument is not a direct binding or field projection".to_string(),
                span: other.span(),
            };
        }
    };
    match projection_of_expr(target, params) {
        Projection::Param { index, path } => Projection::Param { index, path },
        Projection::Local { owner, .. } if explicit_borrow => Projection::Local {
            owner,
            span: expr.span(),
        },
        Projection::Local { .. } => Projection::Unsupported {
            reason:
                "bare local reference argument cannot be resolved to a caller parameter without alias facts"
                    .to_string(),
            span: expr.span(),
        },
        Projection::Unsupported { reason, .. } => Projection::Unsupported {
            reason,
            span: expr.span(),
        },
    }
}

/// 按被调摘要的形参名/序号选择位置或具名实参；同一个形参同时出现两种绑定视为歧义。
pub fn select_borrow_actual_argument<'a>(
    args: &'a [Expr],
    named_args: &'a [(String, Expr)],
    origin: &BorrowOrigin,
) -> Result<&'a Expr, &'static str> {
    let mut named = None;
    for (name, expr) in named_args {
        if name == &origin.param_name {
            if named.is_some() {
                return Err("returned-borrow formal parameter is supplied by name more than once");
            }
            named = Some(expr);
        }
    }
    let positional = args.get(origin.param_index);
    match (positional, named) {
        (Some(_), Some(_)) => {
            Err("returned-borrow formal parameter is supplied both positionally and by name")
        }
        (Some(expr), None) | (None, Some(expr)) => Ok(expr),
        (None, None) => Err("callee borrow origin has no matching actual argument"),
    }
}

fn attach_borrow_span(
    projection: Projection,
    span: Span,
) -> Projection {
    match projection {
        Projection::Param { index, path } => Projection::Param { index, path },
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
