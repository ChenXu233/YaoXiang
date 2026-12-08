//! 双向 elaboration、元变量与隐式参数（A-04）
//!
//! 规则来源：RFC-011c §5.6。check/infer 两个方向；类型参数与构造子的自由索引变量是
//! 隐式绑定，应用时插入元变量，由统一（含一阶索引统一）求解；解不出的元变量在
//! [`Elaborator::finish`] 报错。
//!
//! 元变量的作用域：创建时记录上下文长度；求解时把解下移到该长度（解不能引用创建之后
//! 才入栈的绑定），出现时按当前深度上移。内核不接受任何元变量。

use std::collections::BTreeMap;

use crate::middle::dep_core::check::Kernel;
use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::matching::Match;
use crate::middle::dep_core::reduce::whnf;
use crate::middle::dep_core::signature::{Inductive, Signature};
use crate::middle::dep_core::term::{
    Binder, ConstId, FieldType, FieldValue, MetaId, Term, Universe,
};

/// 统一/elaboration 的递归深度上限。
const MAX_ELAB_DEPTH: u32 = 2048;

/// 元变量条目。
#[derive(Clone, Debug)]
struct MetaEntry {
    /// 元变量的类型；作用域是创建时的上下文。
    ty: Term,
    /// 已求出的解；作用域是创建时的上下文。
    solution: Option<Term>,
    /// 创建时的上下文长度。
    context_len: usize,
}

/// 双向 elaborator。
pub struct Elaborator<'signature> {
    kernel: Kernel<'signature>,
    metas: Vec<MetaEntry>,
}

impl<'signature> Elaborator<'signature> {
    /// 构造 elaborator 并校验签名。
    pub fn new(signature: &'signature Signature) -> Result<Self, CheckError> {
        Ok(Elaborator {
            kernel: Kernel::new(signature)?,
            metas: Vec::new(),
        })
    }

