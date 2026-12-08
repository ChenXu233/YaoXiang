//! 归约与定义相等（A-03）
//!
//! 定义相等由 β、δ、ι、η 与证明无关生成（RFC-011c §5.4）：
//!
//! - β：lambda 应用；
//! - δ：展开 transparent 定义；
//! - ι：递归子作用于构造子；
//! - η：函数外延；
//! - 证明无关：同一 Proof 读数类型的任意两项定义相等（TypeLevel 排除在外）。
//!
//! 归约是无类型的项操作；只有证明无关需要重新推断类型，因此 [`is_defeq`] 收上下文。

use std::rc::Rc;

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::signature::{ConstDecl, Transparency};
use crate::middle::dep_core::term::{Recursor, Space, Term};

/// 归约/相等递归的深度上限；超过即保守失败（定义相等判否，归约报燃料耗尽）。
const MAX_REDUCE_DEPTH: u32 = 4096;

/// 弱头正规形（WHNF）。
pub fn whnf(
    kernel: &Kernel<'_>,
    term: &Term,
) -> Result<Term, CheckError> {
    whnf_at(kernel, term, 0)
}

fn whnf_at(
    kernel: &Kernel<'_>,
    term: &Term,
    depth: u32,
) -> Result<Term, CheckError> {
    if depth > MAX_REDUCE_DEPTH {
        return Err(CheckError::FuelExhausted);
    }
    let mut current = term.clone();
    loop {
        kernel.burn()?;
        match current {
            Term::App(function, argument) => {
                let head = whnf_at(kernel, &function, depth + 1)?;
                match head {
                    Term::Lam(_, _, body) => {
                        current = Term::subst_top(&body, &argument);
                    }
                    head => return Ok(Term::App(Rc::new(head), argument)),
                }
            }
            Term::Const(id) => match kernel.signature().const_decl(&id) {
                Some(ConstDecl::Definition {
                    body,
                    transparency: Transparency::Transparent,
                    ..
                }) => {
                    current = body.clone();
                }
                _ => return Ok(Term::Const(id)),
            },
            Term::Proj(record, field) => {
                let reduced = whnf_at(kernel, &record, depth + 1)?;
                match reduced {
                    Term::Record(fields) if field < fields.len() => {
                        current = fields[field].value.clone();
                    }
                    reduced => return Ok(Term::Proj(Rc::new(reduced), field)),
                }
            }
            Term::Rec(recursor) => {
                let scrutinee = whnf_at(kernel, &recursor.scrutinee, depth + 1)?;
                match iota(kernel, &recursor, &scrutinee)? {
                    Some(reduced) => current = reduced,
                    None => {
                        return Ok(Term::Rec(Rc::new(Recursor {
                            family: recursor.family.clone(),
                            motive: recursor.motive.clone(),
                            cases: recursor.cases.clone(),
                            scrutinee,
                        })))
                    }
                }
            }
            other => return Ok(other),
        }
    }
}

/// ι 归约：递归子作用于构造子应用。
///
/// 返回 `None` 表示被消去项不是本族的构造子（保持中立）。
fn iota(
    kernel: &Kernel<'_>,
    recursor: &Recursor,
    scrutinee: &Term,
) -> Result<Option<Term>, CheckError> {
    let (head, arguments) = scrutinee.head_arguments();
    let Term::Const(ctor) = head else {
        return Ok(None);
    };
    let Some(family) = kernel.signature().ctor_of_family(ctor) else {
        return Ok(None);
    };
    if family != &recursor.family {
        return Ok(None);
    }
    let Some(inductive) = kernel.signature().inductive(family) else {
        return Ok(None);
    };
    let Some(index) = kernel.signature().ctor_index(ctor) else {
        return Ok(None);
    };
    let Some(declaration) = inductive.ctors.get(index) else {
        return Ok(None);
    };
    let Some(case) = recursor.cases.get(index) else {
        return Err(CheckError::RecursorShape {
            detail: format!("族 {} 的第 {} 个构造子没有对应 case", family, index),
        });
    };
    let binders = declaration.binders.len();
    let fields = declaration.fields.len();
    if arguments.len() != binders + fields {
        return Err(CheckError::RecursorShape {
            detail: format!(
                "构造子 {} 的应用有 {} 个实参，声明需要 {} 个",
                ctor,
                arguments.len(),
                binders + fields
            ),
        });
    }

    let mut applied = case.clone();
    for argument in &arguments {
        applied = Term::app(applied, (*argument).clone());
    }
    for (position, field_type) in declaration.field_types.iter().enumerate() {
        if is_family_application(field_type, family) {
            let induction_hypothesis = Term::rec(
                recursor.family.clone(),
                recursor.motive.clone(),
                recursor.cases.clone(),
                arguments[binders + position].clone(),
            );
            applied = Term::app(applied, induction_hypothesis);
        }
    }
    Ok(Some(applied))
}

