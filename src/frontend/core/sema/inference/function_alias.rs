//! 函数值别名的目标身份解析（泛型函数 bounds 随赋值流动）。
//!
//! 只解析当前作用域已确认的绑定身份：本地 lambda 遮蔽、传参或分支多目标
//! 均返回 `None`，调用点不会凭裸名回退到模块同名泛型约束。

use std::collections::{HashMap, HashSet};

use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::{MonoType, TypeConstraintSolver, TypeVar};

use super::scope::ScopeManager;

/// 解析右值表达式作为函数值时指向的泛型函数目标键。
pub(super) fn resolve_function_target(
    expr: &crate::ast::Expr,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    module_namespaces: Option<&HashMap<String, String>>,
) -> Option<String> {
    use crate::ast::Expr;
    match expr {
        Expr::Var(name, _) => {
            if let Some(info) = scope.get_var_info(name) {
                if let Some(target) = &info.function_target {
                    return Some(target.clone());
                }
            }
            if scope.var_in_local_scopes(name) {
                return None;
            }
            generic_fn_type_bounds
                .contains_key(name)
                .then(|| name.clone())
        }
        Expr::Block(block) => {
            resolve_block_exit_target(block, scope, generic_fn_type_bounds, module_namespaces)
        }
        Expr::If { .. } => {
            resolve_expr_exit_target(expr, scope, generic_fn_type_bounds, module_namespaces)
        }
        Expr::FieldAccess { expr, field, .. } => {
            let Expr::Var(alias, _) = expr.as_ref() else {
                return None;
            };
            if scope.var_in_local_scopes(alias) {
                return None;
            }
            let module_key = module_namespaces?.get(alias)?;
            let qualified = DefPath::item(module_key, field).project();
            generic_fn_type_bounds
                .contains_key(&qualified)
                .then_some(qualified)
        }
        Expr::Call { .. } => {
            resolve_call_result_function_target(expr, scope, generic_fn_type_bounds)
        }
        Expr::Index {
            expr: base, index, ..
        } => resolve_container_element_target(base, index, scope, generic_fn_type_bounds),
        _ => None,
    }
}

fn resolve_container_element_target(
    base: &crate::ast::Expr,
    index: &crate::ast::Expr,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
) -> Option<String> {
    let crate::ast::Expr::Var(name, _) = base else {
        return None;
    };
    let info = scope.get_var_info(name)?;
    if info.element_function_targets.is_empty() {
        return None;
    }
    if let crate::ast::Expr::Lit(crate::ast::Literal::Int(index), _) = index {
        let index = usize::try_from(*index).ok()?;
        return info.element_function_targets.get(index).cloned().flatten();
    }
    info.element_function_targets
        .iter()
        .flatten()
        .find(|target| target_has_task_safe_bound(generic_fn_type_bounds, target))
        .cloned()
        .or_else(|| {
            info.element_function_targets
                .iter()
                .flatten()
                .next()
                .cloned()
        })
}