    /// 内核只读访问（测试与编排层用）。
    pub fn kernel(&self) -> &Kernel<'signature> {
        &self.kernel
    }

    /// 推断：返回（elaborated 项，类型）。
    pub fn infer(
        &mut self,
        context: &Context,
        term: &Term,
    ) -> Result<(Term, Term), CheckError> {
        self.infer_at(context, term, 0)
    }

    /// 检查：按期望类型 elaborate，返回 elaborated 项。
    pub fn check(
        &mut self,
        context: &Context,
        term: &Term,
        expected: &Term,
    ) -> Result<Term, CheckError> {
        self.check_at(context, term, expected, 0)
    }

    /// 统一两个项；会求解元变量。
    pub fn unify(
        &mut self,
        context: &Context,
        left: &Term,
        right: &Term,
    ) -> Result<(), CheckError> {
        self.unify_at(context, left, right, 0)
    }

    /// 收口：替换已解元变量，若仍有未解元变量则报错。
    pub fn finish(
        &self,
        context_len: usize,
        term: &Term,
    ) -> Result<Term, CheckError> {
        let zonked = self.zonk(context_len, term, 0)?;
        if let Some(meta) = zonked.first_meta() {
            return Err(CheckError::UnsolvedMetavariable { meta });
        }
        Ok(zonked)
    }

    // ===================== 推断 =====================

    fn infer_at(
        &mut self,
        context: &Context,
        term: &Term,
        depth: u32,
    ) -> Result<(Term, Term), CheckError> {
        if depth > MAX_ELAB_DEPTH {
            return Err(CheckError::FuelExhausted);
        }
        match term {
            Term::Var(_) | Term::Const(_) | Term::Sort(_) => {
                let ty = self.kernel.infer(context, term)?;
                Ok((term.clone(), ty))
            }
            Term::Pi(binder, domain, codomain) => {
                let (domain_elaborated, domain_type) = self.infer_at(context, domain, depth + 1)?;
                let domain_universe = self.expect_sort(&domain_type)?;
                let inner = context.push_binder(binder, domain_elaborated.clone());
                let (codomain_elaborated, codomain_type) =
                    self.infer_at(&inner, codomain, depth + 1)?;
                let codomain_universe = self.expect_sort(&codomain_type)?;
                Ok((
                    Term::pi(binder.clone(), domain_elaborated, codomain_elaborated),
                    Term::Sort(domain_universe.max(codomain_universe)),
                ))
            }
            Term::Lam(binder, domain, body) => {
                let (domain_elaborated, domain_type) = self.infer_at(context, domain, depth + 1)?;
                self.expect_sort(&domain_type)?;
                let inner = context.push_binder(binder, domain_elaborated.clone());
                let (body_elaborated, body_type) = self.infer_at(&inner, body, depth + 1)?;
                self.expect_sort(&body_type)?;
                Ok((
                    Term::lam(binder.clone(), domain_elaborated.clone(), body_elaborated),
                    Term::pi(binder.clone(), domain_elaborated, body_type),
                ))
            }
            Term::App(function, argument) => {
                let (function_elaborated, function_type) =
                    self.infer_at(context, function, depth + 1)?;
                let (application, result_type) = self.apply_at(
                    context,
                    function_elaborated,
                    function_type,
                    argument,
                    depth + 1,
                )?;
                Ok((application, result_type))
            }
            Term::RecordType(fields) => {
                let mut inner = context.clone();
                let mut universe = Universe::ZERO;
                let mut elaborated = Vec::with_capacity(fields.len());
                for field in fields {
                    let (field_type, field_sort) = self.infer_at(&inner, &field.ty, depth + 1)?;
                    let level = self.expect_sort(&field_sort)?;
                    universe = universe.max(level);
                    inner = inner.push(field.name.clone(), field_type.clone(), false);
                    elaborated.push(FieldType::new(field.name.clone(), field_type));
                }
                Ok((Term::RecordType(elaborated), Term::Sort(universe)))
            }
            Term::Record(_) => Err(CheckError::CannotInferRecord),
            Term::Proj(record, field) => {
                let (record_elaborated, record_type) = self.infer_at(context, record, depth + 1)?;
                let reduced = whnf(&self.kernel, &record_type)?;
                match reduced {
                    Term::RecordType(fields) => {
                        let Some(declared) = fields.get(*field) else {
                            return Err(CheckError::FieldNotFound {
                                name: format!("#{field}"),
                                position: *field,
                                count: fields.len(),
                            });
                        };
                        let previous: Vec<Term> = (0..*field)
                            .map(|position| Term::proj(record_elaborated.clone(), position))
                            .collect();
                        let result_type = Term::instantiate(&declared.ty, &previous);
                        Ok((Term::proj(record_elaborated, *field), result_type))
                    }
                    reduced => Err(CheckError::NotARecordType { found: reduced }),
                }
            }
            Term::Rec(recursor) => {
                // 动机是被消去族的类型函数；它当前的形态是显式 lambda 望远镜（A-05 的
                // 源级 match 会把它完整构造出来），因此这里不推断它的类型，只收口元变量。
                let motive = self.finish(context.len(), &recursor.motive)?;
                let (scrutinee_elaborated, _) =
                    self.infer_at(context, &recursor.scrutinee, depth + 1)?;
                let scrutinee = self.finish(context.len(), &scrutinee_elaborated)?;
                let shape =
                    self.kernel
                        .recursor_shape(context, &recursor.family, &motive, &scrutinee)?;
                if recursor.cases.len() != shape.case_types.len() {
                    return Err(CheckError::RecursorShape {
                        detail: format!(
                            "族 {} 需要 {} 个 case，实际 {} 个",
                            recursor.family,
                            shape.case_types.len(),
                            recursor.cases.len()
                        ),
                    });
                }
                let mut cases = Vec::with_capacity(recursor.cases.len());
                for (case, expected) in recursor.cases.iter().zip(shape.case_types.iter()) {
                    cases.push(self.check_at(context, case, expected, depth + 1)?);
                }
                Ok((
                    Term::rec(recursor.family.clone(), motive, cases, scrutinee),
                    shape.result_ty,
                ))
            }
            Term::Meta(id) => {
                let entry = self.entry(*id)?;
                let extra = context
                    .len()
                    .checked_sub(entry.context_len)
                    .ok_or(CheckError::MetaScopeViolation { meta: *id })?;
                match entry.solution {
                    Some(solution) => {
                        let lifted = solution.shift(0, extra as u32);
                        self.infer_at(context, &lifted, depth + 1)
                    }
                    None => Ok((Term::Meta(*id), entry.ty.shift(0, extra as u32))),
                }
            }
        }
    }

    fn apply_at(
        &mut self,
        context: &Context,
        mut function: Term,
        mut function_type: Term,
        argument: &Term,
        depth: u32,
    ) -> Result<(Term, Term), CheckError> {
        loop {
            let reduced = whnf(&self.kernel, &function_type)?;
            match reduced {
                Term::Pi(binder, domain, codomain) => {
                    if binder.is_implicit() {
                        let meta = self.fresh_meta(context, (*domain).clone());
                        function = Term::app(function, meta.clone());
                        function_type = Term::subst_top(&codomain, &meta);
                        continue;
                    }
                    let argument_elaborated =
                        self.check_at(context, argument, &domain, depth + 1)?;
                    let result_type = Term::subst_top(&codomain, &argument_elaborated);
                    return Ok((Term::app(function, argument_elaborated), result_type));
                }
                reduced => return Err(CheckError::NotAFunction { found: reduced }),
            }
        }
    }

    // ===================== 检查 =====================

    fn check_at(
        &mut self,
        context: &Context,
        term: &Term,
        expected: &Term,
        depth: u32,
    ) -> Result<Term, CheckError> {
        if depth > MAX_ELAB_DEPTH {
            return Err(CheckError::FuelExhausted);
        }
        let reduced = whnf(&self.kernel, expected)?;
        if let Term::Pi(binder, domain, codomain) = &reduced {
            if binder.is_implicit() {
                let inner = context.push_binder(binder, (**domain).clone());
                let body = self.check_at(&inner, term, codomain.as_ref(), depth + 1)?;
                return Ok(Term::lam(binder.clone(), (**domain).clone(), body));
            }
            if let Term::Lam(lambda_binder, lambda_domain, body) = term {
                self.unify_at(context, lambda_domain, domain.as_ref(), depth + 1)?;
                let inner = context.push_binder(lambda_binder, (**lambda_domain).clone());
                let body_elaborated = self.check_at(&inner, body, codomain.as_ref(), depth + 1)?;
                return Ok(Term::lam(
                    lambda_binder.clone(),
                    (**lambda_domain).clone(),
                    body_elaborated,
                ));
            }
        }
        match term {
            Term::Lam(_, _, _) => Err(CheckError::ExpectedFunctionType {
                expected: expected.clone(),
            }),
            Term::Record(values) => match reduced {
                Term::RecordType(fields) => {
                    self.check_record_at(context, values, &fields, depth + 1)
                }
                reduced => Err(CheckError::NotARecordType { found: reduced }),
            },
            _ => {
                let (mut elaborated, mut actual) = self.infer_at(context, term, depth + 1)?;
                // 检查方向：若项的类型仍是带隐式绑定的 Π，先补隐式实参，再与期望类型统一。
                loop {
                    let reduced = whnf(&self.kernel, &actual)?;
                    let Term::Pi(binder, domain, codomain) = reduced else {
                        break;
                    };
                    if !binder.is_implicit() {
                        break;
                    }
                    let meta = self.fresh_meta(context, (*domain).clone());
                    elaborated = Term::app(elaborated, meta.clone());
                    actual = Term::subst_top(&codomain, &meta);
                }
                let snapshot = self.snapshot();
                match self.unify_at(context, &actual, expected, depth + 1) {
                    Ok(()) => Ok(elaborated),
                    Err(error) => {
                        self.restore(snapshot);
                        if self.kernel.is_subtype(context, &actual, expected)? {
                            Ok(elaborated)
                        } else {
                            Err(error)
                        }
                    }
                }
            }
        }
    }

    fn check_record_at(
        &mut self,
        context: &Context,
        values: &[FieldValue],
        fields: &[FieldType],
        depth: u32,
    ) -> Result<Term, CheckError> {
        if values.len() != fields.len() {
            return Err(CheckError::TypeMismatch {
                expected: Term::RecordType(fields.to_vec()),
                found: Term::Record(values.to_vec()),
            });
        }
        let mut elaborated = Vec::with_capacity(values.len());
        let mut previous: Vec<Term> = Vec::new();
        for (position, (value, field)) in values.iter().zip(fields.iter()).enumerate() {
            if value.name != field.name {
                return Err(CheckError::FieldNotFound {
                    name: value.name.clone(),
                    position,
                    count: fields.len(),
                });
            }
            let expected = Term::instantiate(&field.ty, &previous);
            let elaborated_value = self.check_at(context, &value.value, &expected, depth + 1)?;
            previous.push(elaborated_value.clone());
            elaborated.push(FieldValue::new(field.name.clone(), elaborated_value));
        }
        Ok(Term::record(elaborated))
    }

    fn expect_sort(
        &self,
        ty: &Term,
    ) -> Result<Universe, CheckError> {
        match whnf(&self.kernel, ty)? {
            Term::Sort(universe) => Ok(universe),
            _ => Err(CheckError::NotAType { found: ty.clone() }),
        }
    }

    // ===================== 统一 =====================

    fn unify_at(
        &mut self,
        context: &Context,
        left: &Term,
        right: &Term,
        depth: u32,
    ) -> Result<(), CheckError> {
        if depth > MAX_ELAB_DEPTH {
            return Err(CheckError::FuelExhausted);
        }
        let left = self.zonk(context.len(), left, 0)?;
        let right = self.zonk(context.len(), right, 0)?;
        if left == right {
            return Ok(());
        }
        let left_reduced = whnf(&self.kernel, &left)?;
        let right_reduced = whnf(&self.kernel, &right)?;
        if left_reduced == right_reduced {
            return Ok(());
        }
        match (&left_reduced, &right_reduced) {
            (Term::Meta(meta), _) => self.solve(*meta, context, &right, depth + 1),
            (_, Term::Meta(meta)) => self.solve(*meta, context, &left, depth + 1),
            (Term::Sort(left), Term::Sort(right)) => {
                if left == right {
                    Ok(())
                } else {
                    Err(CheckError::TypeMismatch {
                        expected: right_reduced.clone(),
                        found: left_reduced.clone(),
                    })
                }
            }
            (
                Term::Pi(_, left_domain, left_codomain),
                Term::Pi(_, right_domain, right_codomain),
            ) => {
                self.unify_at(context, left_domain, right_domain, depth + 1)?;
                let inner = context.push_binder(&Binder::anonymous(), (**left_domain).clone());
                self.unify_at(&inner, left_codomain, right_codomain, depth + 1)
            }
            (Term::Lam(_, left_domain, left_body), Term::Lam(_, right_domain, right_body)) => {
                self.unify_at(context, left_domain, right_domain, depth + 1)?;
                let inner = context.push_binder(&Binder::anonymous(), (**left_domain).clone());
                self.unify_at(&inner, left_body, right_body, depth + 1)
            }
            (
                Term::App(left_function, left_argument),
                Term::App(right_function, right_argument),
            ) => {
                self.unify_at(context, left_function, right_function, depth + 1)?;
                self.unify_at(context, left_argument, right_argument, depth + 1)
            }
            (Term::Var(left), Term::Var(right)) => {
                if left == right {
                    Ok(())
                } else {
                    Err(CheckError::TypeMismatch {
                        expected: right_reduced.clone(),
                        found: left_reduced.clone(),
                    })
                }
            }
            (Term::Const(left), Term::Const(right)) => {
                if left == right {
                    Ok(())
                } else {
                    Err(CheckError::TypeMismatch {
                        expected: right_reduced.clone(),
                        found: left_reduced.clone(),
                    })
                }
            }
            (Term::RecordType(left_fields), Term::RecordType(right_fields)) => {
                if left_fields.len() != right_fields.len() {
                    return Err(CheckError::TypeMismatch {
                        expected: right_reduced.clone(),
                        found: left_reduced.clone(),
                    });
                }
                let mut inner = context.clone();
                for (left_field, right_field) in left_fields.iter().zip(right_fields.iter()) {
                    if left_field.name != right_field.name {
                        return Err(CheckError::FieldNotFound {
                            name: right_field.name.clone(),
                            position: 0,
                            count: right_fields.len(),
                        });
                    }
                    self.unify_at(&inner, &left_field.ty, &right_field.ty, depth + 1)?;
                    inner = inner.push(left_field.name.clone(), left_field.ty.clone(), false);
                }
                Ok(())
            }
            (Term::Record(left_values), Term::Record(right_values)) => {
                if left_values.len() != right_values.len() {
                    return Err(CheckError::TypeMismatch {
                        expected: right_reduced.clone(),
                        found: left_reduced.clone(),
                    });
                }
                for (left_value, right_value) in left_values.iter().zip(right_values.iter()) {
                    if left_value.name != right_value.name {
                        return Err(CheckError::TypeMismatch {
                            expected: right_reduced.clone(),
                            found: left_reduced.clone(),
                        });
                    }
                    self.unify_at(context, &left_value.value, &right_value.value, depth + 1)?;
                }
                Ok(())
            }
            (Term::Proj(left_record, left_field), Term::Proj(right_record, right_field)) => {
                if left_field != right_field {
                    return Err(CheckError::TypeMismatch {
                        expected: right_reduced.clone(),
                        found: left_reduced.clone(),
                    });
                }
                self.unify_at(context, left_record, right_record, depth + 1)
            }
            (Term::Rec(left), Term::Rec(right)) => {
                if left.family != right.family || left.cases.len() != right.cases.len() {
                    return Err(CheckError::TypeMismatch {
                        expected: right_reduced.clone(),
                        found: left_reduced.clone(),
                    });
                }
                self.unify_at(context, &left.motive, &right.motive, depth + 1)?;
                for (left_case, right_case) in left.cases.iter().zip(right.cases.iter()) {
                    self.unify_at(context, left_case, right_case, depth + 1)?;
                }
                self.unify_at(context, &left.scrutinee, &right.scrutinee, depth + 1)
            }
            _ => {
                if self.kernel.is_defeq(context, &left, &right)? {
                    Ok(())
                } else {
                    Err(CheckError::TypeMismatch {
                        expected: right,
                        found: left,
                    })
                }
            }
        }
    }

    fn solve(
        &mut self,
        meta: MetaId,
        context: &Context,
        solution: &Term,
        depth: u32,
    ) -> Result<(), CheckError> {
        let entry = self.entry(meta)?;
        let solution = self.zonk(context.len(), solution, 0)?;
        if let Some(existing) = entry.solution {
            let extra = context
                .len()
                .checked_sub(entry.context_len)
                .ok_or(CheckError::MetaScopeViolation { meta })?;
            let existing = existing.shift(0, extra as u32);
            return self.unify_at(context, &existing, &solution, depth + 1);
        }
        if solution.contains_meta(meta) {
            return Err(CheckError::MetaOccursCheck { meta });
        }
        let extra = context
            .len()
            .checked_sub(entry.context_len)
            .ok_or(CheckError::MetaScopeViolation { meta })?;
        let lowered = lower_shift(&solution, extra as u32, meta)?;
        self.metas[meta.0 as usize].solution = Some(lowered);
        Ok(())
    }

    fn fresh_meta(
        &mut self,
        context: &Context,
        ty: Term,
    ) -> Term {
        let id = MetaId(self.metas.len() as u32);
        self.metas.push(MetaEntry {
            ty,
            solution: None,
            context_len: context.len(),
        });
        Term::Meta(id)
    }

    fn entry(
        &self,
        meta: MetaId,
    ) -> Result<MetaEntry, CheckError> {
        self.metas
            .get(meta.0 as usize)
            .cloned()
            .ok_or(CheckError::UnsolvedMetavariable { meta })
    }

    fn snapshot(&self) -> Vec<Option<Term>> {
        self.metas
            .iter()
            .map(|meta| meta.solution.clone())
            .collect()
    }

    fn restore(
        &mut self,
        snapshot: Vec<Option<Term>>,
    ) {
        for (meta, solution) in self.metas.iter_mut().zip(snapshot) {
            meta.solution = solution;
        }
    }

    // ===================== 元变量替换 =====================

    fn zonk(
        &self,
        context_len: usize,
        term: &Term,
        depth: usize,
    ) -> Result<Term, CheckError> {
        match term {
            Term::Meta(id) => {
                let entry = self.entry(*id)?;
                let effective = context_len + depth;
                match entry.solution {
                    None => Ok(term.clone()),
                    Some(solution) => {
                        let extra = effective
                            .checked_sub(entry.context_len)
                            .ok_or(CheckError::MetaScopeViolation { meta: *id })?;
                        let lifted = solution.shift(0, extra as u32);
                        self.zonk(effective, &lifted, 0)
                    }
                }
            }
            Term::Var(_) | Term::Const(_) | Term::Sort(_) => Ok(term.clone()),
            Term::Pi(binder, domain, codomain) => Ok(Term::Pi(
                binder.clone(),
                std::rc::Rc::new(self.zonk(context_len, domain, depth)?),
                std::rc::Rc::new(self.zonk(context_len, codomain, depth + 1)?),
            )),
            Term::Lam(binder, domain, body) => Ok(Term::Lam(
                binder.clone(),
                std::rc::Rc::new(self.zonk(context_len, domain, depth)?),
                std::rc::Rc::new(self.zonk(context_len, body, depth + 1)?),
            )),
            Term::App(function, argument) => Ok(Term::app(
                self.zonk(context_len, function, depth)?,
                self.zonk(context_len, argument, depth)?,
            )),
            Term::RecordType(fields) => {
                let mut elaborated = Vec::with_capacity(fields.len());
                for (index, field) in fields.iter().enumerate() {
                    elaborated.push(FieldType::new(
                        field.name.clone(),
                        self.zonk(context_len, &field.ty, depth + index)?,
                    ));
                }
                Ok(Term::RecordType(elaborated))
            }
            Term::Record(fields) => {
                let mut elaborated = Vec::with_capacity(fields.len());
                for field in fields {
                    elaborated.push(FieldValue::new(
                        field.name.clone(),
                        self.zonk(context_len, &field.value, depth)?,
                    ));
                }
                Ok(Term::Record(elaborated))
            }
            Term::Proj(record, field) => {
                Ok(Term::proj(self.zonk(context_len, record, depth)?, *field))
            }
            Term::Rec(recursor) => {
                let motive = self.zonk(context_len, &recursor.motive, depth)?;
                let mut cases = Vec::with_capacity(recursor.cases.len());
                for case in &recursor.cases {
                    cases.push(self.zonk(context_len, case, depth)?);
                }
                let scrutinee = self.zonk(context_len, &recursor.scrutinee, depth)?;
                Ok(Term::rec(recursor.family.clone(), motive, cases, scrutinee))
            }
        }
    }

    // ===================== match（A-07） =====================

    /// 按期望类型检查 match，返回编译后的递归子项。
    pub fn check_match(
        &mut self,
        context: &Context,
        matching: &Match,
        expected: &Term,
    ) -> Result<Term, CheckError> {
        let prepared = self.prepare_match(context, matching, Some(expected), 0)?;
        let snapshot = self.snapshot();
        if self
            .unify_at(context, &prepared.result_ty, expected, 0)
            .is_err()
        {
            self.restore(snapshot);
            if !self
                .kernel
                .is_subtype(context, &prepared.result_ty, expected)?
            {
                return Err(CheckError::TypeMismatch {
                    expected: expected.clone(),
                    found: prepared.result_ty,
                });
            }
        }
        Ok(prepared.term)
    }

    /// 推断 match 的类型；必须给动机。
    pub fn infer_match(
        &mut self,
        context: &Context,
        matching: &Match,
    ) -> Result<(Term, Term), CheckError> {
        let prepared = self.prepare_match(context, matching, None, 0)?;
        Ok((prepared.term, prepared.result_ty))
    }

    fn prepare_match(
        &mut self,
        context: &Context,
        matching: &Match,
        expected: Option<&Term>,
        depth: u32,
    ) -> Result<PreparedMatch, CheckError> {
        let (scrutinee_elaborated, scrutinee_type) =
            self.infer_at(context, &matching.scrutinee, depth + 1)?;
        let scrutinee = self.finish(context.len(), &scrutinee_elaborated)?;
        let scrutinee_type = self.zonk(context.len(), &scrutinee_type, 0)?;
        let reduced = whnf(&self.kernel, &scrutinee_type)?;
        let (head, arguments) = reduced.head_arguments();
        let Term::Const(family) = head else {
            return Err(CheckError::NotAnInductive {
                name: matching.family.clone(),
            });
        };
        if family != &matching.family {
            return Err(CheckError::RecursorShape {
                detail: format!(
                    "被消去项属于族 {}，与 match 声明的族 {} 不符",
                    family, matching.family
                ),
            });
        }
        let Some(inductive) = self.kernel.signature().inductive(&matching.family).cloned() else {
            return Err(CheckError::NotAnInductive {
                name: matching.family.clone(),
            });
        };
        if arguments.len() != inductive.params.len() {
            return Err(CheckError::RecursorShape {
                detail: format!(
                    "被消去项的索引个数不符：期望 {}，实际 {}",
                    inductive.params.len(),
                    arguments.len()
                ),
            });
        }
        let motive = match &matching.motive {
            Some(motive) => self.finish(context.len(), motive)?,
            None => {
                let expected = expected.ok_or_else(|| CheckError::CannotInferMatch {
                    family: matching.family.clone(),
                })?;
                self.abstract_motive(context, &inductive, &scrutinee, expected)
            }
        };
        let shape = self
            .kernel
            .recursor_shape(context, &matching.family, &motive, &scrutinee)?;

        let mut positions: BTreeMap<ConstId, usize> = BTreeMap::new();
        for (position, arm) in matching.arms.iter().enumerate() {
            if positions.insert(arm.ctor.clone(), position).is_some() {
                return Err(CheckError::DuplicateCase {
                    ctor: arm.ctor.clone(),
                });
            }
        }
        let mut cases = Vec::with_capacity(inductive.ctors.len());
        for (constructor, case_type) in inductive.ctors.iter().zip(shape.case_types.iter()) {
            let Some(position) = positions.remove(&constructor.name) else {
                return Err(CheckError::MissingCase {
                    family: matching.family.clone(),
                    ctor: constructor.name.clone(),
                });
            };
            cases.push(self.check_case(context, case_type, &matching.arms[position].body)?);
        }
        if let Some((ctor, _)) = positions.into_iter().next() {
            return Err(CheckError::UnknownConstructor {
                family: matching.family.clone(),
                ctor,
            });
        }
        let term = Term::rec(matching.family.clone(), motive, cases, scrutinee);
        Ok(PreparedMatch {
            term,
            result_ty: shape.result_ty,
        })
    }

    /// 分支体是 core 项：由内核直接检查（不接受元变量），不再做隐式实参插入。
    fn check_case(
        &mut self,
        context: &Context,
        case_type: &Term,
        body: &Term,
    ) -> Result<Term, CheckError> {
        let mut inner = context.clone();
        let mut telescope: Vec<(Binder, Term)> = Vec::new();
        let mut current = case_type.clone();
        loop {
            let reduced = whnf(&self.kernel, &current)?;
            let Term::Pi(binder, domain, codomain) = reduced else {
                break;
            };
            inner = inner.push_binder(&binder, (*domain).clone());
            telescope.push((binder, (*domain).clone()));
            current = (*codomain).clone();
        }
        let body = self.finish(inner.len(), body)?;
        self.kernel.check(&inner, &body, &current)?;
        let mut term = body;
        for (binder, domain) in telescope.into_iter().rev() {
            term = Term::lam(binder, domain, term);
        }
        Ok(term)
    }

    fn abstract_motive(
        &mut self,
        context: &Context,
        inductive: &Inductive,
        scrutinee: &Term,
        expected: &Term,
    ) -> Term {
        let index_count = inductive.params.len() as u32;
        let abstracted = abstract_over(expected, scrutinee, 0);
        let mut motive = abstracted.shift(1, index_count);
        motive = Term::lam(Binder::anonymous(), inductive.family_applied(), motive);
        for index in (0..inductive.params.len()).rev() {
            let domain = inductive.param_types[index].shift(0, context.len() as u32);
            motive = Term::lam(Binder::anonymous(), domain, motive);
        }
        motive
    }
}