/// 项是否是指定族的应用。
pub fn is_family_application(
    term: &Term,
    family: &crate::middle::dep_core::term::ConstId,
) -> bool {
    matches!(term.head_arguments().0, Term::Const(id) if id == family)
}

/// 强正规化（测试与索引统一用；内核主要用 WHNF）。
pub fn normalize(
    kernel: &Kernel<'_>,
    term: &Term,
) -> Result<Term, CheckError> {
    normalize_at(kernel, term, 0)
}

fn normalize_at(
    kernel: &Kernel<'_>,
    term: &Term,
    depth: u32,
) -> Result<Term, CheckError> {
    if depth > MAX_REDUCE_DEPTH {
        return Err(CheckError::FuelExhausted);
    }
    kernel.burn()?;
    let reduced = whnf_at(kernel, term, depth + 1)?;
    match reduced {
        Term::Pi(binder, domain, codomain) => Ok(Term::Pi(
            binder,
            Rc::new(normalize_at(kernel, &domain, depth + 1)?),
            Rc::new(normalize_at(kernel, &codomain, depth + 1)?),
        )),
        Term::Lam(binder, domain, body) => Ok(Term::Lam(
            binder,
            Rc::new(normalize_at(kernel, &domain, depth + 1)?),
            Rc::new(normalize_at(kernel, &body, depth + 1)?),
        )),
        Term::App(function, argument) => Ok(Term::app(
            normalize_at(kernel, &function, depth + 1)?,
            normalize_at(kernel, &argument, depth + 1)?,
        )),
        Term::RecordType(fields) => {
            let mut normalized = Vec::with_capacity(fields.len());
            for field in fields {
                normalized.push(crate::middle::dep_core::term::FieldType {
                    name: field.name,
                    ty: normalize_at(kernel, &field.ty, depth + 1)?,
                });
            }
            Ok(Term::RecordType(normalized))
        }
        Term::Record(fields) => {
            let mut normalized = Vec::with_capacity(fields.len());
            for field in fields {
                normalized.push(crate::middle::dep_core::term::FieldValue {
                    name: field.name,
                    value: normalize_at(kernel, &field.value, depth + 1)?,
                });
            }
            Ok(Term::Record(normalized))
        }
        Term::Proj(record, field) => {
            Ok(Term::proj(normalize_at(kernel, &record, depth + 1)?, field))
        }
        Term::Rec(recursor) => {
            let mut cases = Vec::with_capacity(recursor.cases.len());
            for case in &recursor.cases {
                cases.push(normalize_at(kernel, case, depth + 1)?);
            }
            Ok(Term::rec(
                recursor.family.clone(),
                normalize_at(kernel, &recursor.motive, depth + 1)?,
                cases,
                normalize_at(kernel, &recursor.scrutinee, depth + 1)?,
            ))
        }
        other => Ok(other),
    }
}

/// 定义相等（β/δ/ι/η/证明无关）。
pub fn is_defeq(
    kernel: &Kernel<'_>,
    context: &Context,
    left: &Term,
    right: &Term,
) -> Result<bool, CheckError> {
    defeq_at(kernel, context, left, right, 0)
}