/// 静态容器字面量各元素作为函数值时的目标快照；非字面量/别名按已有元数据保守透传。
pub(super) fn collect_element_function_targets(
    expr: &crate::ast::Expr,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    module_namespaces: Option<&HashMap<String, String>>,
) -> Vec<Option<String>> {
    match expr {
        crate::ast::Expr::List(elems, _) => elems
            .iter()
            .map(|elem| {
                resolve_function_target(elem, scope, generic_fn_type_bounds, module_namespaces)
            })
            .collect(),
        crate::ast::Expr::Var(name, _) => scope
            .get_var_info(name)
            .map(|info| info.element_function_targets.clone())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// 调用表达式返回值作为函数值时的泛型目标：仅当被调方是绑定且该绑定
/// 声明期/赋值期已证明返回某个泛型函数目标（`get_id = () => id`）。
pub(super) fn resolve_call_result_function_target(
    expr: &crate::ast::Expr,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
) -> Option<String> {
    use crate::ast::Expr;
    let Expr::Call { func, .. } = expr else {
        return None;
    };
    match func.as_ref() {
        Expr::Var(name, _) => resolve_binding_return_target(name, scope, generic_fn_type_bounds),
        Expr::FieldAccess { expr, field, .. } => {
            let Expr::Var(alias, _) = expr.as_ref() else {
                return None;
            };
            scope
                .get_var_info(alias)
                .and_then(|info| info.member_return_function_targets.get(field).cloned())
        }
        _ => None,
    }
}

/// 赋值右值本身作为“返回泛型函数目标”的证明：lambda 单尾表达式/单 return、
/// 同返回目标的 if 分支，或别名链上已经携带的返回目标。
pub(super) fn resolve_return_function_target(
    expr: &crate::ast::Expr,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    module_namespaces: Option<&HashMap<String, String>>,
) -> Option<String> {
    use crate::ast::Expr;
    match expr {
        Expr::Lambda { body, .. } => {
            resolve_block_exit_target(body, scope, generic_fn_type_bounds, module_namespaces)
        }
        Expr::Block(block) => {
            resolve_block_exit_target(block, scope, generic_fn_type_bounds, module_namespaces)
        }
        Expr::Var(name, _) => resolve_binding_return_target(name, scope, generic_fn_type_bounds),
        Expr::FieldAccess { expr, field, .. } => {
            let Expr::Var(alias, _) = expr.as_ref() else {
                return None;
            };
            scope
                .get_var_info(alias)
                .and_then(|info| info.member_return_function_targets.get(field).cloned())
        }
        Expr::If { .. } => {
            resolve_expr_exit_target(expr, scope, generic_fn_type_bounds, module_namespaces)
        }
        _ => None,
    }
}

/// 可变依赖可能在上游重赋值：调用时合并缓存目标与依赖当前目标，
/// 任一候选带 TaskSafe 约束都优先保守传播，不让动态 wrapper 退化成 None。
fn resolve_binding_return_target(
    name: &str,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
) -> Option<String> {
    let mut candidates = Vec::new();
    let mut visited = HashSet::new();
    collect_binding_target_candidates(name, scope, &mut visited, &mut candidates);
    candidates
        .iter()
        .find(|target| target_has_task_safe_bound(generic_fn_type_bounds, target))
        .cloned()
        .or_else(|| candidates.into_iter().next())
}

fn collect_binding_target_candidates(
    name: &str,
    scope: &ScopeManager,
    visited: &mut HashSet<String>,
    candidates: &mut Vec<String>,
) {
    if !visited.insert(name.to_string()) {
        return;
    }
    let Some(info) = scope.get_var_info(name) else {
        return;
    };
    if let Some(target) = &info.return_function_target {
        candidates.push(target.clone());
    }
    for dependency in &info.return_target_dependencies {
        if let Some(dep_info) = scope.get_var_info(dependency) {
            if let Some(target) = &dep_info.function_target {
                candidates.push(target.clone());
            }
        }
        collect_binding_target_candidates(dependency, scope, visited, candidates);
    }
}

/// 控制流出口分析结果：`returns` 是可达的提前返回目标（`None` = 无法证明目标的
/// 返回）；`fallthrough=true` 时表达式还可正常完成，`value` 为其结果目标。
struct ReturnTargetFlow {
    returns: Vec<Option<String>>,
    fallthrough: bool,
    value: Option<String>,
    /// `fallthrough` 时除 `value` 之外的其他可能正常出口目标（分支混合时保留全部）。
    alternative_values: Vec<Option<String>>,
}

impl ReturnTargetFlow {
    fn normal(value: Option<String>) -> Self {
        Self {
            returns: Vec::new(),
            fallthrough: true,
            value,
            alternative_values: Vec::new(),
        }
    }
}

/// 静态/类型检查共用的表达式目标解析面：控制流分析只看出口集合，值叶子由调用方解释。
pub(crate) trait ReturnTargetResolver {
    fn resolve_value_target(
        &self,
        expr: &crate::ast::Expr,
    ) -> Option<String>;
    fn has_task_safe_bound(
        &self,
        target: &str,
    ) -> bool;
}

struct ScopedReturnTargetResolver<'a> {
    scope: &'a ScopeManager,
    bounds: &'a HashMap<String, Vec<Vec<MonoType>>>,
    namespaces: Option<&'a HashMap<String, String>>,
}

impl ReturnTargetResolver for ScopedReturnTargetResolver<'_> {
    fn resolve_value_target(
        &self,
        expr: &crate::ast::Expr,
    ) -> Option<String> {
        resolve_function_target(expr, self.scope, self.bounds, self.namespaces)
    }
    fn has_task_safe_bound(
        &self,
        target: &str,
    ) -> bool {
        target_has_task_safe_bound(self.bounds, target)
    }
}

pub(crate) fn target_has_task_safe_bound(
    bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    target: &str,
) -> bool {
    bounds.get(target).is_some_and(|param_bounds| {
        param_bounds.iter().any(|bounds| {
            bounds
                .iter()
                .any(crate::frontend::core::sema::task_safe::is_task_safe_bound)
        })
    })
}