/// match 编译的中间结果。
struct PreparedMatch {
    term: Term,
    result_ty: Term,
}

/// 把期望类型抽象成动机体：把 scrutinee 的出现替换为最内层绑定，其余自由变量上移一层。
fn abstract_over(
    term: &Term,
    target: &Term,
    depth: u32,
) -> Term {
    let shifted_target = target.shift(0, depth);
    if term == &shifted_target {
        return Term::var(depth);
    }
    match term {
        Term::Var(index) => {
            if *index >= depth {
                Term::var(index + 1)
            } else {
                term.clone()
            }
        }
        Term::Const(_) | Term::Sort(_) | Term::Meta(_) => term.clone(),
        Term::Pi(binder, domain, codomain) => Term::pi(
            binder.clone(),
            abstract_over(domain, target, depth),
            abstract_over(codomain, target, depth + 1),
        ),
        Term::Lam(binder, domain, body) => Term::lam(
            binder.clone(),
            abstract_over(domain, target, depth),
            abstract_over(body, target, depth + 1),
        ),
        Term::App(function, argument) => Term::app(
            abstract_over(function, target, depth),
            abstract_over(argument, target, depth),
        ),
        Term::RecordType(fields) => {
            let mut result = Vec::with_capacity(fields.len());
            for (index, field) in fields.iter().enumerate() {
                result.push(FieldType::new(
                    field.name.clone(),
                    abstract_over(&field.ty, target, depth + index as u32),
                ));
            }
            Term::record_type(result)
        }
        Term::Record(fields) => {
            let mut result = Vec::with_capacity(fields.len());
            for field in fields {
                result.push(FieldValue::new(
                    field.name.clone(),
                    abstract_over(&field.value, target, depth),
                ));
            }
            Term::record(result)
        }
        Term::Proj(record, field) => Term::proj(abstract_over(record, target, depth), *field),
        Term::Rec(recursor) => Term::rec(
            recursor.family.clone(),
            abstract_over(&recursor.motive, target, depth),
            recursor
                .cases
                .iter()
                .map(|case| abstract_over(case, target, depth))
                .collect(),
            abstract_over(&recursor.scrutinee, target, depth),
        ),
    }
}

