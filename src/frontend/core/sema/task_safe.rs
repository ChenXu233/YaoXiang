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

use std::collections::HashSet;

use crate::ast::Quantity;
use crate::frontend::core::sema::environment::{GenericTypeDef, SumVariantDef, TypeEnvironment};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::MonoType;

const OWNERSHIP_MODULE: &str = "std.ownership";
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
    let mut visiting = Vec::new();
    check_in_mode(ty, env, "$", 0, &mut visiting, Evidence::TaskSafe)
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

fn is_ownership_type(
    name: &Nominal,
    bare: &str,
) -> bool {
    name.module() == OWNERSHIP_MODULE && name.bare() == bare
}

/// `T: TaskSafe` 的规范约束形状（普通绑定或空实参泛型形态）。
pub(super) fn is_task_safe_bound(bound: &MonoType) -> bool {
    let name = match bound {
        MonoType::TypeRef(name) => name,
        MonoType::Generic { name, args } if args.is_empty() => name,
        _ => return false,
    };
    name.module().is_empty() && name.bare() == "TaskSafe"
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WeakTargetKind {
    Local,
    Atomic,
    Unproven,
}

fn weak_target_kind(
    ty: &MonoType,
    env: &TypeEnvironment,
) -> WeakTargetKind {
    let mut seen = HashSet::new();
    weak_target_kind_inner(ty, env, &mut seen)
}

fn weak_target_kind_inner(
    ty: &MonoType,
    env: &TypeEnvironment,
    seen: &mut HashSet<Nominal>,
) -> WeakTargetKind {
    match ty {
        MonoType::TypeRef(name) => {
            if !seen.insert(name.clone()) {
                return WeakTargetKind::Unproven;
            }
            if name.module().is_empty() {
                if let Some(builtin) = MonoType::from_builtin_name(name.bare()) {
                    return weak_target_kind_inner(&builtin, env, seen);
                }
            }
            match env.get_type_by_nominal(name) {
                Some(poly) => weak_target_kind_inner(&poly.body, env, seen),
                None => WeakTargetKind::Unproven,
            }
        }
        MonoType::Generic { name, .. } if is_ownership_type(name, "LocalShared") => {
            WeakTargetKind::Local
        }
        MonoType::Generic { name, .. } if is_ownership_type(name, "AtomicShared") => {
            WeakTargetKind::Atomic
        }
        MonoType::Generic { name, args } if is_ownership_type(name, "Weak") => args
            .first()
            .map(|target| weak_target_kind_inner(target, env, seen))
            .unwrap_or(WeakTargetKind::Unproven),
        _ => WeakTargetKind::Unproven,
    }
}

fn check_children<'a, I>(
    children: I,
    env: &TypeEnvironment,
    depth: usize,
    visiting: &mut Vec<Nominal>,
    evidence: Evidence,
) -> TaskSafeVerdict
where
    I: IntoIterator<Item = (String, &'a MonoType)>,
{
    let mut verdict = safe();
    for (path, child) in children {
        verdict = merge_verdict(
            verdict,
            check_in_mode(child, env, &path, depth + 1, visiting, evidence),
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
    visiting: &mut Vec<Nominal>,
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
            check_in_mode(base_type, env, path, depth + 1, visiting, evidence)
        }
        MonoType::Refined { base, .. } => {
            check_in_mode(base, env, path, depth + 1, visiting, evidence)
        }

        MonoType::Struct(structure) => {
            if evidence == Evidence::ReadOnly {
                return unproven_at(
                    path,
                    "nominal record payload has no read-only or synchronized access fact",
                );
            }
            if let Some(def) = env.generic_type_def_by_nominal(&structure.identity) {
                let bounds = check_declared_task_safe_bounds(
                    def,
                    &structure.args,
                    env,
                    path,
                    depth,
                    visiting,
                );
                if !matches!(bounds, TaskSafeVerdict::Safe) {
                    return bounds;
                }
            }
            let tracked = !structure.identity.bare().is_empty();
            if tracked && visiting.iter().any(|seen| seen == &structure.identity) {
                return unproven_at(
                    path,
                    format!(
                        "recursive nominal type {} has no closed TaskSafe fixed-point fact",
                        structure.identity.project()
                    ),
                );
            }
            if tracked {
                visiting.push(structure.identity.clone());
            }
            let fields = structure.instantiated_fields();
            let verdict = check_children(
                fields
                    .iter()
                    .filter(|field| field.quantity != Some(Quantity::Zero))
                    .map(|field| (format!("{path}.{}", field.name), &field.ty)),
                env,
                depth,
                visiting,
                Evidence::TaskSafe,
            );
            if tracked {
                visiting.pop();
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
                visiting,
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
            check_generic(name, args, env, path, depth, visiting, evidence)
        }

        MonoType::TypeRef(name) => {
            if name.module().is_empty() {
                if let Some(builtin) = MonoType::from_builtin_name(name.bare()) {
                    return check_in_mode(&builtin, env, path, depth + 1, visiting, evidence);
                }
            }
            match env.get_type_by_nominal(name) {
                Some(poly) => {
                    check_in_mode(&poly.body, env, path, depth + 1, visiting, evidence)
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
            visiting,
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

/// 逐个验证声明中的 TaskSafe 约束：Safe 继续、Unsafe/Unproven 直接传播。
/// 其他约束由既有数据类型诊断负责，不在这里重实现。
fn check_declared_task_safe_bounds(
    def: &GenericTypeDef,
    args: &[MonoType],
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    visiting: &mut Vec<Nominal>,
) -> TaskSafeVerdict {
    for (index, bounds) in def.type_param_bounds.iter().enumerate() {
        let Some(arg) = args.get(index) else {
            break;
        };
        for bound in bounds {
            if !is_task_safe_bound(bound) {
                continue;
            }
            let verdict = check_in_mode(
                arg,
                env,
                &format!("{path}.type_arg[{index}]"),
                depth + 1,
                visiting,
                Evidence::TaskSafe,
            );
            if !matches!(verdict, TaskSafeVerdict::Safe) {
                return verdict;
            }
        }
    }
    safe()
}

fn check_generic(
    name: &Nominal,
    args: &[MonoType],
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    visiting: &mut Vec<Nominal>,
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
                    visiting,
                    evidence,
                );
            }
            _ => {}
        }
    }

    if name.module() == OWNERSHIP_MODULE {
        match name.bare() {
            "LocalShared" => {
                return unsafe_at(
                    path,
                    "std.ownership.LocalShared is local-only and cannot cross a task boundary",
                );
            }
            "AtomicShared" | "Weak" if evidence == Evidence::ReadOnly => {
                // The payload already passed the TaskSafe check; reusing the same
                // entry keeps the atomic/read-only policy in one implementation.
                return check_in_mode(
                    &MonoType::Generic {
                        name: name.clone(),
                        args: args.to_vec(),
                    },
                    env,
                    path,
                    depth + 1,
                    &mut Vec::new(),
                    Evidence::TaskSafe,
                );
            }
            "AtomicShared" => return check_atomic_shared(args, env, path, depth, visiting),
            "Weak" => return check_weak(args, env, path, depth, visiting),
            _ => {}
        }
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
            visiting,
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
            let bounds = check_declared_task_safe_bounds(def, args, env, path, depth, visiting);
            if !matches!(bounds, TaskSafeVerdict::Safe) {
                return bounds;
            }
            return match TypeEnvironment::instantiate_generic_type(def, args) {
                Ok(instantiated) => check_in_mode(
                    &instantiated.ty,
                    env,
                    path,
                    depth + 1,
                    visiting,
                    Evidence::TaskSafe,
                ),
                Err(_) => unproven_at(
                    path,
                    format!(
                        "generic type {} could not be instantiated for TaskSafe proof",
                        name.project()
                    ),
                ),
            };
        }

        if args.is_empty() {
            if let Some(poly) = env.get_type_by_nominal(name) {
                return check_in_mode(
                    &poly.body,
                    env,
                    path,
                    depth + 1,
                    visiting,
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

fn check_atomic_shared(
    args: &[MonoType],
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    visiting: &mut Vec<Nominal>,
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
        visiting,
        Evidence::TaskSafe,
    );
    if !matches!(payload_verdict, TaskSafeVerdict::Safe) {
        return payload_verdict;
    }

    let access_verdict = check_in_mode(
        payload,
        env,
        &format!("{path}.access"),
        depth + 1,
        &mut Vec::new(),
        Evidence::ReadOnly,
    );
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
    env: &TypeEnvironment,
    path: &str,
    depth: usize,
    visiting: &mut Vec<Nominal>,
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
    match weak_target_kind(target, env) {
        WeakTargetKind::Local => unsafe_at(
            path,
            "Weak pointing at LocalShared is local-only and cannot cross a task boundary",
        ),
        WeakTargetKind::Atomic => check_in_mode(
            target,
            env,
            &format!("{path}.weak_target"),
            depth + 1,
            visiting,
            Evidence::TaskSafe,
        ),
        WeakTargetKind::Unproven => unproven_at(
            path,
            "Weak target has no public TaskSafe owner contract; cannot guess from the pointer alone",
        ),
    }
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
    visiting: &mut Vec<Nominal>,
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
        let bounds = check_declared_task_safe_bounds(def, args, env, path, depth, visiting);
        if !matches!(bounds, TaskSafeVerdict::Safe) {
            return bounds;
        }
    }
    let tracked = !name.bare().is_empty();
    if tracked && visiting.iter().any(|seen| seen == name) {
        return unproven_at(
            path,
            format!(
                "recursive sum type {} has no closed TaskSafe fixed-point fact",
                name.project()
            ),
        );
    }
    if tracked {
        visiting.push(name.clone());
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
                    visiting,
                    evidence,
                ),
            );
            if matches!(verdict, TaskSafeVerdict::Unsafe { .. }) {
                break 'variants;
            }
        }
    }

    if tracked {
        visiting.pop();
    }
    verdict
}
