//! 前端 TaskSafe 类型能力判定 — RFC-011 §跨任务能力 TaskSafe / RFC-024 §2.1。
//!
//! 本模块只公布一个三态入口 [`check_task_safe`]：`Safe` 表示全部结构事实已证明，
//! `Unsafe` 表示已证明违反 TaskSafe，`Unproven` 表示缺少闭合事实。调用方在任务
//! 边界必须把 `Unproven` 当作拒绝处理（RFC-011：不得把缺证据当成立）。
//!
//! 这里不读取 `TraitTable::satisfies` 的布尔结果：后者无法区分未知与判伪，且把
//! `MonoType::Enum` 无条件视为满足。TaskSafe 使用本文件这一份结构递归实现。
//! 闭包环境不由 `MonoType::Fn` 携带，因此函数值默认返回 `Unproven`；D1 的
//! 类型化捕获环境应把每个环境字段逐一交给本入口，而不是猜函数类型已经安全。

use crate::ast::Quantity;
use crate::frontend::core::sema::environment::{SumVariantDef, TypeEnvironment};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::{MonoType, TaskSafeContract, TaskSafeOwner};
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};
use crate::util::span::Span;

/// 防失控闸；超限只报未知，不判安全。
const MAX_TASK_SAFE_DEPTH: usize = 64;

/// 前端 TaskSafe 能力判定的三态结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskSafeVerdict {
    /// 递归事实全部闭合，且必要的只读/同步契约已成立。
    Safe,
    /// 已证明其中存在不满足 TaskSafe 的值。
    Unsafe { reason: String },
    /// 缺少证明事实（未知类型、未闭合类型变量、借用/闭包环境或递归环）。
    Unproven { reason: String },
}

pub(super) fn is_task_safe_bound(bound: &MonoType) -> bool {
    matches!(bound, MonoType::TypeRef(n) if n.module().is_empty() && n.bare() == "TaskSafe")
}

impl TaskSafeVerdict {
    /// 保留确定违反与证明缺失的区别，不走布尔 trait 查询。
    pub(super) fn diagnostic(
        &self,
        ty: &MonoType,
        span: Span,
    ) -> Option<Diagnostic> {
        match self {
            Self::Safe => None,
            Self::Unsafe { .. } => Some(
                ErrorCodeDefinition::trait_bound_not_satisfied(&ty.type_name(), "TaskSafe")
                    .at(span)
                    .build(),
            ),
            Self::Unproven { reason } => Some(
                ErrorCodeDefinition::unproven_general(&format!("{ty}: TaskSafe"), reason)
                    .at(span)
                    .build(),
            ),
        }
    }
}

/// 对单份类型事实作 TaskSafe 三态判定。
///
/// 递归只看可证明事实：原语与 String/Bytes；Struct 字段、Tuple 元素、Enum/和类型
/// 变体载荷；std.ownership 的 LocalShared/local Weak 明确判 Unsafe；AtomicShared
/// 先验证载荷 TaskSafe，再要求载荷具有只读或同步访问事实（当前仅标量原语、
/// String/Bytes、全只读 Tuple/Enum 与已证明安全的原子句柄提供该事实，nominal
/// Struct 的访问契约尚无前端表示，返回 Unproven）。未定 TypeRef/TypeVar、Fn/DepFn、
/// 作用域借用、外部句柄等都返回 Unproven，不得由调用方当 Safe 使用。
pub fn check_task_safe(
    ty: &MonoType,
    env: &TypeEnvironment,
) -> TaskSafeVerdict {
    check_with_bounds(ty, env, &[])
}

/// 声明中的类型参数遮蔽同名全局类型；TaskSafe 约束不蕴含只读访问。
struct ProofContext<'a> {
    parameters: &'a [(String, Vec<MonoType>)],
    visiting: Vec<Nominal>,
}