/// lambda 返回目标依赖的可变/作用域绑定：调用点据此重查其当前目标，避免缓存过期。
pub(super) fn collect_return_target_dependencies(
    expr: &crate::ast::Expr,
    scope: &ScopeManager,
) -> Vec<String> {
    use crate::ast::Expr;
    let mut reads = HashSet::new();
    match expr {
        Expr::Lambda { params, body, .. } => {
            let blocked: HashSet<&str> = params.iter().map(|param| param.name.as_str()).collect();
            collect_read_block(body, &mut reads);
            reads.retain(|name| !blocked.contains(name.as_str()));
        }
        Expr::Var(name, _) => {
            let mut deps = vec![name.clone()];
            if let Some(info) = scope.get_var_info(name) {
                deps.extend(info.return_target_dependencies.iter().cloned());
            }
            deps.sort();
            deps.dedup();
            return deps;
        }
        _ => {}
    }
    let mut deps: Vec<String> = reads
        .iter()
        .filter(|name| scope.get_var_info(name).is_some())
        .cloned()
        .collect();
    deps.sort();
    deps.dedup();
    deps
}

fn collect_read_block(
    block: &crate::ast::Block,
    reads: &mut HashSet<String>,
) {
    for stmt in &block.stmts {
        collect_read_stmt(stmt, reads);
    }
}

fn collect_read_stmt(
    stmt: &crate::ast::Stmt,
    reads: &mut HashSet<String>,
) {
    use crate::ast::StmtKind;
    match &stmt.kind {
        StmtKind::Expr(expr) => collect_read_expr(expr, reads),
        StmtKind::Assign {
            value: Some(expr), ..
        } => collect_read_expr(expr, reads),
        StmtKind::Assign { value: None, .. } => {}
        StmtKind::Return(Some(expr)) => collect_read_expr(expr, reads),
        StmtKind::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => {
            collect_read_expr(condition, reads);
            collect_read_block(then_branch, reads);
            for (cond, branch) in else_if_branches {
                collect_read_expr(cond, reads);
                collect_read_block(branch, reads);
            }
            if let Some(branch) = else_branch {
                collect_read_block(branch, reads);
            }
        }
        StmtKind::For { iterable, body, .. } => {
            collect_read_expr(iterable, reads);
            collect_read_block(body, reads);
        }
        StmtKind::DestructureAssign { rhs, .. } => collect_read_expr(rhs, reads),
        _ => {}
    }
}

