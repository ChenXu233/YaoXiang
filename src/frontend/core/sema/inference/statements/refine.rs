//! 精化纯函数族（WBS S13.3）：剥精化壳取基类型、从书写类型名与构造器恢复绑定
//! 标注、`Ambiguous` 出口诊断。
//!
//! 与 `super`（`statements/mod.rs`）的分界：本文件只放**不改 Γ 表、不改作用域**
//! 的纯函数；Γ 守卫（`gamma_push_guard` / `gamma_pop_guard`）随语句分派留 `stmt.rs`。
//! 四个自由函数由 `mod.rs` 以 `pub(super) use` 重导出，调用方路径不变。

use crate::ast::Expr;
use crate::frontend::core::types::{MonoType, TypeConstraintSolver};
use crate::util::diagnostic::Diagnostic;
use std::collections::HashMap;

use super::StatementChecker;

impl StatementChecker {
    /// 值级返回位的**精化应用**剥除：取基类型（RFC-027 §6 / #377 A 同源）。
    ///
    /// 精化是编译期约束，不是运行时类型——`f: (p: Int) -> IsPositive(5)` 的
    /// 值级返回类型就是 `Int`。
    ///
    /// 为何用 `proof_fn_bases` 而非 `Refined`：本函数拿到的是
    /// `self.mono_from_annotation(&ast::Type)` 的**原始**产物（`Generic{IsPositive,[5]}`），
    /// 尚未经 `resolve_type_annotation` 正格化，故看不到 `Refined`。
    /// `proof_fn_bases` 正是「返回 Type 的函数名 → 其基类型」表，与
    /// `resolve_type_annotation` 的证明函数路径同源。
    ///
    /// 注意：精化**只在变量绑定位被处理过**（statements.rs 入 scope 处）；
    /// 返回位此前从未被处理，故「返回位写精化」从未可用。
    pub(super) fn strip_refined_value_type(
        &mut self,
        ty: MonoType,
    ) -> MonoType {
        strip_refined_with_proof_fns(ty, &self.proof_fn_bases, &mut self.solver)
    }
    /// 写出注解里的**类型名**（注解原文，不做解析）：`p: TempA` → `TempA`。
    ///
    /// 只看能无歧义还原出类型名的形态（裸名 / 括号）；泛型应用、元组、函数类型
    /// 返回 None——它们不是「某个用户类型的裸名」，不构成 D-6 的身份来源。
    pub(super) fn written_type_name(ty: &crate::ast::Type) -> Option<String> {
        match ty {
            crate::ast::Type::Name { name, .. } => Some(name.clone()),
            crate::ast::Type::Paren(inner) => Self::written_type_name(inner),
            crate::ast::Type::NamedParen { inner, .. } => Self::written_type_name(inner),
            _ => None,
        }
    }
    /// 构造器表达式写出的**类型名**：`TempA(..)` → `TempA`；`b.Temp(..)` → `b.Temp`。
    pub(super) fn constructor_type_name(expr: &Expr) -> Option<String> {
        let Expr::Call { func, .. } = expr else {
            return None;
        };
        match func.as_ref() {
            Expr::Var(name, _) => Some(name.clone()),
            Expr::FieldAccess { .. } => {
                crate::frontend::core::sema::inference::expressions::extract_namespace_path(func)
            }
            _ => None,
        }
    }
}

/// E1116 诊断的**单一构造实现**（issue #577）：两个 Var 臂
/// （`StatementChecker::check_expr`——顶层语句 RHS，与
/// `ExpressionInferrer::infer_expr`——函数体/调用 func 位）共用，
/// 判定条件各自取本 walker 的歧义表，构造与文案单源（#509 的
/// E1002 接受集文共享先例同款——同一行为不得两臂各写一份）。
pub(in crate::frontend::core::sema::inference) fn ambiguous_std_export_diag(
    name: &str,
    units: &[String],
    span: crate::util::span::Span,
) -> Diagnostic {
    crate::util::diagnostic::ErrorCodeDefinition::ambiguous_std_export(name, &units.join(", "))
        .at(span)
        .build()
}

/// #286: 检查 MonoType 是否含未解析的泛型参数（TypeRef/TypeVar）。
/// 用于区分「构造器推断的悬空泛型实例」（字段还是 TypeRef 占位，合法豁免）
/// 与「实参已确定具体类型但 unify 失败」（真不匹配，必须报错）。
pub(in crate::frontend::core::sema::inference) fn contains_unresolved_param(t: &MonoType) -> bool {
    match t {
        MonoType::TypeRef(_) | MonoType::TypeVar(_) => true,
        MonoType::Struct(s) => s
            .instantiated_fields()
            .iter()
            .any(|field| contains_unresolved_param(&field.ty)),
        MonoType::Generic { args, .. } => args.iter().any(contains_unresolved_param),
        MonoType::Fn {
            params,
            return_type,
            ..
        } => params.iter().any(contains_unresolved_param) || contains_unresolved_param(return_type),
        MonoType::Union(v) | MonoType::Intersection(v) => v.iter().any(contains_unresolved_param),
        _ => false,
    }
}

