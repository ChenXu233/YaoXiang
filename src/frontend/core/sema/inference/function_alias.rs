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