pub(super) fn check_with_bounds(
    ty: &MonoType,
    env: &TypeEnvironment,
    parameters: &[(String, Vec<MonoType>)],
) -> TaskSafeVerdict {
    let mut context = ProofContext {
        parameters,
        visiting: Vec::new(),
    };
    check_in_mode(ty, env, "$", 0, &mut context, Evidence::TaskSafe)
}

/// 同一次递归既判 TaskSafe 又判 AtomicShared 载荷所需的只读访问。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Evidence {
    TaskSafe,
    ReadOnly,
}

fn safe() -> TaskSafeVerdict {
    TaskSafeVerdict::Safe
}

fn unsafe_at(
    path: &str,
    detail: impl Into<String>,
) -> TaskSafeVerdict {
    TaskSafeVerdict::Unsafe {
        reason: format!("{path}: {}", detail.into()),
    }
}

fn unproven_at(
    path: &str,
    detail: impl Into<String>,
) -> TaskSafeVerdict {
    TaskSafeVerdict::Unproven {
        reason: format!("{path}: {}", detail.into()),
    }
}

fn merge_verdict(
    left: TaskSafeVerdict,
    right: TaskSafeVerdict,
) -> TaskSafeVerdict {
    if matches!(&left, TaskSafeVerdict::Unsafe { .. }) {
        return left;
    }
    if matches!(&right, TaskSafeVerdict::Unsafe { .. }) {
        return right;
    }
    if matches!(&left, TaskSafeVerdict::Unproven { .. }) {
        return left;
    }
    right
}

/// 读取已解析类型头上的公开 TaskSafe 契约。
///
/// 裸名只经 TypeEnvironment 的唯一写名解析点恢复身份；本模块不维护共享类型
/// 名称清单，也不从字符串推断本地/原子/Weak 语义。
fn task_safe_contract_for<'a>(
    name: &Nominal,
    env: &'a TypeEnvironment,
) -> Option<&'a TaskSafeContract> {
    env.trait_table.task_safe_contract_for(name).or_else(|| {
        if !name.module().is_empty() {
            return None;
        }
        let resolved = env.resolve_written(name.bare())?;
        env.trait_table.task_safe_contract_for(&resolved)
    })
}

