//! ConstExpr → SMTCommand 翻译器
//!
//! 纯函数，无外部依赖。将编译期约束表达式翻译为 SMT-LIB 命令序列。
//! 假设栈的每一项成为背景断言，目标约束取反后送 Z3 做 check-sat：
//!   unsat = 目标在假设下成立 → Proved
//!   sat   = 存在反例 → Disproved

use std::collections::HashMap;

use super::ast::{SMTCommand, SMTExpr, SMTSort};
use crate::frontend::core::types::const_data::{BinOp, ConstExpr, ConstValue, UnOp};

/// 翻译编译期约束为 SMT 命令序列
///
/// # 参数
/// - `constraint`: 待验证的约束表达式（命题位置）
/// - `assumptions`: 当前程序点的假设栈（每条都是命题）
/// - `var_sorts`: 调用方**既定**的变量排序（可选提示）
///
/// # 排序事实源（WBS 3.19）
///
/// 排序取自 [`infer_sorts_in_expr`] 的**位置语义**——目标与假设同在那棵树上，
/// 本函数因此对两侧一视同仁地补全缺失排序（`var_sorts` 里已登记者不覆盖）。
/// 这样后端拿到的 `DeclareConst` 与 `Atom` 不会各自猜排序：Bool 变量按 Bool
/// 建常量，`not`/`assert` 的实参才可能是 Bool。目标或任一假设**不是命题**时
/// 返回 `None`——非法命令不交给求解器（Z3 默认错误处理器会终止进程）。
///
/// # 返回
/// - `Some(commands)`：完整命令序列（declare-const + assert + 目标取反 + check-sat +
///   get-model）——**永不为空**（最少 CheckSat + GetModel 两条）；
/// - `None`：约束或任一假设**不可翻译**（位运算 / Float 字面量 / FieldPath /
///   非命题目标等，见 [`translate_expr`] 与 [`infer_sorts_in_expr`]）。
///
/// 调用方必须把 `None` 当「**无法判断**」（Unproven / 升级），**不得**把空断言集
/// 交给求解器：空集 check-sat 恒 `sat`，会被读成反例（F10，提交信息）。
pub fn translate_constraint(
    constraint: &ConstExpr,
    assumptions: &[ConstExpr],
    var_sorts: &HashMap<String, SMTSort>,
) -> Option<Vec<SMTCommand>> {
    let mut commands = Vec::new();

    // 0. 排序补全 + 良构闸门（WBS 3.19）：目标与每条假设都位于命题位置。
    //    调用方给的映射是既定排序（不覆盖），缺失项按同一规则补全——否则
    //    后端只能把 Atom 退回 Int，Bool 变量就成了 ill-sorted 命令。
    let mut sorts = var_sorts.clone();
    if infer_sorts_in_expr(constraint, SMTSort::Bool, &mut sorts) != Some(SMTSort::Bool) {
        return None;
    }
    for assumption in assumptions {
        if infer_sorts_in_expr(assumption, SMTSort::Bool, &mut sorts) != Some(SMTSort::Bool) {
            return None;
        }
    }

    // 1. 声明所有变量（按名字确定序：命令下标与缓存键才稳定）
    let mut declared: Vec<(&String, &SMTSort)> = sorts.iter().collect();
    declared.sort_by(|a, b| a.0.cmp(b.0));
    for (var, sort) in declared {
        commands.push(SMTCommand::DeclareConst(var.clone(), sort.clone()));
    }

    // 2. 背景断言（假设栈）
    // 不可翻译项（含证据字段路径）：整组命令不产出——显式 None，由调用方 gate 到
    // 非 SMT 路径（**不**返回空表：空表在求解器侧等价「无条件成立」= 伪反例）。
    for assumption in assumptions {
        let expr = translate_expr(assumption)?;
        commands.push(SMTCommand::Assert(expr));
    }

    // 3. 目标取反：(assert (not constraint))
    //    Z3 返回 unsat = 目标在所有假设下成立
    let goal = translate_expr(constraint)?;
    let not_goal = SMTExpr::App("not".into(), vec![goal]);
    commands.push(SMTCommand::Assert(not_goal));

    // 4. check-sat + get-model
    commands.push(SMTCommand::CheckSat);
    commands.push(SMTCommand::GetModel);

    Some(commands)
}

