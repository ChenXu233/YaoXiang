//! 擦除：core → 运行期数据（A-08）
//!
//! RFC-011c §5.7 的擦除纪律：类型/宇宙/索引、证明项与 TypeLevel 项在运行期完全擦除；
//! 数据字段保留。擦除是 TCB-3：它只影响运行期行为，不影响内核的逻辑结论；空间未知
//! 时保守保留（保留多余数据只增加运行期开销，不丢数据）。
//!
//! v1 的擦除判据是结构判据：隐式绑定（类型参数、构造子的自由索引变量）与 Proof/
//! TypeLevel 空间的绑定/实参被擦除；普通数据参数保留。基于使用分析的 q 读数留给
//! 代码生成轮（RFC-011c §5.6 的 q 修订）。

use std::rc::Rc;

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::reduce::whnf;
use crate::middle::dep_core::term::{Binder, ConstId, Space, Term};

/// 擦除后的记录字段。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ErasedField {
    /// 字段名（诊断用；运行期按序号）。
    pub name: String,
    /// 字段值。
    pub value: ErasedTerm,
}

/// 擦除后的递归子应用。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ErasedRecursor {
    /// 族。
    pub family: ConstId,
    /// 每个构造子一个 case（已擦除）。
    pub cases: Vec<ErasedTerm>,
    /// 被消去项（已擦除）。
    pub scrutinee: ErasedTerm,
}

/// 擦除后的项：只含运行期数据。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ErasedTerm {
    /// de Bruijn 变量。
    Var(u32),
    /// 全局常量。
    Const(ConstId),
    /// 函数（类型注解已去掉）。
    Lam(Binder, Rc<ErasedTerm>),
    /// 应用。
    App(Rc<ErasedTerm>, Rc<ErasedTerm>),
    /// 记录值（证明/类型级字段已去掉）。
    Record(Vec<ErasedField>),
    /// 字段投影；序号是擦除后记录里的位置。
    Proj(Rc<ErasedTerm>, usize),
    /// 递归子应用。
    Rec(Rc<ErasedRecursor>),
}

impl ErasedTerm {
    /// 自由变量个数下移一层（丢掉一个被擦除的绑定时用）。
    ///
    /// 返回 None 表示被丢掉的绑定仍被数据引用；这需要 q 使用分析，不能静默擦除。
    fn lower_free(self) -> Option<ErasedTerm> {
        self.lower_free_at(0)
    }

    fn lower_free_at(
        &self,
        depth: u32,
    ) -> Option<ErasedTerm> {
        match self {
            ErasedTerm::Var(index) => {
                if *index == depth {
                    None
                } else if *index > depth {
                    Some(ErasedTerm::Var(index - 1))
                } else {
                    Some(ErasedTerm::Var(*index))
                }
            }
            ErasedTerm::Const(id) => Some(ErasedTerm::Const(id.clone())),
            ErasedTerm::Lam(binder, body) => Some(ErasedTerm::Lam(
                binder.clone(),
                Rc::new(body.lower_free_at(depth + 1)?),
            )),
            ErasedTerm::App(function, argument) => Some(ErasedTerm::App(
                Rc::new(function.lower_free_at(depth)?),
                Rc::new(argument.lower_free_at(depth)?),
            )),
            ErasedTerm::Record(fields) => {
                let mut lowered = Vec::with_capacity(fields.len());
                for field in fields {
                    lowered.push(ErasedField {
                        name: field.name.clone(),
                        value: field.value.lower_free_at(depth)?,
                    });
                }
                Some(ErasedTerm::Record(lowered))
            }
            ErasedTerm::Proj(record, field) => Some(ErasedTerm::Proj(
                Rc::new(record.lower_free_at(depth)?),
                *field,
            )),
            ErasedTerm::Rec(recursor) => {
                let mut cases = Vec::with_capacity(recursor.cases.len());
                for case in &recursor.cases {
                    cases.push(case.lower_free_at(depth)?);
                }
                Some(ErasedTerm::Rec(Rc::new(ErasedRecursor {
                    family: recursor.family.clone(),
                    cases,
                    scrutinee: recursor.scrutinee.lower_free_at(depth)?,
                })))
            }
        }
    }
}