/// 精化应用剥除取基类型（RFC-027 §6）——**判据单源**的共享实现。
///
/// 两个消费面：
/// - 注册期（形参位 / 返回位）：`strip_refined_value_type`（本文件方法，
///   委托到此处）；
/// - 调用点（curry 内层参数位，#523）：`ExpressionInferrer` 逐参统一前
///   剥除——注册期只剥外层参数组，内层组的精化标注原样进入统一，不剥
///   则基类型实参被假拒绝（E1002 `Expected type 'IsPositive(N)', found
///   type 'int64'`）。
///
/// 判据（与 22def888 起的两条同源路径一致）：
/// 1. 内置谓词（`is_builtin_predicate_name`，如 `Terminates`）→ **新鲜
///    类型变量**——测度/约束不参与值统一，验证归证明管道（RFC-027a）；
/// 2. 证明函数应用 `Generic{P, ..}`（如 `IsPositive(N)`）→ 其基类型
///    （`proof_fn_bases[P]`）；
/// 3. 无参形态 `TypeRef("P")`（`b: NonNegative` 经 `MonoType::from` 的
///    产物）→ 同上；普通类型名不在 `proof_fn_bases`，不受影响。
///
/// 顶层 `Refined`（已正格化形态）不在本函数职责内——solver 的
/// `strip_refined_for_unify`（RFC-027 §6.1）在统一时已透明剥除。
pub(in crate::frontend::core::sema::inference) fn strip_refined_with_proof_fns(
    ty: MonoType,
    proof_fn_bases: &HashMap<String, MonoType>,
    solver: &mut TypeConstraintSolver,
) -> MonoType {
    match ty {
        MonoType::Generic { ref name, .. }
            if crate::frontend::core::sema::is_builtin_predicate_name(name.bare()) =>
        {
            solver.new_var()
        }
        MonoType::Generic { ref name, .. } if proof_fn_bases.contains_key(name.bare()) => {
            proof_fn_bases.get(name.bare()).cloned().unwrap_or(ty)
        }
        MonoType::TypeRef(ref name) if proof_fn_bases.contains_key(name.bare()) => {
            proof_fn_bases.get(name.bare()).cloned().unwrap_or(ty)
        }
        other => other,
    }
}

/// 绑定注解位的谓词精化正格化（RFC-027 Phase 2.5）——**判据单源**的共享实现。
///
/// `y: SumUpTo(1, 2) = 5` 这类绑定注解里的谓词应用，从 AST 注解直接正格化为
/// `Refined { base, constraint }`：
/// 1. 内置谓词一元形态（`Terminates(m)`，RFC-027a）→ base 取**新鲜类型变量**
///    （终止性见证不约束值类型）；
/// 2. 证明函数形态（`proof_fn_bases` 命中，即「返回 `Type` 的函数」声明，
///    本地面 `add_type_definition` Phase 2.5 臂与导入面 `register_use_export`
///    同构登记）→ base 取声明首形参类型；
/// 3. 其余形态原样返回 `ann_ty`（非谓词应用的普通泛型注解不动）。
///
/// 两个消费面（同一判据，禁令三）：
/// - `StatementChecker::check_var_stmt_inner`——顶层与带 `Fn` 注解函数体的
///   绑定（`check_stmt` 走查面）；
/// - `ExpressionInferrer::infer_stmt` 的 Assign 臂——**块局部绑定**（无注解
///   块值 / if 分支 / 循环体 / spawn 体经 `infer_block` 走查到这里）。
///   #550：此前第二处直接用 raw `Generic` 形态统一，块局部绑定注解位的谓词
///   精化未发生，可满足值被 E1002 假拒绝。
///
/// 产出的 `Refined` 对统一**透明**：`TypeConstraintSolver::unify` 入口剥基
/// （`strip_refined_for_unify`，RFC-027 §6.1），调用方无须再剥。
/// 约束本身的满足性不在此消费——由证明管道消费（顶层与函数体绑定经
/// `revalidate_refined` / proof_calls，RFC-027 §11 三处义务）。
///
/// ⚠ 测度保真缺口（T2 范围，随原实现平移）：实参只收 `Type::ConstExpr`，
/// `Terminates(b)` 的 `b` 在 AST 里是 `Type::Name`，故 `constraint_args`
/// 可能为空。与证明函数路径同型限制。
pub(in crate::frontend::core::sema::inference) fn refine_binding_annotation(
    type_ann: &crate::ast::Type,
    ann_ty: MonoType,
    proof_fn_bases: &HashMap<String, MonoType>,
    solver: &mut TypeConstraintSolver,
) -> MonoType {
    let crate::ast::Type::Generic { name, args, .. } = type_ann else {
        return ann_ty;
    };
    if args.is_empty() {
        return ann_ty;
    }
    // RFC-027a：`Terminates(m)` 是内置谓词（无源码声明），故不在
    // `proof_fn_bases` 里——单独分支正格化为 `Refined`。
    if crate::frontend::core::sema::is_builtin_predicate_name(name) && args.len() == 1 {
        let constraint_args = annotation_args_to_const_expr(args);
        return MonoType::Refined {
            base: Box::new(solver.new_var()),
            constraint: crate::frontend::core::types::const_data::ConstExpr::Call {
                func: "Terminates".into(),
                args: constraint_args,
            },
        };
    }
    let Some(base) = proof_fn_bases.get(name) else {
        return ann_ty;
    };
    let constraint_args = annotation_args_to_const_expr(args);
    let constraint = crate::frontend::core::types::const_data::ConstExpr::Call {
        func: name.clone(),
        args: constraint_args,
    };
    MonoType::Refined {
        base: Box::new(base.clone()),
        constraint,
    }
}

/// 绑定注解谓词应用的实参 → 编译期常量表达式（不可转换的实参被跳过）。
fn annotation_args_to_const_expr(
    args: &[crate::ast::Type]
) -> Vec<crate::frontend::core::types::const_data::ConstExpr> {
    args.iter()
        .filter_map(|a| {
            if let crate::ast::Type::ConstExpr(expr) = a {
                crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(expr)
            } else {
                None
            }
        })
        .collect()
}