/// ConstExpr → SMTExpr 翻译。
///
/// 返回 `None` 表示该项不是 SMT 可翻译项——**不产出伪造 atom**。
/// V1 的 `FieldPath`（证据字段路径，RFC-027 §14.5）走此路：SMT 面无项语言。
pub(crate) fn translate_expr(expr: &ConstExpr) -> Option<SMTExpr> {
    match expr {
        // 字面量
        ConstExpr::Lit(value) => Some(match value {
            ConstValue::Int(n) => SMTExpr::Atom(n.to_string()),
            ConstValue::Bool(true) => SMTExpr::Atom("true".into()),
            ConstValue::Bool(false) => SMTExpr::Atom("false".into()),
            _ => return None,
        }),

        // 变量引用
        ConstExpr::NamedVar(name) => Some(SMTExpr::Atom(name.clone())),

        // Const 变量引用
        ConstExpr::Var(var) => Some(SMTExpr::Atom(var.to_string())),

        // 证据字段路径不是 SMT 项（RFC-027 §14.5）：显式拒绝，不产物化 atom。
        ConstExpr::FieldPath { .. } => None,

        // 二元运算
        ConstExpr::BinOp { op, left, right } => {
            let l = translate_expr(left)?;
            let r = translate_expr(right)?;
            let smt_op = match op {
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Eq => "=",
                BinOp::Ne => "distinct",
                BinOp::Add => "+",
                BinOp::Sub => "-",
                BinOp::Mul => "*",
                BinOp::Div => "div",
                BinOp::Mod => "mod",
                BinOp::And => "and",
                BinOp::Or => "or",
                // 位运算暂不支持 SMT 翻译
                _ => return None,
            };
            Some(SMTExpr::App(smt_op.into(), vec![l, r]))
        }

        // 一元运算
        ConstExpr::UnOp { op, expr: inner } => {
            let i = translate_expr(inner)?;
            let smt_op = match op {
                UnOp::Not => "not",
                UnOp::Neg => "-",
                UnOp::Pos => return Some(i), // 正号直接透传
                _ => return None,
            };
            Some(SMTExpr::App(smt_op.into(), vec![i]))
        }

        // If/Range/Call 在阶段 2 不做 SMT 翻译——走 Evaluator 直接求值路径
        _ => None,
    }
}

/// 从约束表达式与绑定推断变量 SMT 排序。
///
/// 排序的事实源是**表达式的位置语义**（见 [`infer_sorts_in_expr`]），不是一张
/// 独立的排序表：翻译点与推断点看同一棵树、得同一答案。绑定只补树里没出现的
/// 变量（值自身的类型：Bool → Bool，其余按 Int，与既有口径一致）。
pub fn infer_var_sorts(
    constraint: &ConstExpr,
    bindings: &HashMap<String, ConstValue>,
) -> HashMap<String, SMTSort> {
    let mut sorts = HashMap::new();
    // 约束位于命题位置：根期望 Bool
    let _ = infer_sorts_in_expr(constraint, SMTSort::Bool, &mut sorts);

    // 从 bindings 补充类型信息
    for (name, value) in bindings {
        if !sorts.contains_key(name) {
            let sort = match value {
                ConstValue::Bool(_) => SMTSort::Bool,
                _ => SMTSort::Int, // Int / Float / 其它：SMT 面按 Int
            };
            sorts.insert(name.clone(), sort);
        }
    }

    sorts
}