fn defeq_at(
    kernel: &Kernel<'_>,
    context: &Context,
    left: &Term,
    right: &Term,
    depth: u32,
) -> Result<bool, CheckError> {
    if depth > MAX_REDUCE_DEPTH {
        // 深度上限只为防栈溢出；判否是保守的（不引入错误的相等）。
        return Ok(false);
    }
    kernel.burn()?;
    if left == right {
        return Ok(true);
    }
    let left_reduced = whnf_at(kernel, left, depth + 1)?;
    let right_reduced = whnf_at(kernel, right, depth + 1)?;
    if left_reduced == right_reduced {
        return Ok(true);
    }
    match (&left_reduced, &right_reduced) {
        (Term::Sort(left), Term::Sort(right)) => Ok(left == right),
        (Term::Pi(_, left_domain, left_codomain), Term::Pi(_, right_domain, right_codomain)) => {
            if !defeq_at(kernel, context, left_domain, right_domain, depth + 1)? {
                return Ok(false);
            }
            let inner = context.push_binder(
                &crate::middle::dep_core::term::Binder::anonymous(),
                (**left_domain).clone(),
            );
            defeq_at(kernel, &inner, left_codomain, right_codomain, depth + 1)
        }
        (Term::Lam(_, left_domain, left_body), Term::Lam(_, right_domain, right_body)) => {
            if !defeq_at(kernel, context, left_domain, right_domain, depth + 1)? {
                return Ok(false);
            }
            let inner = context.push_binder(
                &crate::middle::dep_core::term::Binder::anonymous(),
                (**left_domain).clone(),
            );
            defeq_at(kernel, &inner, left_body, right_body, depth + 1)
        }
        (Term::Lam(_, domain, body), _) => {
            let inner = context.push_binder(
                &crate::middle::dep_core::term::Binder::anonymous(),
                (**domain).clone(),
            );
            let applied = Term::app(right.shift(0, 1), Term::var(0));
            defeq_at(kernel, &inner, body, &applied, depth + 1)
        }
        (_, Term::Lam(_, domain, body)) => {
            let inner = context.push_binder(
                &crate::middle::dep_core::term::Binder::anonymous(),
                (**domain).clone(),
            );
            let applied = Term::app(left.shift(0, 1), Term::var(0));
            defeq_at(kernel, &inner, &applied, body, depth + 1)
        }
        (Term::App(left_function, left_argument), Term::App(right_function, right_argument)) => Ok(
            defeq_at(kernel, context, left_function, right_function, depth + 1)?
                && defeq_at(kernel, context, left_argument, right_argument, depth + 1)?,
        ),
        (Term::RecordType(left_fields), Term::RecordType(right_fields)) => {
            if left_fields.len() != right_fields.len() {
                return Ok(false);
            }
            let mut inner = context.clone();
            for (left_field, right_field) in left_fields.iter().zip(right_fields.iter()) {
                if left_field.name != right_field.name {
                    return Ok(false);
                }
                if !defeq_at(kernel, &inner, &left_field.ty, &right_field.ty, depth + 1)? {
                    return Ok(false);
                }
                inner = inner.push(left_field.name.clone(), left_field.ty.clone(), false);
            }
            Ok(true)
        }
        (Term::Record(left_fields), Term::Record(right_fields)) => {
            if left_fields.len() != right_fields.len() {
                return Ok(false);
            }
            for (left_field, right_field) in left_fields.iter().zip(right_fields.iter()) {
                if left_field.name != right_field.name
                    || !defeq_at(
                        kernel,
                        context,
                        &left_field.value,
                        &right_field.value,
                        depth + 1,
                    )?
                {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (Term::Proj(left_record, left_field), Term::Proj(right_record, right_field)) => {
            Ok(left_field == right_field
                && defeq_at(kernel, context, left_record, right_record, depth + 1)?)
        }
        (Term::Rec(left), Term::Rec(right)) => Ok(left.family == right.family
            && defeq_at(kernel, context, &left.motive, &right.motive, depth + 1)?
            && left.cases.len() == right.cases.len()
            && left
                .cases
                .iter()
                .zip(right.cases.iter())
                .all(|(l, r)| defeq_at(kernel, context, l, r, depth + 1).unwrap_or(false))
            && defeq_at(
                kernel,
                context,
                &left.scrutinee,
                &right.scrutinee,
                depth + 1,
            )?),
        (Term::Var(left), Term::Var(right)) => {
            if left == right {
                Ok(true)
            } else {
                proof_irrelevance(kernel, context, &left_reduced, &right_reduced, depth)
            }
        }
        (Term::Const(left), Term::Const(right)) => {
            if left == right {
                Ok(true)
            } else {
                proof_irrelevance(kernel, context, &left_reduced, &right_reduced, depth)
            }
        }
        (Term::Meta(left), Term::Meta(right)) => Ok(left == right),
        (Term::Meta(_), _) | (_, Term::Meta(_)) => Ok(false),
        _ => proof_irrelevance(kernel, context, &left_reduced, &right_reduced, depth),
    }
}

/// 证明无关：同一 Proof 读数类型的任意两项定义相等。
fn proof_irrelevance(
    kernel: &Kernel<'_>,
    context: &Context,
    left: &Term,
    right: &Term,
    depth: u32,
) -> Result<bool, CheckError> {
    if matches!(
        left,
        Term::Sort(_) | Term::Pi(_, _, _) | Term::Lam(_, _, _) | Term::RecordType(_)
    ) || matches!(
        right,
        Term::Sort(_) | Term::Pi(_, _, _) | Term::Lam(_, _, _) | Term::RecordType(_)
    ) {
        return Ok(false);
    }
    let left_type = match kernel.infer(context, left) {
        Ok(ty) => ty,
        Err(_) => return Ok(false),
    };
    if kernel.space_of(context, &left_type)? != Some(Space::Proof) {
        return Ok(false);
    }
    let right_type = match kernel.infer(context, right) {
        Ok(ty) => ty,
        Err(_) => return Ok(false),
    };
    defeq_at(kernel, context, &left_type, &right_type, depth + 1)
}