/// 擦除一个已知类型的项。
///
/// 返回 None 表示整个项在运行期不存在（证明/类型/宇宙/索引）。
pub fn erase(
    kernel: &Kernel<'_>,
    context: &Context,
    term: &Term,
    ty: &Term,
) -> Result<Option<ErasedTerm>, CheckError> {
    let space = kernel.space_of(context, ty)?;
    if matches!(space, Some(Space::Proof) | Some(Space::TypeLevel)) {
        return Ok(None);
    }
    erase_at(kernel, context, term, ty, 0)
}

fn erase_at(
    kernel: &Kernel<'_>,
    context: &Context,
    term: &Term,
    ty: &Term,
    depth: u32,
) -> Result<Option<ErasedTerm>, CheckError> {
    if depth > 4096 {
        return Err(CheckError::FuelExhausted);
    }
    match term {
        Term::Var(index) => Ok(Some(ErasedTerm::Var(*index))),
        Term::Const(name) => Ok(Some(ErasedTerm::Const(name.clone()))),
        Term::Sort(_) | Term::Pi(_, _, _) | Term::RecordType(_) => Ok(None),
        Term::Meta(id) => Err(CheckError::UnsolvedMetavariable { meta: *id }),
        Term::Lam(binder, domain, body) => {
            let reduced = whnf(kernel, ty)?;
            let Term::Pi(_, _, codomain) = reduced else {
                return Err(CheckError::ExpectedFunctionType {
                    expected: ty.clone(),
                });
            };
            let mut inner = context.clone();
            let binder = binder.clone();
            inner = inner.push_binder(&binder, (**domain).clone());
            let erased_body = erase_at(kernel, &inner, body, &codomain, depth + 1)?;
            if binder.is_implicit()
                || matches!(
                    kernel.space_of(context, domain)?,
                    Some(Space::Proof) | Some(Space::TypeLevel)
                )
            {
                return match erased_body {
                    Some(body) => match body.lower_free() {
                        Some(body) => Ok(Some(body)),
                        None => Err(CheckError::ErasureRestriction {
                            detail: "被擦除的绑定仍被运行期数据引用；需要 q 使用分析后才能擦除"
                                .to_string(),
                        }),
                    },
                    None => Ok(None),
                };
            }
            match erased_body {
                Some(body) => Ok(Some(ErasedTerm::Lam(binder, Rc::new(body)))),
                None => Ok(None),
            }
        }
        Term::App(function, argument) => {
            let function_ty = kernel.infer(context, function)?;
            let reduced = whnf(kernel, &function_ty)?;
            let Term::Pi(binder, domain, _codomain) = reduced else {
                return Err(CheckError::NotAFunction { found: function_ty });
            };
            let Some(erased_function) =
                erase_at(kernel, context, function, &function_ty, depth + 1)?
            else {
                return Ok(None);
            };
            let erased_argument = if binder.is_implicit()
                || matches!(
                    kernel.space_of(context, &domain)?,
                    Some(Space::Proof) | Some(Space::TypeLevel)
                ) {
                None
            } else {
                match erase_at(kernel, context, argument, &domain, depth + 1)? {
                    Some(value) => Some(value),
                    None => {
                        return Err(CheckError::TypeMismatch {
                            expected: (*domain).clone(),
                            found: (**argument).clone(),
                        })
                    }
                }
            };
            match erased_argument {
                Some(argument) => Ok(Some(ErasedTerm::App(
                    Rc::new(erased_function),
                    Rc::new(argument),
                ))),
                None => Ok(Some(erased_function)),
            }
        }
        Term::Record(values) => {
            let reduced = whnf(kernel, ty)?;
            let Term::RecordType(fields) = reduced else {
                return Err(CheckError::NotARecordType { found: ty.clone() });
            };
            if values.len() != fields.len() {
                return Err(CheckError::TypeMismatch {
                    expected: Term::RecordType(fields),
                    found: term.clone(),
                });
            }
            let mut previous = Vec::with_capacity(values.len());
            let mut erased = Vec::new();
            for (value, field) in values.iter().zip(fields.iter()) {
                let expected = Term::instantiate(&field.ty, &previous);
                let field_space = kernel.space_of(context, &expected)?;
                if !matches!(field_space, Some(Space::Proof) | Some(Space::TypeLevel)) {
                    let Some(erased_value) =
                        erase_at(kernel, context, &value.value, &expected, depth + 1)?
                    else {
                        return Err(CheckError::TypeMismatch {
                            expected: expected.clone(),
                            found: value.value.clone(),
                        });
                    };
                    erased.push(ErasedField {
                        name: field.name.clone(),
                        value: erased_value,
                    });
                }
                previous.push(value.value.clone());
            }
            Ok(Some(ErasedTerm::Record(erased)))
        }
        Term::Proj(record, field) => {
            if matches!(
                kernel.space_of(context, ty)?,
                Some(Space::Proof) | Some(Space::TypeLevel)
            ) {
                return Ok(None);
            }
            let record_ty = kernel.infer(context, record)?;
            let reduced = whnf(kernel, &record_ty)?;
            let Term::RecordType(fields) = reduced else {
                return Err(CheckError::NotARecordType { found: record_ty });
            };
            if *field >= fields.len() {
                return Err(CheckError::FieldNotFound {
                    name: format!("#{field}"),
                    position: *field,
                    count: fields.len(),
                });
            }
            let mut previous = Vec::with_capacity(*field);
            let mut erased_index = 0;
            for (position, field_type) in fields.iter().enumerate() {
                let expected = Term::instantiate(&field_type.ty, &previous);
                if position < *field
                    && !matches!(
                        kernel.space_of(context, &expected)?,
                        Some(Space::Proof) | Some(Space::TypeLevel)
                    )
                {
                    erased_index += 1;
                }
                if position < *field {
                    previous.push(Term::proj((**record).clone(), position));
                }
            }
            let Some(erased_record) = erase_at(kernel, context, record, &record_ty, depth + 1)?
            else {
                return Ok(None);
            };
            Ok(Some(ErasedTerm::Proj(Rc::new(erased_record), erased_index)))
        }
        Term::Rec(recursor) => {
            if matches!(
                kernel.space_of(context, ty)?,
                Some(Space::Proof) | Some(Space::TypeLevel)
            ) {
                return Ok(None);
            }
            let scrutinee_ty = kernel.infer(context, &recursor.scrutinee)?;
            let family_space = kernel.space_of(context, &scrutinee_ty)?;
            if family_space != Some(Space::Data) {
                return Err(CheckError::ErasureRestriction {
                    detail: format!(
                        "族 {} 的消去结果是数据，但被消去项的读数是 {:?}；请先把项归约到构造子",
                        recursor.family, family_space
                    ),
                });
            }
            let shape = kernel.recursor_shape(
                context,
                &recursor.family,
                &recursor.motive,
                &recursor.scrutinee,
            )?;
            let Some(scrutinee) = erase_at(
                kernel,
                context,
                &recursor.scrutinee,
                &scrutinee_ty,
                depth + 1,
            )?
            else {
                return Err(CheckError::ErasureRestriction {
                    detail: format!("族 {} 的被消去项在运行期不存在", recursor.family),
                });
            };
            let mut cases = Vec::with_capacity(recursor.cases.len());
            for (case, case_type) in recursor.cases.iter().zip(shape.case_types.iter()) {
                let Some(erased_case) = erase_at(kernel, context, case, case_type, depth + 1)?
                else {
                    return Err(CheckError::ErasureRestriction {
                        detail: format!("族 {} 的 case 在运行期不存在", recursor.family),
                    });
                };
                cases.push(erased_case);
            }
            Ok(Some(ErasedTerm::Rec(Rc::new(ErasedRecursor {
                family: recursor.family.clone(),
                cases,
                scrutinee,
            }))))
        }
    }
}