/// 把解下移 `delta` 层，要求所有自由变量都不小于 `delta`。
fn lower_shift(
    term: &Term,
    delta: u32,
    meta: MetaId,
) -> Result<Term, CheckError> {
    if delta == 0 {
        return Ok(term.clone());
    }
    lower_shift_at(term, delta, 0, meta)
}

fn lower_shift_at(
    term: &Term,
    delta: u32,
    depth: u32,
    meta: MetaId,
) -> Result<Term, CheckError> {
    match term {
        Term::Var(index) => {
            if *index < depth {
                Ok(Term::Var(*index))
            } else {
                let free = index - depth;
                if free < delta {
                    Err(CheckError::MetaScopeViolation { meta })
                } else {
                    Ok(Term::Var(depth + free - delta))
                }
            }
        }
        Term::Const(id) => Ok(Term::Const(id.clone())),
        Term::Sort(universe) => Ok(Term::Sort(*universe)),
        Term::Meta(id) => Ok(Term::Meta(*id)),
        Term::Pi(binder, domain, codomain) => Ok(Term::Pi(
            binder.clone(),
            std::rc::Rc::new(lower_shift_at(domain, delta, depth, meta)?),
            std::rc::Rc::new(lower_shift_at(codomain, delta, depth + 1, meta)?),
        )),
        Term::Lam(binder, domain, body) => Ok(Term::Lam(
            binder.clone(),
            std::rc::Rc::new(lower_shift_at(domain, delta, depth, meta)?),
            std::rc::Rc::new(lower_shift_at(body, delta, depth + 1, meta)?),
        )),
        Term::App(function, argument) => Ok(Term::app(
            lower_shift_at(function, delta, depth, meta)?,
            lower_shift_at(argument, delta, depth, meta)?,
        )),
        Term::RecordType(fields) => {
            let mut shifted = Vec::with_capacity(fields.len());
            for (index, field) in fields.iter().enumerate() {
                shifted.push(FieldType::new(
                    field.name.clone(),
                    lower_shift_at(&field.ty, delta, depth + index as u32, meta)?,
                ));
            }
            Ok(Term::RecordType(shifted))
        }
        Term::Record(fields) => {
            let mut shifted = Vec::with_capacity(fields.len());
            for field in fields {
                shifted.push(FieldValue::new(
                    field.name.clone(),
                    lower_shift_at(&field.value, delta, depth, meta)?,
                ));
            }
            Ok(Term::Record(shifted))
        }
        Term::Proj(record, field) => Ok(Term::proj(
            lower_shift_at(record, delta, depth, meta)?,
            *field,
        )),
        Term::Rec(recursor) => {
            let motive = lower_shift_at(&recursor.motive, delta, depth, meta)?;
            let mut cases = Vec::with_capacity(recursor.cases.len());
            for case in &recursor.cases {
                cases.push(lower_shift_at(case, delta, depth, meta)?);
            }
            let scrutinee = lower_shift_at(&recursor.scrutinee, delta, depth, meta)?;
            Ok(Term::rec(recursor.family.clone(), motive, cases, scrutinee))
        }
    }
}
