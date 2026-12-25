//! 函数值别名的目标身份解析（泛型函数 bounds 随赋值流动）。
//!
//! 只解析当前作用域已确认的绑定身份：本地 lambda 遮蔽、传参或分支多目标
//! 均返回 `None`，调用点不会凭裸名回退到模块同名泛型约束。

use std::collections::HashMap;

use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::MonoType;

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