fn check_children<'a, I>(
    children: I,
    env: &TypeEnvironment,
    depth: usize,
    context: &mut ProofContext<'_>,
    evidence: Evidence,
) -> TaskSafeVerdict
where
    I: IntoIterator<Item = (String, &'a MonoType)>,
{
    let mut verdict = safe();
    for (path, child) in children {
        verdict = merge_verdict(
            verdict,
            check_in_mode(child, env, &path, depth + 1, context, evidence),
        );
        if matches!(verdict, TaskSafeVerdict::Unsafe { .. }) {
            break;
        }
    }
    verdict
}

fn check_in_mode(
    ty: &MonoType,
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    context: &mut ProofContext<'_>,
    evidence: Evidence,
) -> TaskSafeVerdict {
    if depth > MAX_TASK_SAFE_DEPTH {
        let detail = match evidence {
            Evidence::TaskSafe => "TaskSafe recursion exceeded the closed-fact depth limit",
            Evidence::ReadOnly => "read-only recursion exceeded the closed-fact depth limit",
        };
        return unproven_at(path, detail);
    }

    match ty {
        MonoType::Never
        | MonoType::Void
        | MonoType::Bool
        | MonoType::Int(_)
        | MonoType::Float(_)
        | MonoType::Char => safe(),

        MonoType::Literal { base_type, .. } => {
            check_in_mode(base_type, env, path, depth + 1, context, evidence)
        }
        MonoType::Refined { base, .. } => {
            check_in_mode(base, env, path, depth + 1, context, evidence)
        }

        MonoType::Struct(structure) => {
            if evidence == Evidence::ReadOnly {
                return unproven_at(
                    path,
                    "nominal record payload has no read-only or synchronized access fact",
                );
            }
            let tracked = !structure.identity.bare().is_empty();
            if tracked && context.visiting.iter().any(|seen| seen == &structure.identity) {
                return unproven_at(
                    path,
                    format!(
                        "recursive nominal type {} has no closed TaskSafe fixed-point fact",
                        structure.identity.project()
                    ),
                );
            }
            if tracked {
                context.visiting.push(structure.identity.clone());
            }
            let fields = structure.instantiated_fields();
            let verdict = check_children(
                fields
                    .iter()
                    .filter(|field| field.quantity != Some(Quantity::Zero))
                    .map(|field| (format!("{path}.{}", field.name), &field.ty)),
                env,
                depth,
                context,
                Evidence::TaskSafe,
            );
            if tracked {
                context.visiting.pop();
            }
            verdict
        }

        MonoType::Enum(enum_type) => match env.sum_type_by_nominal(&enum_type.name) {
            Some(variants) => check_sum_type(
                &SumTypeCheck {
                    name: &enum_type.name,
                    args: &[],
                    variants,
                },
                env,
                path,
                depth,
                context,
                evidence,
            ),
            None => unproven_at(
                path,
                format!(
                    "enum {} has no registered variant payload facts",
                    enum_type.name.project()
                ),
            ),
        },

        MonoType::Generic { name, args } => {
            check_generic(name, args, env, path, depth, context, evidence)
        }

        MonoType::TypeRef(name) => {
            if name.module().is_empty() {
                if let Some((_, bounds)) = context.parameters.iter().rev().find(|(param, _)| param == name.bare()) {
                    return if evidence == Evidence::TaskSafe && bounds.iter().any(is_task_safe_bound) {
                        safe()
                    } else {
                        unproven_at(path, format!("type parameter {} lacks the required capability", name.bare()))
                    };
                }
                if let Some(builtin) = MonoType::from_builtin_name(name.bare()) {
                    return check_in_mode(&builtin, env, path, depth + 1, context, evidence);
                }
            }
            match env.get_type_by_nominal(name) {
                Some(poly) => {
                    check_in_mode(&poly.body, env, path, depth + 1, context, evidence)
                }
                None => unproven_at(
                    path,
                    format!("unresolved type {} has no TaskSafe fact", name.project()),
                ),
            }
        }

        MonoType::Union(types) | MonoType::Intersection(types) => check_children(
            types
                .iter()
                .enumerate()
                .map(|(index, item)| (format!("{path}[{index}]"), item)),
            env,
            depth,
            context,
            evidence,
        ),

        MonoType::Ref { .. } => unproven_at(
            path,
            "scope borrows require RFC-009a liveness and TaskScope evidence",
        ),
        MonoType::Fn { .. } | MonoType::DepFn { .. } => unproven_at(
            path,
            "closure environment is not represented by MonoType::Fn; pass each captured field to TaskSafe",
        ),
        MonoType::TypeVar(_) => unproven_at(path, "unresolved type variable has no TaskSafe fact"),
        MonoType::AssocType { .. }
        | MonoType::MetaType { .. }
        | MonoType::LibraryRef { .. }
        | MonoType::ExternRef { .. } => {
            unproven_at(path, "type form has no closed TaskSafe fact")
        }
    }
}

fn check_generic(
    name: &Nominal,
    args: &[MonoType],
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    context: &mut ProofContext<'_>,
    evidence: Evidence,
) -> TaskSafeVerdict {
    if name.module().is_empty() {
        match name.bare() {
            "String" | "Bytes" if args.is_empty() => return safe(),
            "Tuple" => {
                return check_children(
                    args.iter()
                        .enumerate()
                        .map(|(index, item)| (format!("{path}[{index}]"), item)),
                    env,
                    depth,
                    context,
                    evidence,
                );
            }
            _ => {}
        }
    }

    if let Some(contract) = task_safe_contract_for(name, env) {
        return check_task_safe_contract(contract, args, env, path, depth, context, evidence);
    }

    if let Some(variants) = env.sum_type_by_nominal(name) {
        return check_sum_type(
            &SumTypeCheck {
                name,
                args,
                variants,
            },
            env,
            path,
            depth,
            context,
            evidence,
        );
    }

    if evidence == Evidence::TaskSafe {
        if let Some(def) = env.generic_type_def_by_nominal(name) {
            let total_args = def.type_param_names.len() + def.poly.const_binders.len();
            if args.len() != total_args {
                return unproven_at(
                    path,
                    format!(
                        "generic type {} expects {total_args} arguments for TaskSafe derivation, got {}",
                        name.project(),
                        args.len()
                    ),
                );
            }
            let type_args = &args[..def.type_param_names.len()];
            let body = TypeEnvironment::replace_type_params(
                &def.poly.body,
                &def.type_param_names,
                type_args,
            );
            return check_in_mode(&body, env, path, depth + 1, context, Evidence::TaskSafe);
        }

        if args.is_empty() {
            if let Some(poly) = env.get_type_by_nominal(name) {
                return check_in_mode(
                    &poly.body,
                    env,
                    path,
                    depth + 1,
                    context,
                    Evidence::TaskSafe,
                );
            }
        }
    }

    let detail = match evidence {
        Evidence::TaskSafe => "generic type has no registered TaskSafe derivation fact",
        Evidence::ReadOnly => "type has no read-only or synchronized access fact",
    };
    unproven_at(path, format!("{detail}: {}", name.project()))
}

fn check_task_safe_contract(
    contract: &TaskSafeContract,
    args: &[MonoType],
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    context: &mut ProofContext<'_>,
    evidence: Evidence,
) -> TaskSafeVerdict {
    match (contract, evidence) {
        (TaskSafeContract::Isolated { arity }, Evidence::TaskSafe) if args.len() == *arity => {
            check_children(
                args.iter()
                    .enumerate()
                    .map(|(i, ty)| (format!("{path}[{i}]"), ty)),
                env,
                depth,
                context,
                Evidence::TaskSafe,
            )
        }
        (TaskSafeContract::Isolated { .. }, _) => unproven_at(
            path,
            "an isolation contract needs all payload types and does not prove shared read access",
        ),
        (TaskSafeContract::LocalOnly, _) => unsafe_at(
            path,
            "registered local-only handle cannot cross a task boundary",
        ),
        (TaskSafeContract::AtomicShared { .. }, Evidence::ReadOnly) => safe(),
        (TaskSafeContract::AtomicShared { access }, Evidence::TaskSafe) => {
            check_atomic_shared(args, *access, env, path, depth, context)
        }
        (TaskSafeContract::Weak { owner }, Evidence::TaskSafe) => {
            check_weak(args, *owner, env, path, depth, context)
        }
        (TaskSafeContract::Weak { .. }, Evidence::ReadOnly) => unproven_at(
            path,
            "registered weak-handle contract has no direct read-only payload fact",
        ),
    }
}

fn check_atomic_shared(
    args: &[MonoType],
    access: crate::frontend::core::types::TaskSafeAccess,
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    context: &mut ProofContext<'_>,
) -> TaskSafeVerdict {
    if args.len() != 1 {
        return unproven_at(
            path,
            format!(
                "AtomicShared expects exactly one type argument for TaskSafe, got {}",
                args.len()
            ),
        );
    }
    let payload = &args[0];
    let payload_verdict = check_in_mode(
        payload,
        env,
        &format!("{path}.payload"),
        depth + 1,
        context,
        Evidence::TaskSafe,
    );
    if !matches!(payload_verdict, TaskSafeVerdict::Safe) {
        return payload_verdict;
    }

    let access_verdict = match access {
        crate::frontend::core::types::TaskSafeAccess::ReadOnly => check_in_mode(
            payload,
            env,
            &format!("{path}.access"),
            depth + 1,
            &mut ProofContext {
                parameters: context.parameters,
                visiting: Vec::new(),
            },
            Evidence::ReadOnly,
        ),
    };
    match access_verdict {
        TaskSafeVerdict::Safe => safe(),
        TaskSafeVerdict::Unsafe { reason } => TaskSafeVerdict::Unsafe { reason },
        TaskSafeVerdict::Unproven { reason } => unproven_at(
            path,
            format!("AtomicShared payload lacks a read-only or synchronized access fact: {reason}"),
        ),
    }
}

fn check_weak(
    args: &[MonoType],
    owner: TaskSafeOwner,
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    context: &mut ProofContext<'_>,
) -> TaskSafeVerdict {
    if args.len() != 1 {
        return unproven_at(
            path,
            format!(
                "Weak expects exactly one type argument for TaskSafe, got {}",
                args.len()
            ),
        );
    }
    let target = &args[0];
    let Some(target_contract) = target_contract(target, env) else {
        return unproven_at(path, "weak target has no registered owner contract");
    };
    match (owner, target_contract) {
        (TaskSafeOwner::AtomicShared, TaskSafeContract::AtomicShared { .. }) => check_in_mode(
            target,
            env,
            &format!("{path}.weak_target"),
            depth + 1,
            context,
            Evidence::TaskSafe,
        ),
        (TaskSafeOwner::AtomicShared, TaskSafeContract::LocalOnly) => unsafe_at(
            path,
            "weak target's registered owner contract is local-only",
        ),
        _ => unproven_at(
            path,
            "weak target does not satisfy its registered owner contract",
        ),
    }
}

fn target_contract<'a>(
    target: &MonoType,
    env: &'a TypeEnvironment,
) -> Option<&'a TaskSafeContract> {
    let MonoType::Generic { name, .. } = target else {
        return None;
    };
    task_safe_contract_for(name, env)
}

