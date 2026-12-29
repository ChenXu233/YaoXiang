#![allow(clippy::result_large_err)]

//! RFC-011 类型边界检查
//!
//! 检查泛型类型边界和约束
//! 支持鸭子类型：检查类型是否满足接口要求的所有方法（包括方法绑定）

use crate::frontend::core::sema::environment::TypeEnvironment;
use crate::frontend::core::sema::proof::verdict::DisproofKind;
use crate::frontend::core::sema::proof::verdict::DisproofModel;
use crate::frontend::core::sema::proof::verdict::ProofResult;
use crate::frontend::core::sema::proof::verdict::UnprovenReason;
use crate::frontend::core::sema::proof::verdict::{BudgetReport, ProofFailure};
use crate::frontend::core::types::const_data::ConstVarDef;
use crate::frontend::core::types::eval::const_eval::ConstGenericEval;
use crate::frontend::core::types::ConstValue;
use crate::frontend::core::types::MonoType;
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition, Result};
use crate::util::span::Span;

/// 约束检查错误
#[derive(Debug, Clone)]
pub struct ConstraintCheckError {
    pub type_name: String,
    pub constraint_name: String,
    pub reason: String,
    pub span: Span,
}

/// 边界检查器
pub struct BoundsChecker {
    env: TypeEnvironment,
}

impl Default for BoundsChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl BoundsChecker {
    /// 创建新的边界检查器
    pub fn new() -> Self {
        let mut env = TypeEnvironment::new();
        crate::frontend::core::sema::add_std_traits(&mut env);
        Self { env }
    }

    /// 检查特质边界
    pub fn check_trait_bounds(
        &self,
        ty: &MonoType,
        bounds: &[String],
    ) -> Result<()> {
        for bound in bounds {
            if bound == "TaskSafe" {
                let span = crate::util::diagnostic::current_span().unwrap_or_default();
                if let Some(diag) =
                    crate::frontend::core::sema::task_safe::check_task_safe(ty, &self.env)
                        .diagnostic(ty, span)
                {
                    return Err(diag);
                }
                continue;
            }
            if !self.env.trait_table.satisfies(bound, ty) {
                // 尝试自动派生（仅对结构体类型）
                if let MonoType::Struct(s) = ty {
                    if self.env.trait_table.can_auto_derive_for_monotype(bound, s) {
                        continue;
                    }
                }
                return Err(ErrorCodeDefinition::trait_bound_not_satisfied(
                    &format!("{}", ty),
                    bound,
                )
                .build());
            }
        }
        Ok(())
    }

    /// 检查 Const 边界（快慢路径模型）
    ///
    /// Layer 1: 类型匹配 fast path — 直接验证 ConstKind::matches
    /// Layer 2: 值约束求值 — ConstGenericEval 求值约束表达式
    pub fn check_const_bounds(
        &self,
        const_binders: &[ConstVarDef],
        const_args: &[MonoType],
    ) -> ProofResult {
        // Layer 1: 类型匹配（fast path）
        if let Err(diag) = validate_const_args(const_binders, const_args) {
            return Err(ProofFailure::Disproved(DisproofModel {
                kind: DisproofKind::TypeMismatch,
                assignments: Vec::new(),
                constraint: diag.message,
                span: diag.span,
                predicate_span: None,
            }));
        }

        // Layer 2: 值约束求值（注：实参必为 Literal——
        // Layer 1 已拒绝一切非字面量实参；Unproven 只来自约束表达式
        // 求值失败（引用未绑定变量等）或求值结果非 Bool 两支）
        for (binder, arg) in const_binders.iter().zip(const_args.iter()) {
            for constraint in &binder.constraints {
                let mut eval = ConstGenericEval::new();
                if let MonoType::Literal { value, .. } = arg {
                    eval.bind_var(binder.name.clone(), value.clone());
                }
                match eval.eval(constraint) {
                    Ok(ConstValue::Bool(true)) => continue,
                    Ok(ConstValue::Bool(false)) => {
                        return Err(ProofFailure::Disproved(DisproofModel {
                            kind: DisproofKind::PredicateViolation,
                            assignments: Vec::new(),
                            constraint: format!("const 参数 `{}` 不满足约束", binder.name),
                            span: None,
                            predicate_span: None,
                        }));
                    }
                    Ok(_) | Err(_) => {
                        return Err(ProofFailure::Unproven {
                            reason: UnprovenReason::Symbolic(format!(
                                "`{constraint}`（const 参数 `{}` 的实参不是编译期常量）",
                                binder.name
                            )),
                            proof_calls: Vec::new(),
                            budget: BudgetReport {
                                steps_used: 0,
                                steps_limit: 0,
                            },

                            // 该判定点无结构化命题（只有约束的文本描述，不是可渲染的项/等式），
                            // 显式 None，不伪造命题
                            subject: None,
                            span: None,
                        });
                    }
                }
            }
        }

        Ok(())
    }

