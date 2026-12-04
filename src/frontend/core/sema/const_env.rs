//! 模块级编译期常量值环境（RFC-027 §3.3 / SPEC `type-system.md` §7.1「值环境」证据源）
//!
//! 折叠模块级**不可变绑定**的字面值（`K: Int = 7` → `K ⇒ Int(7)`）。按声明序
//! 逐条折叠，前面的常量供后面的初始化式引用（`K = 7; L = K + 1` ⇒ `L = 8`）。
//!
//! 两个消费方（构建判据单源在此，禁止各自再写一份）：
//!
//! - 证明执行（`frontend::proof_execution`）：嵌套义务的自由变量取**被调方**
//!   声明作用域的值；
//! - 精化走查（`checker::refinement`）：调用点 / 绑定位义务的自由变量取**本模块**
//!   常量的值（RFC-027 §11 CompileTime 档：自由变量全部编译期已知）。
//!
//! 保守方向：`mut` 绑定与非字面可折叠值**不收**（值不固定，义务不闭合——宁可
//! 少报不判，与调用点缺值闸门同一条）。

use std::collections::HashMap;

use crate::ast::{Expr, Module, StmtKind};
use crate::frontend::core::types::const_data::ConstValue;

/// 折叠模块级**不可变绑定**的字面值（`K: Int = 7` → `K ⇒ Int(7)`）。
///
/// 三条不登记：① `mut` 声明；② **对同名的再次赋值**（模块级第二个及以后的
/// `Assign` 都是重赋值——值不固定，`mut n: Int = 3` 之后 `n = 5` 不是常量）；
/// ③ 非字面可折叠的初始化式（函数调用、运行期值）。②的判据是「名字已在本模块
/// 顶层被赋值过一次」，与 `is_mut` 无关：`mut n: Int = 3; n = 5` 里第二个
/// `n = 5` 的 `is_mut` 是 `false`，只看该位会把重赋值误登记成常量。
pub(crate) fn collect_module_constants(ast: &Module) -> HashMap<String, ConstValue> {
    let mut constants = HashMap::new();
    let mut assigned: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut evaluator = crate::frontend::core::types::eval::const_eval::ConstGenericEval::new();
    for stmt in &ast.items {
        let StmtKind::Assign {
            target,
            value: Some(value),
            is_mut,
            ..
        } = &stmt.kind
        else {
            continue;
        };
        let Expr::Var(name, _) = target.as_ref() else {
            continue;
        };
        // 第二个及以后的顶层赋值 = 重赋值：旧值作废，且不得当常量。
        if !assigned.insert(name.clone()) {
            constants.remove(name);
            continue;
        }
        if *is_mut {
            continue;
        }
        let Some(const_expr) =
            crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(value)
        else {
            continue;
        };
        // 求值只是「能不能折出常量」的探测：失败的初始化式（`2 / 0` 这类运行期
        // 才应报错的形态）不是常量，丢弃返回值即可。但常量求值器**在失败路径上
        // 构造诊断**（E4010 常量除零），而诊断构造要求 span（#324）——本函数不在
        // walk 上下文内，不挂当前语句的 span 会 panic。挂上后错误照旧丢弃，
        // 用户可见的仍是运行期 E6001。
        let _span_guard = crate::util::diagnostic::push_current_span(stmt.span);
        if let Ok(value) = evaluator.eval(&const_expr) {
            evaluator.bind_var(name.clone(), value.clone());
            constants.insert(name.clone(), value);
        }
    }
    constants
}