/// 一次和类型判定的已解析名义头、具体实参及声明变体。
struct SumTypeCheck<'a> {
    name: &'a Nominal,
    args: &'a [MonoType],
    variants: &'a [SumVariantDef],
}

fn check_sum_type(
    check: &SumTypeCheck<'_>,
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    context: &mut ProofContext<'_>,
    evidence: Evidence,
) -> TaskSafeVerdict {
    let name = check.name;
    let args = check.args;
    let variants = check.variants;
    let declared = env.generic_type_def_by_nominal(name);
    if let Some(def) = declared {
        let total_args = def.type_param_names.len() + def.poly.const_binders.len();
        if args.len() != total_args {
            return unproven_at(
                path,
                format!(
                    "sum type {} expects {total_args} arguments for TaskSafe derivation, got {}",
                    name.project(),
                    args.len()
                ),
            );
        }
    }
    let tracked = !name.bare().is_empty();
    if tracked && context.visiting.iter().any(|seen| seen == name) {
        return unproven_at(
            path,
            format!(
                "recursive sum type {} has no closed TaskSafe fixed-point fact",
                name.project()
            ),
        );
    }
    if tracked {
        context.visiting.push(name.clone());
    }

    let param_names = declared
        .map(|def| def.type_param_names.as_slice())
        .unwrap_or(&[]);
    let mut verdict = safe();
    'variants: for variant in variants {
        for (index, param) in variant.params.iter().enumerate() {
            let concrete = TypeEnvironment::replace_type_params(param, param_names, args);
            verdict = merge_verdict(
                verdict,
                check_in_mode(
                    &concrete,
                    env,
                    &format!("{path}.{}[{index}]", variant.name),
                    depth + 1,
                    context,
                    evidence,
                ),
            );
            if matches!(verdict, TaskSafeVerdict::Unsafe { .. }) {
                break 'variants;
            }
        }
    }

    if tracked {
        context.visiting.pop();
    }
    verdict
}