/// 位置语义的排序推断与良构判定——**唯一规则**（WBS 3.19）。
///
/// | 位置 | 期望排序 |
/// | --- | --- |
/// | 目标 / 假设 / `and`·`or`·`not` 的操作数 | Bool |
/// | 比较（`>` `>=` `<` `<=`）与算术的操作数 | Int |
/// | 等式（`=` `distinct`）两侧 | 一侧是 Bool 字面量则 Bool，否则 Int |
///
/// `expected` 是当前位置要求的排序；返回值是表达式**自身**的排序。
/// 变量按出现位置登记进 `sorts`（已登记者不覆盖——调用方的既定排序优先）。
///
/// 返回 `None` = 该表达式在当前位置不是良构的 SMT 项（Bool 字面量出现在算术
/// 位置、位运算等未纳入 SMT 面的形态）——调用方据此走「不可翻译」，**不得**
/// 把非法命令交给求解器：Z3 的默认错误处理器会 `exit(1)` 终止编译器进程。
fn infer_sorts_in_expr(
    expr: &ConstExpr,
    expected: SMTSort,
    sorts: &mut HashMap<String, SMTSort>,
) -> Option<SMTSort> {
    match expr {
        // 字面量：排序由值自身决定
        ConstExpr::Lit(value) => match value {
            ConstValue::Bool(_) => Some(SMTSort::Bool),
            ConstValue::Int(_) => Some(SMTSort::Int),
            _ => None,
        },

        // 变量引用：排序由**出现位置**决定
        ConstExpr::NamedVar(name) => {
            sorts
                .entry(name.clone())
                .or_insert_with(|| expected.clone());
            Some(expected)
        }
        ConstExpr::Var(var) => {
            sorts
                .entry(var.to_string())
                .or_insert_with(|| expected.clone());
            Some(expected)
        }

        // 二元运算
        ConstExpr::BinOp { op, left, right } => {
            let (operand, result) = match op {
                BinOp::Gt | BinOp::Ge | BinOp::Lt | BinOp::Le => (SMTSort::Int, SMTSort::Bool),
                BinOp::And | BinOp::Or => (SMTSort::Bool, SMTSort::Bool),
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                    (SMTSort::Int, SMTSort::Int)
                }
                BinOp::Eq | BinOp::Ne => {
                    // 等式两侧同排序：Bool 字面量把对侧钉成 Bool（`b == true`），
                    // 其余按既有口径 Int（`x == 0`）。两侧皆变量时不引入第三种猜测。
                    let has_bool_lit = is_bool_literal(left) || is_bool_literal(right);
                    let operand = if has_bool_lit {
                        SMTSort::Bool
                    } else {
                        SMTSort::Int
                    };
                    if infer_sorts_in_expr(left, operand.clone(), sorts)? != operand
                        || infer_sorts_in_expr(right, operand.clone(), sorts)? != operand
                    {
                        return None;
                    }
                    return Some(SMTSort::Bool);
                }
                // 位运算等不在 SMT 面（与 translate_expr 的 None 分支同集合）
                _ => return None,
            };
            if infer_sorts_in_expr(left, operand.clone(), sorts)? != operand
                || infer_sorts_in_expr(right, operand.clone(), sorts)? != operand
            {
                return None;
            }
            Some(result)
        }

        // 一元运算
        ConstExpr::UnOp { op, expr: inner } => {
            let (operand, result) = match op {
                UnOp::Not => (SMTSort::Bool, SMTSort::Bool),
                UnOp::Neg | UnOp::Pos => (SMTSort::Int, SMTSort::Int),
                _ => return None,
            };
            if infer_sorts_in_expr(inner, operand.clone(), sorts)? != operand {
                return None;
            }
            Some(result)
        }

        // Call/If/Range/FieldPath 不是 SMT 项（translate_expr 同为此判）
        _ => None,
    }
}

/// 表达式是否是 Bool 字面量（等式两侧排序判据）。
fn is_bool_literal(expr: &ConstExpr) -> bool {
    matches!(expr, ConstExpr::Lit(ConstValue::Bool(_)))
}