fn collect_read_expr(
    expr: &crate::ast::Expr,
    reads: &mut HashSet<String>,
) {
    use crate::ast::{Expr, FStringSegment};
    match expr {
        Expr::Var(name, _) => {
            reads.insert(name.clone());
        }
        Expr::Block(block) => {
            collect_read_block(block, reads);
        }
        Expr::Unsafe { body, .. } => {
            collect_read_block(body, reads);
        }
        Expr::Lambda { body, .. } | Expr::Spawn { body, .. } => {
            collect_read_block(body, reads);
        }
        Expr::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => {
            collect_read_expr(condition, reads);
            collect_read_block(then_branch, reads);
            for (cond, branch) in else_if_branches {
                collect_read_expr(cond, reads);
                collect_read_block(branch, reads);
            }
            if let Some(branch) = else_branch {
                collect_read_block(branch, reads);
            }
        }
        Expr::Match { expr, arms, .. } => {
            collect_read_expr(expr, reads);
            for arm in arms {
                collect_read_block(&arm.body, reads);
            }
        }
        Expr::While {
            condition, body, ..
        } => {
            collect_read_expr(condition, reads);
            collect_read_block(body, reads);
        }
        Expr::For { iterable, body, .. } | Expr::SpawnFor { iterable, body, .. } => {
            collect_read_expr(iterable, reads);
            collect_read_block(body, reads);
        }
        Expr::Return(Some(inner), _) => collect_read_expr(inner, reads),
        Expr::BinOp { left, right, .. } => {
            collect_read_expr(left, reads);
            collect_read_expr(right, reads);
        }
        Expr::UnOp { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::Try { expr, .. }
        | Expr::Ref { expr, .. }
        | Expr::Borrow { expr, .. }
        | Expr::FieldAccess { expr, .. } => collect_read_expr(expr, reads),
        Expr::In {
            elem, container, ..
        } => {
            collect_read_expr(elem, reads);
            collect_read_expr(container, reads);
        }
        Expr::Index { expr, index, .. } => {
            collect_read_expr(expr, reads);
            collect_read_expr(index, reads);
        }
        Expr::Call {
            func,
            args,
            named_args,
            ..
        } => {
            collect_read_expr(func, reads);
            for arg in args {
                collect_read_expr(arg, reads);
            }
            for (_, arg) in named_args {
                collect_read_expr(arg, reads);
            }
        }
        Expr::Tuple(elems, _) | Expr::List(elems, _) => {
            for elem in elems {
                collect_read_expr(elem, reads);
            }
        }
        Expr::Dict(pairs, _) => {
            for (key, value) in pairs {
                collect_read_expr(key, reads);
                collect_read_expr(value, reads);
            }
        }
        Expr::ListComp {
            element,
            generators,
            ..
        } => {
            collect_read_expr(element, reads);
            for generator in generators {
                collect_read_expr(&generator.iterable, reads);
                if let Some(condition) = &generator.condition {
                    collect_read_expr(condition, reads);
                }
            }
        }
        Expr::FString { segments, .. } => {
            for segment in segments {
                if let FStringSegment::Interpolation { expr, .. } = segment {
                    collect_read_expr(expr, reads);
                }
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
struct ReturnTargetCtx<'a> {
    resolver: &'a dyn ReturnTargetResolver,
}

pub(crate) fn resolve_block_exit_target_with_resolver(
    block: &crate::ast::Block,
    resolver: &dyn ReturnTargetResolver,
    conservative_mixed: bool,
) -> Option<String> {
    let ctx = ReturnTargetCtx { resolver };
    let flow = analyze_return_block(block, ctx);
    common_exit_evidence(&flow, resolver, conservative_mixed).map(|evidence| evidence.target)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReturnTargetEvidence {
    pub target: String,
    pub conservative: bool,
}

pub(crate) fn resolve_block_exit_evidence_with_resolver(
    block: &crate::ast::Block,
    resolver: &dyn ReturnTargetResolver,
    conservative_mixed: bool,
) -> Option<ReturnTargetEvidence> {
    let ctx = ReturnTargetCtx { resolver };
    let flow = analyze_return_block(block, ctx);
    common_exit_evidence(&flow, resolver, conservative_mixed)
}

fn resolve_block_exit_target(
    block: &crate::ast::Block,
    scope: &ScopeManager,
    bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    namespaces: Option<&HashMap<String, String>>,
) -> Option<String> {
    let resolver = ScopedReturnTargetResolver {
        scope,
        bounds,
        namespaces,
    };
    resolve_block_exit_target_with_resolver(block, &resolver, true)
}

fn resolve_expr_exit_target(
    expr: &crate::ast::Expr,
    scope: &ScopeManager,
    bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    namespaces: Option<&HashMap<String, String>>,
) -> Option<String> {
    let resolver = ScopedReturnTargetResolver {
        scope,
        bounds,
        namespaces,
    };
    let ctx = ReturnTargetCtx {
        resolver: &resolver,
    };
    common_exit_evidence(&analyze_return_expr(expr, ctx), &resolver, true)
        .map(|evidence| evidence.target)
}

fn common_exit_evidence(
    flow: &ReturnTargetFlow,
    resolver: &dyn ReturnTargetResolver,
    conservative_mixed: bool,
) -> Option<ReturnTargetEvidence> {
    let mut exits = flow.returns.clone();
    if flow.fallthrough {
        exits.push(flow.value.clone());
        exits.extend(flow.alternative_values.iter().cloned());
    }
    let first = exits.first()?.clone();
    if exits.iter().all(|target| target == &first) {
        return first.map(|target| ReturnTargetEvidence {
            target,
            conservative: false,
        });
    }
    if !conservative_mixed {
        return None;
    }
    // 混合可能出口不能静默丢弃已证约束：任一可能出口带 TaskSafe 约束时，
    // 保守传播该目标令调用点必须接受约束校验（不声称动态路径已知安全）。
    exits.iter().flatten().find_map(|target| {
        resolver
            .has_task_safe_bound(target)
            .then(|| ReturnTargetEvidence {
                target: target.clone(),
                conservative: true,
            })
    })
}

fn analyze_return_block(
    block: &crate::ast::Block,
    ctx: ReturnTargetCtx<'_>,
) -> ReturnTargetFlow {
    let mut flow = ReturnTargetFlow::normal(None);
    for stmt in &block.stmts {
        if !flow.fallthrough {
            break;
        }
        let mut next = analyze_return_stmt(stmt, ctx);
        flow.returns.append(&mut next.returns);
        flow.fallthrough = next.fallthrough;
        flow.value = next.value;
        flow.alternative_values = next.alternative_values;
    }
    flow
}

fn analyze_return_stmt(
    stmt: &crate::ast::Stmt,
    ctx: ReturnTargetCtx<'_>,
) -> ReturnTargetFlow {
    use crate::ast::StmtKind;
    match &stmt.kind {
        StmtKind::Expr(expr) => analyze_return_expr(expr, ctx),
        StmtKind::Return(Some(expr)) => analyze_return_value_expr(expr, ctx),
        StmtKind::Return(None) => ReturnTargetFlow {
            returns: vec![None],
            fallthrough: false,
            value: None,
            alternative_values: Vec::new(),
        },
        StmtKind::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => analyze_return_if(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            ctx,
        ),
        StmtKind::Assign {
            value: Some(expr), ..
        } => {
            let mut flow = analyze_return_expr(expr, ctx);
            flow.value = None;
            flow.alternative_values.clear();
            flow
        }
        StmtKind::For { iterable, body, .. } => {
            let mut flow = ReturnTargetFlow::normal(None);
            let mut iter = analyze_return_expr(iterable, ctx);
            flow.returns.append(&mut iter.returns);
            let mut body_flow = analyze_return_block(body, ctx);
            flow.returns.append(&mut body_flow.returns);
            flow
        }
        StmtKind::DestructureAssign { rhs, .. } => {
            let mut flow = analyze_return_expr(rhs, ctx);
            flow.value = None;
            flow.alternative_values.clear();
            flow
        }
        _ => ReturnTargetFlow {
            returns: vec![None],
            fallthrough: true,
            value: None,
            alternative_values: Vec::new(),
        },
    }
}

fn analyze_return_value_expr(
    expr: &crate::ast::Expr,
    ctx: ReturnTargetCtx<'_>,
) -> ReturnTargetFlow {
    let mut flow = analyze_return_expr(expr, ctx);
    if flow.fallthrough {
        flow.returns.push(flow.value.clone());
        flow.returns.append(&mut flow.alternative_values);
        flow.fallthrough = false;
        flow.value = None;
        return flow;
    }
    if !flow.returns.is_empty() {
        flow.value = None;
        flow.alternative_values.clear();
        return flow;
    }
    // Inner expression definitely terminates without a function-return exit (e.g. break):
    // the outer return is unreachable, so add no exit.
    flow
}

fn analyze_return_if(
    condition: &crate::ast::Expr,
    then_branch: &crate::ast::Block,
    else_if_branches: &[(Box<crate::ast::Expr>, Box<crate::ast::Block>)],
    else_branch: Option<&crate::ast::Block>,
    ctx: ReturnTargetCtx<'_>,
) -> ReturnTargetFlow {
    let mut cond = analyze_return_expr(condition, ctx);
    let mut returns = std::mem::take(&mut cond.returns);
    if !cond.fallthrough {
        return ReturnTargetFlow {
            returns,
            fallthrough: false,
            value: None,
            alternative_values: Vec::new(),
        };
    }
    let mut normal_values: Vec<Option<String>> = Vec::new();
    let mut then_flow = analyze_return_block(then_branch, ctx);
    returns.append(&mut then_flow.returns);
    if then_flow.fallthrough {
        normal_values.push(then_flow.value);
        normal_values.extend(then_flow.alternative_values);
    }
    let mut else_reachable = true;
    for (cond_expr, branch) in else_if_branches {
        let mut cf = analyze_return_expr(cond_expr, ctx);
        returns.append(&mut cf.returns);
        if !cf.fallthrough {
            else_reachable = false;
            break;
        }
        let mut branch_flow = analyze_return_block(branch, ctx);
        returns.append(&mut branch_flow.returns);
        if branch_flow.fallthrough {
            normal_values.push(branch_flow.value);
            normal_values.extend(branch_flow.alternative_values);
        }
    }
    if else_reachable {
        if let Some(else_block) = else_branch {
            let mut ef = analyze_return_block(else_block, ctx);
            returns.append(&mut ef.returns);
            if ef.fallthrough {
                normal_values.push(ef.value);
                normal_values.extend(ef.alternative_values);
            }
        } else {
            normal_values.push(None);
        }
    }
    let fallthrough = !normal_values.is_empty();
    let (value, alternative_values) = match normal_values.split_first() {
        Some((first, rest)) => (first.clone(), rest.to_vec()),
        None => (None, Vec::new()),
    };
    ReturnTargetFlow {
        returns,
        fallthrough,
        value,
        alternative_values,
    }
}

fn analyze_return_expr(
    expr: &crate::ast::Expr,
    ctx: ReturnTargetCtx<'_>,
) -> ReturnTargetFlow {
    use crate::ast::Expr;
    match expr {
        Expr::Block(block) => analyze_return_block(block, ctx),
        Expr::Unsafe { body, .. } => analyze_return_block(body, ctx),
        Expr::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => analyze_return_if(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
            ctx,
        ),
        Expr::Return(Some(inner), _) => analyze_return_value_expr(inner, ctx),
        Expr::Return(None, _) => ReturnTargetFlow {
            returns: vec![None],
            fallthrough: false,
            value: None,
            alternative_values: Vec::new(),
        },
        Expr::Lit(..) | Expr::Var(..) => {
            ReturnTargetFlow::normal(ctx.resolver.resolve_value_target(expr))
        }
        Expr::FieldAccess { expr: base, .. } => {
            let mut returns = Vec::new();
            collect_return_exprs(base, ctx, &mut returns);
            ReturnTargetFlow {
                returns,
                fallthrough: true,
                value: ctx.resolver.resolve_value_target(expr),
                alternative_values: Vec::new(),
            }
        }
        Expr::Lambda { .. } | Expr::Spawn { .. } => ReturnTargetFlow::normal(None),
        Expr::Call {
            func,
            args,
            named_args,
            ..
        } => {
            let mut returns = Vec::new();
            collect_return_exprs(func, ctx, &mut returns);
            for arg in args {
                collect_return_exprs(arg, ctx, &mut returns);
            }
            for (_, arg) in named_args {
                collect_return_exprs(arg, ctx, &mut returns);
            }
            ReturnTargetFlow {
                returns,
                fallthrough: true,
                value: ctx.resolver.resolve_value_target(expr),
                alternative_values: Vec::new(),
            }
        }
        Expr::BinOp { left, right, .. } => {
            let mut returns = Vec::new();
            collect_return_exprs(left, ctx, &mut returns);
            collect_return_exprs(right, ctx, &mut returns);
            ReturnTargetFlow {
                returns,
                fallthrough: true,
                value: None,
                alternative_values: Vec::new(),
            }
        }
        Expr::In {
            elem, container, ..
        }
        | Expr::Index {
            expr: elem,
            index: container,
            ..
        } => {
            let mut returns = Vec::new();
            collect_return_exprs(elem, ctx, &mut returns);
            collect_return_exprs(container, ctx, &mut returns);
            ReturnTargetFlow {
                returns,
                fallthrough: true,
                value: None,
                alternative_values: Vec::new(),
            }
        }
        Expr::UnOp { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::Try { expr, .. }
        | Expr::Ref { expr, .. }
        | Expr::Borrow { expr, .. } => {
            let mut returns = Vec::new();
            collect_return_exprs(expr, ctx, &mut returns);
            ReturnTargetFlow {
                returns,
                fallthrough: true,
                value: None,
                alternative_values: Vec::new(),
            }
        }
        Expr::Tuple(elems, _) | Expr::List(elems, _) => {
            let mut returns = Vec::new();
            for elem in elems {
                collect_return_exprs(elem, ctx, &mut returns);
            }
            ReturnTargetFlow {
                returns,
                fallthrough: true,
                value: None,
                alternative_values: Vec::new(),
            }
        }
        Expr::Dict(pairs, _) => {
            let mut returns = Vec::new();
            for (key, value) in pairs {
                collect_return_exprs(key, ctx, &mut returns);
                collect_return_exprs(value, ctx, &mut returns);
            }
            ReturnTargetFlow {
                returns,
                fallthrough: true,
                value: None,
                alternative_values: Vec::new(),
            }
        }
        Expr::Match { .. }
        | Expr::While { .. }
        | Expr::For { .. }
        | Expr::SpawnFor { .. }
        | Expr::ListComp { .. }
        | Expr::FString { .. }
        | Expr::Error(..) => ReturnTargetFlow {
            returns: vec![None],
            fallthrough: true,
            value: None,
            alternative_values: Vec::new(),
        },
        Expr::Break(_) | Expr::Continue(_) => ReturnTargetFlow {
            returns: Vec::new(),
            fallthrough: false,
            value: None,
            alternative_values: Vec::new(),
        },
    }
}

fn collect_return_exprs(
    expr: &crate::ast::Expr,
    ctx: ReturnTargetCtx<'_>,
    returns: &mut Vec<Option<String>>,
) {
    let mut flow = analyze_return_expr(expr, ctx);
    returns.append(&mut flow.returns);
}

/// 块是否必然以 `return` / `break` / `continue` 退出当前路径。
///
/// 仅按显式控制流保守判断；用于分支合流时排除不再落到后续语句的路径。
pub(super) fn block_definitely_terminates(block: &crate::ast::Block) -> bool {
    block.stmts.iter().any(stmt_definitely_terminates)
}

fn stmt_definitely_terminates(stmt: &crate::ast::Stmt) -> bool {
    match &stmt.kind {
        crate::ast::StmtKind::Return(_) => true,
        crate::ast::StmtKind::Expr(expr) => expr_definitely_terminates(expr),
        crate::ast::StmtKind::If {
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => branch_blocks_terminate(then_branch, else_if_branches, else_branch.as_deref()),
        _ => false,
    }
}

fn expr_definitely_terminates(expr: &crate::ast::Expr) -> bool {
    match expr {
        crate::ast::Expr::Return(_, _)
        | crate::ast::Expr::Break(_)
        | crate::ast::Expr::Continue(_) => true,
        crate::ast::Expr::Block(block) => block_definitely_terminates(block),
        crate::ast::Expr::Unsafe { body, .. } => block_definitely_terminates(body),
        crate::ast::Expr::If {
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => branch_blocks_terminate(then_branch, else_if_branches, else_branch.as_deref()),
        crate::ast::Expr::While {
            condition, body, ..
        } => {
            matches!(
                condition.as_ref(),
                crate::ast::Expr::Lit(crate::ast::Literal::Bool(true), _)
            ) && !block_has_break_for_current_loop(body)
        }
        crate::ast::Expr::Match { arms, .. } => {
            !arms.is_empty()
                && arms
                    .iter()
                    .all(|arm| block_definitely_terminates(&arm.body))
        }
        _ => false,
    }
}

fn branch_blocks_terminate(
    then_branch: &crate::ast::Block,
    else_if_branches: &[(Box<crate::ast::Expr>, Box<crate::ast::Block>)],
    else_branch: Option<&crate::ast::Block>,
) -> bool {
    else_branch.is_some_and(block_definitely_terminates)
        && block_definitely_terminates(then_branch)
        && else_if_branches
            .iter()
            .all(|(_, branch)| block_definitely_terminates(branch))
}

/// 当前 while 循环体是否存在可能命中该循环自身的 `break`。
///
/// 嵌套循环的 `break` 归属内层（不向父循环传播），lambda/spawn 也不外泄；
/// 其余可能承载子表达式的形态保守扫描，拿不准时按「可能 break」处理。
fn block_has_break_for_current_loop(block: &crate::ast::Block) -> bool {
    block.stmts.iter().any(stmt_has_break_for_current_loop)
}

fn stmt_has_break_for_current_loop(stmt: &crate::ast::Stmt) -> bool {
    use crate::ast::StmtKind;
    match &stmt.kind {
        StmtKind::Expr(expr) => expr_has_break_for_current_loop(expr),
        StmtKind::Assign { target, value, .. } => {
            expr_has_break_for_current_loop(target)
                || value
                    .as_deref()
                    .is_some_and(expr_has_break_for_current_loop)
        }
        StmtKind::For { iterable, .. } => expr_has_break_for_current_loop(iterable),
        StmtKind::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => {
            expr_has_break_for_current_loop(condition)
                || block_has_break_for_current_loop(then_branch)
                || else_if_branches.iter().any(|(cond, branch)| {
                    expr_has_break_for_current_loop(cond)
                        || block_has_break_for_current_loop(branch)
                })
                || else_branch
                    .as_deref()
                    .is_some_and(block_has_break_for_current_loop)
        }
        StmtKind::Return(Some(expr)) => expr_has_break_for_current_loop(expr),
        StmtKind::Return(None) => false,
        StmtKind::DestructureAssign { rhs, .. } => expr_has_break_for_current_loop(rhs),
        _ => true,
    }
}

fn expr_has_break_for_current_loop(expr: &crate::ast::Expr) -> bool {
    use crate::ast::{Expr, FStringSegment};
    match expr {
        Expr::Break(_) => true,
        Expr::Continue(_) | Expr::Lit(_, _) | Expr::Var(_, _) | Expr::Error(_) => false,
        // 嵌套循环的 break 归属内层；lambda/spawn 体不向外层循环传播。
        Expr::While { .. } => false,
        Expr::For { iterable, .. } | Expr::SpawnFor { iterable, .. } => {
            expr_has_break_for_current_loop(iterable)
        }
        Expr::Lambda { .. } | Expr::Spawn { .. } => false,
        Expr::Block(block) => block_has_break_for_current_loop(block),
        Expr::Unsafe { body, .. } => block_has_break_for_current_loop(body),
        Expr::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => {
            expr_has_break_for_current_loop(condition)
                || block_has_break_for_current_loop(then_branch)
                || else_if_branches.iter().any(|(cond, branch)| {
                    expr_has_break_for_current_loop(cond)
                        || block_has_break_for_current_loop(branch)
                })
                || else_branch
                    .as_deref()
                    .is_some_and(block_has_break_for_current_loop)
        }
        Expr::Match { expr, arms, .. } => {
            expr_has_break_for_current_loop(expr)
                || arms.iter().any(|arm| {
                    pattern_has_break_for_current_loop(&arm.pattern)
                        || block_has_break_for_current_loop(&arm.body)
                })
        }
        Expr::BinOp { left, right, .. }
        | Expr::In {
            elem: left,
            container: right,
            ..
        } => expr_has_break_for_current_loop(left) || expr_has_break_for_current_loop(right),
        Expr::UnOp { expr, .. }
        | Expr::Cast { expr, .. }
        | Expr::Try { expr, .. }
        | Expr::Ref { expr, .. }
        | Expr::Borrow { expr, .. } => expr_has_break_for_current_loop(expr),
        Expr::Call {
            func,
            args,
            named_args,
            ..
        } => {
            expr_has_break_for_current_loop(func)
                || args.iter().any(expr_has_break_for_current_loop)
                || named_args
                    .iter()
                    .any(|(_, arg)| expr_has_break_for_current_loop(arg))
        }
        Expr::Tuple(items, _) | Expr::List(items, _) => {
            items.iter().any(expr_has_break_for_current_loop)
        }
        Expr::Dict(items, _) => items.iter().any(|(key, value)| {
            expr_has_break_for_current_loop(key) || expr_has_break_for_current_loop(value)
        }),
        Expr::Index { expr, index, .. } => {
            expr_has_break_for_current_loop(expr) || expr_has_break_for_current_loop(index)
        }
        Expr::FieldAccess { expr, .. } => expr_has_break_for_current_loop(expr),
        Expr::Return(content, _) => content
            .as_deref()
            .is_some_and(expr_has_break_for_current_loop),
        Expr::FString { segments, .. } => segments.iter().any(|segment| match segment {
            FStringSegment::Text(_) => false,
            FStringSegment::Interpolation { expr, .. } => expr_has_break_for_current_loop(expr),
        }),
        Expr::ListComp { .. } => true,
    }
}

fn pattern_has_break_for_current_loop(pattern: &crate::ast::Pattern) -> bool {
    use crate::ast::Pattern;
    match pattern {
        Pattern::Guard { condition, .. } => expr_has_break_for_current_loop(condition),
        Pattern::Tuple(items) | Pattern::Or(items) => {
            items.iter().any(pattern_has_break_for_current_loop)
        }
        Pattern::Struct { fields, .. } => fields
            .iter()
            .any(|(_, _, nested)| pattern_has_break_for_current_loop(nested)),
        Pattern::Union { pattern, .. } => pattern
            .as_deref()
            .is_some_and(pattern_has_break_for_current_loop),
        _ => false,
    }
}

/// 泛型函数值的 α 等价赋值判据。
///
/// 声明期泛型签名把类型参数变量绑定到声明名 `TypeRef(T)`；直接 `decide`
/// 会拿两侧不同参数名比较而误报 E1002。这里只把「确属各自目标函数声明
/// 类型参数」的原始 TypeVar 换成共同 fresh 变量再统一，其余变量按求解器
/// 现有绑定展开；约束匹配与结构不匹配仍由 unify 拒绝。
pub(super) fn function_values_alpha_equivalent(
    solver: &mut TypeConstraintSolver,
    declared: &MonoType,
    assigned: &MonoType,
    declared_params: &[String],
    assigned_params: &[String],
) -> bool {
    if !matches!(declared, MonoType::Fn { .. }) && !matches!(assigned, MonoType::Fn { .. }) {
        return false;
    }
    let mut substitutions = HashMap::new();
    for (ty, params) in [(declared, declared_params), (assigned, assigned_params)] {
        if params.is_empty() {
            continue;
        }
        let mut indices = std::collections::HashSet::new();
        crate::frontend::core::sema::inference::expressions::ExpressionInferrer::collect_type_var_indices(
            ty,
            &mut indices,
        );
        for index in indices {
            let resolved = solver.resolve_type(&MonoType::TypeVar(TypeVar::new(index)));
            let is_declared_param = matches!(
                &resolved,
                MonoType::TypeRef(name) if params.iter().any(|param| param == name.bare())
            );
            if is_declared_param && !substitutions.contains_key(&index) {
                substitutions.insert(index, solver.new_var());
            }
        }
    }
    if substitutions.is_empty() {
        return false;
    }
    let declared = crate::frontend::core::types::substitute::Substituter::new()
        .substitute_with_map(declared, &substitutions);
    let assigned = crate::frontend::core::types::substitute::Substituter::new()
        .substitute_with_map(assigned, &substitutions);
    solver.unify(&declared, &assigned).is_ok()
}
