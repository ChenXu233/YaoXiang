//! 函数值别名的目标身份解析（泛型函数 bounds 随赋值流动）。
//!
//! 只解析当前作用域已确认的绑定身份：本地 lambda 遮蔽、传参或分支多目标
//! 均返回 `None`，调用点不会凭裸名回退到模块同名泛型约束。

use std::collections::HashMap;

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
            resolve_block_target(block, scope, generic_fn_type_bounds, module_namespaces)
        }
        Expr::If {
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => {
            let mut targets = vec![resolve_block_target(
                then_branch,
                scope,
                generic_fn_type_bounds,
                module_namespaces,
            )?];
            for (_, branch) in else_if_branches {
                targets.push(resolve_block_target(
                    branch,
                    scope,
                    generic_fn_type_bounds,
                    module_namespaces,
                )?);
            }
            targets.push(resolve_block_target(
                else_branch.as_deref()?,
                scope,
                generic_fn_type_bounds,
                module_namespaces,
            )?);
            let first = targets.first()?.clone();
            targets
                .iter()
                .all(|target| target == &first)
                .then_some(first)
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
        Expr::Call { .. } => resolve_call_result_function_target(expr, scope),
        _ => None,
    }
}

/// 调用表达式返回值作为函数值时的泛型目标：仅当被调方是绑定且该绑定
/// 声明期/赋值期已证明返回某个泛型函数目标（`get_id = () => id`）。
pub(super) fn resolve_call_result_function_target(
    expr: &crate::ast::Expr,
    scope: &ScopeManager,
) -> Option<String> {
    use crate::ast::Expr;
    let Expr::Call { func, .. } = expr else {
        return None;
    };
    let Expr::Var(name, _) = func.as_ref() else {
        return None;
    };
    scope
        .get_var_info(name)
        .and_then(|info| info.return_function_target.clone())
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
            resolve_return_block_target(body, scope, generic_fn_type_bounds, module_namespaces)
        }
        Expr::Block(block) => {
            resolve_return_block_target(block, scope, generic_fn_type_bounds, module_namespaces)
        }
        Expr::Var(name, _) => scope
            .get_var_info(name)
            .and_then(|info| info.return_function_target.clone()),
        Expr::If {
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => {
            let mut targets = vec![resolve_return_block_target(
                then_branch,
                scope,
                generic_fn_type_bounds,
                module_namespaces,
            )?];
            for (_, branch) in else_if_branches {
                targets.push(resolve_return_block_target(
                    branch,
                    scope,
                    generic_fn_type_bounds,
                    module_namespaces,
                )?);
            }
            targets.push(resolve_return_block_target(
                else_branch.as_deref()?,
                scope,
                generic_fn_type_bounds,
                module_namespaces,
            )?);
            let first = targets.first()?.clone();
            targets
                .iter()
                .all(|target| target == &first)
                .then_some(first)
        }
        _ => None,
    }
}

fn resolve_return_block_target(
    block: &crate::ast::Block,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    module_namespaces: Option<&HashMap<String, String>>,
) -> Option<String> {
    if block.stmts.len() != 1 {
        return None;
    }
    match &block.stmts[0].kind {
        crate::ast::StmtKind::Expr(expr) => match expr.as_ref() {
            crate::ast::Expr::Return(Some(inner), _) => {
                resolve_function_target(inner, scope, generic_fn_type_bounds, module_namespaces)
            }
            other => {
                resolve_function_target(other, scope, generic_fn_type_bounds, module_namespaces)
            }
        },
        crate::ast::StmtKind::Return(Some(expr)) => {
            resolve_function_target(expr, scope, generic_fn_type_bounds, module_namespaces)
        }
        _ => None,
    }
}

/// 块值仅在其唯一语句是尾表达式时透传函数目标；带前置语句的块保守返回 None。
fn resolve_block_target(
    block: &crate::ast::Block,
    scope: &ScopeManager,
    generic_fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    module_namespaces: Option<&HashMap<String, String>>,
) -> Option<String> {
    if block.stmts.len() != 1 {
        return None;
    }
    let crate::ast::StmtKind::Expr(tail) = &block.stmts[0].kind else {
        return None;
    };
    resolve_function_target(tail, scope, generic_fn_type_bounds, module_namespaces)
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