    /// 检查类型是否满足约束（结构化匹配 - 鸭子类型）
    pub fn check_constraint(
        &self,
        ty: &MonoType,
        constraint: &MonoType,
        env: Option<&TypeEnvironment>,
    ) -> Result<(), ConstraintCheckError> {
        let constraint_fields = constraint.constraint_fields();

        if constraint_fields.is_empty() {
            return Ok(());
        }

        let type_name = match ty {
            MonoType::Struct(s) => Some(s.identity.clone()),
            MonoType::TypeRef(name) => Some(name.clone()),
            _ => None,
        };

        // 字段表按 args 现算 ⇒ 先落地 owned Vec，再在其上取引用（否则借用临时值）。
        let ty_fields: Vec<crate::frontend::core::types::mono::StructFieldInfo> = match ty {
            MonoType::Struct(s) => s.instantiated_fields(),
            _ => Vec::new(),
        };
        let type_fn_fields: Vec<(String, &MonoType)> = ty_fields
            .iter()
            .filter(|field| matches!(field.ty, MonoType::Fn { .. }))
            .map(|field| (field.name.clone(), &field.ty))
            .collect();

        // 查找方法绑定：按身份表的**归属段**筛——`DefPath.owner` 就是方法所属
        // 类型的裸名，字符串前缀拼接不再需要
        let method_bindings: Vec<(String, MonoType)> =
            if let (Some(env), Some(ref name)) = (env, &type_name) {
                env.method_bindings
                    .iter()
                    .filter(|(key, _)| key.owner.as_deref() == Some(name.as_str()))
                    .map(|(key, fn_type)| (key.name.clone(), fn_type.clone()))
                    .collect()
            } else {
                Vec::new()
            };

        let mut missing_fields = Vec::new();
        let mut mismatched_fields = Vec::new();

        for (field_name, constraint_fn) in &constraint_fields {
            let type_fn = type_fn_fields.iter().find(|(name, _)| name == field_name);
            let method_fn = if type_fn.is_none() {
                method_bindings.iter().find(|(name, _)| name == field_name)
            } else {
                None
            };

            match (type_fn, method_fn) {
                (Some((_, found_fn)), _) => {
                    if !Self::fn_signatures_compatible(found_fn, constraint_fn) {
                        mismatched_fields.push((
                            field_name,
                            constraint_fn.type_name(),
                            found_fn.type_name(),
                        ));
                    }
                }
                (_, Some((_, found_fn))) => {
                    if !Self::fn_signatures_compatible(found_fn, constraint_fn) {
                        mismatched_fields.push((
                            field_name,
                            constraint_fn.type_name(),
                            found_fn.type_name(),
                        ));
                    }
                }
                (None, None) => {
                    missing_fields.push(field_name);
                }
            }
        }

        if !missing_fields.is_empty() || !mismatched_fields.is_empty() {
            let constraint_name = constraint.type_name();
            let type_name = ty.type_name();

            let reason = if !missing_fields.is_empty() && !mismatched_fields.is_empty() {
                format!(
                    "missing methods: {:?}, methods with incompatible signatures: {:?}",
                    missing_fields,
                    mismatched_fields
                        .iter()
                        .map(|(n, _, _)| n)
                        .collect::<Vec<_>>()
                )
            } else if !missing_fields.is_empty() {
                format!("missing methods: {:?}", missing_fields)
            } else {
                format!(
                    "methods with incompatible signatures: {:?}",
                    mismatched_fields
                        .iter()
                        .map(|(n, e, f)| format!("{} (expected {}, found {})", n, e, f))
                        .collect::<Vec<_>>()
                )
            };

            return Err(ConstraintCheckError {
                type_name,
                constraint_name,
                reason,
                span: Span::default(),
            });
        }

        Ok(())
    }
    /// 检查两个函数签名是否兼容（支持方法签名带 self 参数：长度差 1 也视为兼容）
    fn fn_signatures_compatible(
        found_fn: &MonoType,
        constraint_fn: &MonoType,
    ) -> bool {
        match (found_fn, constraint_fn) {
            (
                MonoType::Fn {
                    params: found_params,
                    return_type: found_return,
                    ..
                },
                MonoType::Fn {
                    params: constraint_params,
                    return_type: constraint_return,
                    ..
                },
            ) => {
                if found_return != constraint_return {
                    return false;
                }
                if found_params.len() == constraint_params.len() {
                    found_params == constraint_params
                } else if found_params.len() == constraint_params.len() + 1 {
                    &found_params[1..] == constraint_params
                } else {
                    false
                }
            }
            _ => false,
        }
    }
}

/// 验证 const 泛型参数
///
/// 遍历 const_binders 和 const_args，验证：
/// 1. 每个 const arg 必须是 MonoType::Literal（编译期已知值）
/// 2. 字面量的 ConstValue 类型匹配 ConstKind（如 Int 参数不能传 true）
pub fn validate_const_args(
    const_binders: &[ConstVarDef],
    const_args: &[MonoType],
) -> Result<(), Diagnostic> {
    use crate::util::diagnostic::ErrorCodeDefinition;

    for (binder, arg) in const_binders.iter().zip(const_args.iter()) {
        match arg {
            MonoType::Literal { value, .. } => {
                if !binder.kind.matches(value) {
                    return Err(ErrorCodeDefinition::type_mismatch(
                        binder.kind.type_name(),
                        &value.to_string(),
                    )
                    .build());
                }
            }
            _ => {
                return Err(ErrorCodeDefinition::type_mismatch(
                    "编译期字面量",
                    &format!("{:?}", arg),
                )
                .build());
            }
        }
    }
    Ok(())
}
