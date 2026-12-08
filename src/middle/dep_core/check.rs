//! 内核：Π/Σ/宇宙/累积性与归纳族检查（A-02）
//!
//! 规则来源：RFC-011c §5.2（Π/Σ）、§4.5（宇宙与累积）、§5.3（归纳族与递归子）、
//! §5.8（内核入口）。内核是 TCB-0：确定性、不搜索、不补证书；元变量在入口被拒绝。

use std::cell::Cell;
use std::collections::BTreeMap;

use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::reduce::{is_defeq, whnf};
use crate::middle::dep_core::signature::{
    ConstDecl, Constructor, Inductive, Signature, SpaceRule, Transparency,
};
use crate::middle::dep_core::term::{join_space, Binder, ConstId, Space, Term, Universe};

/// 每次公开检查的燃料；归约与检查共用。
const DEFAULT_FUEL: u64 = 1_000_000;

/// 推导/检查递归的深度上限。
const MAX_CHECK_DEPTH: u32 = 4096;

/// 通过内核检查的项：项、类型与用途读数。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Checked {
    /// 被检查的项。
    pub term: Term,
    /// 项的类型。
    pub ty: Term,
    /// 类型的用途读数（Proof/Data/TypeLevel；未知为 None）。
    pub space: Option<Space>,
}

/// 命题的证明：命题 + 通过内核检查的证明项。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Proof {
    /// 被证明的命题。
    pub proposition: Term,
    /// 通过内核检查的证明项。
    pub proof: Checked,
}

/// 递归子应用的类型形状（内核与 elaboration 共用）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RecursorShape {
    /// 每个构造子对应的 case 期望类型。
    pub case_types: Vec<Term>,
    /// 整个递归子应用的类型。
    pub result_ty: Term,
    /// 动机结果所在的宇宙。
    pub universe: Universe,
}

/// 依赖类型内核。
pub struct Kernel<'signature> {
    signature: &'signature Signature,
    fuel: Cell<u64>,
}

impl<'signature> Kernel<'signature> {
    /// 构造内核并逐条校验签名（TCB-1）。
    pub fn new(signature: &'signature Signature) -> Result<Self, CheckError> {
        let kernel = Kernel {
            signature,
            fuel: Cell::new(DEFAULT_FUEL),
        };
        kernel.validate()?;
        Ok(kernel)
    }

    /// 签名只读访问（归约与 elaboration 共用）。
    pub(crate) fn signature(&self) -> &'signature Signature {
        self.signature
    }

    /// 消耗一格燃料。
    pub(crate) fn burn(&self) -> Result<(), CheckError> {
        let remaining = self.fuel.get();
        if remaining == 0 {
            return Err(CheckError::FuelExhausted);
        }
        self.fuel.set(remaining - 1);
        Ok(())
    }

    fn reset_fuel(&self) {
        self.fuel.set(DEFAULT_FUEL);
    }

    /// 推断项的类型。
    pub fn infer(
        &self,
        context: &Context,
        term: &Term,
    ) -> Result<Term, CheckError> {
        if let Some(meta) = term.first_meta() {
            return Err(CheckError::UnsolvedMetavariable { meta });
        }
        self.reset_fuel();
        self.infer_at(context, term, 0)
    }

    /// 按期望类型检查项。
    pub fn check(
        &self,
        context: &Context,
        term: &Term,
        expected: &Term,
    ) -> Result<Checked, CheckError> {
        if let Some(meta) = term.first_meta().or_else(|| expected.first_meta()) {
            return Err(CheckError::UnsolvedMetavariable { meta });
        }
        self.reset_fuel();
        self.check_at(context, term, expected, 0)?;
        let space = self.space_of_at(context, expected, 0)?;
        Ok(Checked {
            term: term.clone(),
            ty: expected.clone(),
            space,
        })
    }

    /// 按命题检查证明项；命题必须是 Proof 读数。
    pub fn check_proof(
        &self,
        context: &Context,
        proposition: &Term,
        proof: &Term,
    ) -> Result<Proof, CheckError> {
        if let Some(meta) = proof.first_meta().or_else(|| proposition.first_meta()) {
            return Err(CheckError::UnsolvedMetavariable { meta });
        }
        self.reset_fuel();
        let space = self.space_of_at(context, proposition, 0)?;
        if space != Some(Space::Proof) {
            return Err(CheckError::NotAProposition {
                ty: proposition.clone(),
            });
        }
        self.check_at(context, proof, proposition, 0)?;
        Ok(Proof {
            proposition: proposition.clone(),
            proof: Checked {
                term: proof.clone(),
                ty: proposition.clone(),
                space: Some(Space::Proof),
            },
        })
    }

    /// 定义相等。
    pub fn is_defeq(
        &self,
        context: &Context,
        left: &Term,
        right: &Term,
    ) -> Result<bool, CheckError> {
        is_defeq(self, context, left, right)
    }

    /// 子类型/转换：定义相等，或宇宙累积 `Type_i ⊆ Type_j (i ≤ j)`。
    pub fn is_subtype(
        &self,
        context: &Context,
        actual: &Term,
        expected: &Term,
    ) -> Result<bool, CheckError> {
        if is_defeq(self, context, actual, expected)? {
            return Ok(true);
        }
        let actual = whnf(self, actual)?;
        let expected = whnf(self, expected)?;
        match (actual, expected) {
            (Term::Sort(actual), Term::Sort(expected)) => Ok(actual.level() <= expected.level()),
            _ => Ok(false),
        }
    }

    /// 项的用途读数（None 表示无法确定）。
    pub fn space_of(
        &self,
        context: &Context,
        ty: &Term,
    ) -> Result<Option<Space>, CheckError> {
        self.space_of_at(context, ty, 0)
    }

    /// 递归子的 case 期望类型与结果类型。
    pub fn recursor_shape(
        &self,
        context: &Context,
        family: &ConstId,
        motive: &Term,
        scrutinee: &Term,
    ) -> Result<RecursorShape, CheckError> {
        for term in [motive, scrutinee] {
            if let Some(meta) = term.first_meta() {
                return Err(CheckError::UnsolvedMetavariable { meta });
            }
        }
        self.reset_fuel();
        self.recursor_shape_at(context, family, motive, scrutinee, 0)
    }

    // ===================== 推断 =====================

    fn infer_at(
        &self,
        context: &Context,
        term: &Term,
        depth: u32,
    ) -> Result<Term, CheckError> {
        if depth > MAX_CHECK_DEPTH {
            return Err(CheckError::FuelExhausted);
        }
        self.burn()?;
        match term {
            Term::Var(index) => context
                .lookup(*index)
                .ok_or(CheckError::UnboundVariable { index: *index }),
            Term::Const(name) => self
                .signature
                .const_type(name)
                .cloned()
                .ok_or(CheckError::UnboundConstant { name: name.clone() }),
            Term::Sort(universe) => Ok(Term::Sort(universe.succ())),
            Term::Pi(binder, domain, codomain) => {
                let domain_level = self.require_sort_at(context, domain, depth + 1)?;
                let inner = context.push_binder(binder, (**domain).clone());
                let codomain_level = self.require_sort_at(&inner, codomain, depth + 1)?;
                Ok(Term::Sort(domain_level.max(codomain_level)))
            }
            Term::Lam(binder, domain, body) => {
                // 核心 lambda 带域注解；体可推断时，Pi 的 codomain 就是体的类型。
                self.require_sort_at(context, domain, depth + 1)?;
                let inner = context.push_binder(binder, (**domain).clone());
                let body_type = self.infer_at(&inner, body, depth + 1)?;
                self.require_sort_at(&inner, &body_type, depth + 1)?;
                Ok(Term::pi(binder.clone(), (**domain).clone(), body_type))
            }
            Term::App(function, argument) => {
                let function_type = self.infer_at(context, function, depth + 1)?;
                let reduced = whnf(self, &function_type)?;
                match reduced {
                    Term::Pi(_, domain, codomain) => {
                        self.check_at(context, argument, &domain, depth + 1)?;
                        Ok(Term::subst_top(&codomain, argument))
                    }
                    reduced => Err(CheckError::NotAFunction { found: reduced }),
                }
            }
            Term::RecordType(fields) => {
                let mut inner = context.clone();
                let mut level = Universe::ZERO;
                for field in fields {
                    let field_level = self.require_sort_at(&inner, &field.ty, depth + 1)?;
                    level = level.max(field_level);
                    inner = inner.push(field.name.clone(), field.ty.clone(), false);
                }
                Ok(Term::Sort(level))
            }
            Term::Record(_) => Err(CheckError::CannotInferRecord),
            Term::Proj(record, field) => {
                let record_type = self.infer_at(context, record, depth + 1)?;
                let reduced = whnf(self, &record_type)?;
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
                            .map(|position| Term::proj((**record).clone(), position))
                            .collect();
                        Ok(Term::instantiate(&declared.ty, &previous))
                    }
                    reduced => Err(CheckError::NotARecordType { found: reduced }),
                }
            }
            Term::Rec(recursor) => self.infer_rec_at(context, recursor, depth + 1),
            Term::Meta(id) => Err(CheckError::UnsolvedMetavariable { meta: *id }),
        }
    }

    fn infer_rec_at(
        &self,
        context: &Context,
        recursor: &crate::middle::dep_core::term::Recursor,
        depth: u32,
    ) -> Result<Term, CheckError> {
        let shape = self.recursor_shape_at(
            context,
            &recursor.family,
            &recursor.motive,
            &recursor.scrutinee,
            depth + 1,
        )?;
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
        for (case, expected) in recursor.cases.iter().zip(shape.case_types.iter()) {
            self.check_at(context, case, expected, depth + 1)?;
        }
        Ok(shape.result_ty)
    }

    // ===================== 检查 =====================

    fn check_at(
        &self,
        context: &Context,
        term: &Term,
        expected: &Term,
        depth: u32,
    ) -> Result<(), CheckError> {
        if depth > MAX_CHECK_DEPTH {
            return Err(CheckError::FuelExhausted);
        }
        self.burn()?;
        match term {
            Term::Lam(binder, domain, body) => {
                let reduced = whnf(self, expected)?;
                match reduced {
                    Term::Pi(_, expected_domain, expected_codomain) => {
                        if !is_defeq(self, context, domain, &expected_domain)? {
                            return Err(CheckError::TypeMismatch {
                                expected: (*expected_domain).clone(),
                                found: (**domain).clone(),
                            });
                        }
                        let inner = context.push_binder(binder, (**domain).clone());
                        self.check_at(&inner, body, &expected_codomain, depth + 1)
                    }
                    _ => Err(CheckError::ExpectedFunctionType {
                        expected: expected.clone(),
                    }),
                }
            }
            Term::Record(values) => {
                let reduced = whnf(self, expected)?;
                match reduced {
                    Term::RecordType(fields) => {
                        self.check_record_at(context, values, &fields, depth + 1)
                    }
                    reduced => Err(CheckError::NotARecordType { found: reduced }),
                }
            }
            _ => {
                let actual = self.infer_at(context, term, depth + 1)?;
                if self.is_subtype(context, &actual, expected)? {
                    Ok(())
                } else {
                    Err(CheckError::TypeMismatch {
                        expected: expected.clone(),
                        found: actual,
                    })
                }
            }
        }
    }

    fn check_record_at(
        &self,
        context: &Context,
        values: &[crate::middle::dep_core::term::FieldValue],
        fields: &[crate::middle::dep_core::term::FieldType],
        depth: u32,
    ) -> Result<(), CheckError> {
        if values.len() != fields.len() {
            return Err(CheckError::TypeMismatch {
                expected: Term::RecordType(fields.to_vec()),
                found: Term::Record(values.to_vec()),
            });
        }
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
            self.check_at(context, &value.value, &expected, depth + 1)?;
            previous.push(value.value.clone());
        }
        Ok(())
    }

    fn require_sort_at(
        &self,
        context: &Context,
        term: &Term,
        depth: u32,
    ) -> Result<Universe, CheckError> {
        let inferred = self.infer_at(context, term, depth + 1)?;
        let reduced = whnf(self, &inferred)?;
        match reduced {
            Term::Sort(universe) => Ok(universe),
            _ => Err(CheckError::NotAType {
                found: term.clone(),
            }),
        }
    }

    // ===================== 递归子 =====================

    fn recursor_shape_at(
        &self,
        context: &Context,
        family: &ConstId,
        motive: &Term,
        scrutinee: &Term,
        depth: u32,
    ) -> Result<RecursorShape, CheckError> {
        let inductive = self
            .signature
            .inductive(family)
            .ok_or(CheckError::NotAnInductive {
                name: family.clone(),
            })?;
        let motive_type = self.motive_type_at(context, inductive, motive, depth + 1)?;
        let mut inner = context.clone();
        let mut current = whnf(self, &motive_type)?;
        for index in 0..inductive.params.len() {
            let Term::Pi(pi_binder, domain, codomain) = current else {
                return Err(CheckError::RecursorShape {
                    detail: format!("motive 类型缺少第 {} 个索引参数", index),
                });
            };
            let expected_domain = inductive.param_types[index].shift(0, context.len() as u32);
            if !is_defeq(self, &inner, &domain, &expected_domain)? {
                return Err(CheckError::RecursorShape {
                    detail: format!(
                        "motive 第 {} 个索引参数类型不符：期望 {}，实际 {}",
                        index, expected_domain, domain
                    ),
                });
            }
            inner = inner.push_binder(&pi_binder, (*domain).clone());
            current = whnf(self, &codomain)?;
        }
        let Term::Pi(_, value_domain, value_codomain) = current else {
            return Err(CheckError::RecursorShape {
                detail: "motive 类型缺少被消去的值参数".to_string(),
            });
        };
        let expected_value = inductive.family_applied().shift(0, context.len() as u32);
        if !is_defeq(self, &inner, &value_domain, &expected_value)? {
            return Err(CheckError::RecursorShape {
                detail: format!(
                    "motive 的被消去值类型不符：期望 {}，实际 {}",
                    expected_value, value_domain
                ),
            });
        }
        let inner = inner.push_binder(&Binder::anonymous(), (*value_domain).clone());
        let universe = match whnf(self, &value_codomain)? {
            Term::Sort(universe) => universe,
            other => {
                return Err(CheckError::RecursorShape {
                    detail: format!("motive 的结果不是宇宙：{}", other),
                })
            }
        };
        let _ = inner;

        let scrutinee_type = self.infer_at(context, scrutinee, depth + 1)?;
        let reduced = whnf(self, &scrutinee_type)?;
        let (head, arguments) = reduced.head_arguments();
        let Term::Const(scrutinee_family) = head else {
            return Err(CheckError::RecursorShape {
                detail: format!("被消去项的类型不是族应用：{}", reduced),
            });
        };
        if scrutinee_family != family {
            return Err(CheckError::RecursorShape {
                detail: format!(
                    "被消去项属于族 {}，与递归子的族 {} 不符",
                    scrutinee_family, family
                ),
            });
        }
        if arguments.len() != inductive.params.len() {
            return Err(CheckError::RecursorShape {
                detail: format!(
                    "被消去项的索引个数不符：期望 {}，实际 {}",
                    inductive.params.len(),
                    arguments.len()
                ),
            });
        }
        let result_ty = Term::apps(
            motive.clone(),
            arguments
                .iter()
                .map(|argument| (*argument).clone())
                .chain(std::iter::once(scrutinee.clone())),
        );
        let mut case_types = Vec::with_capacity(inductive.ctors.len());
        for constructor in &inductive.ctors {
            case_types.push(self.case_type_at(context, inductive, constructor, motive)?);
        }
        Ok(RecursorShape {
            case_types,
            result_ty,
            universe,
        })
    }

    /// 推断动机的类型：动机常写成 lambda 望远镜，逐层对齐族的索引与被消去值的类型。
    fn motive_type_at(
        &self,
        context: &Context,
        inductive: &Inductive,
        motive: &Term,
        depth: u32,
    ) -> Result<Term, CheckError> {
        if !matches!(motive, Term::Lam(_, _, _)) {
            return self.infer_at(context, motive, depth + 1);
        }
        let mut current = motive.clone();
        let mut inner = context.clone();
        let mut telescope: Vec<(Binder, Term)> = Vec::new();
        for index in 0..inductive.params.len() {
            let expected = inductive.param_types[index].shift(0, context.len() as u32);
            let Term::Lam(binder, domain, body) = current else {
                return Err(CheckError::RecursorShape {
                    detail: format!("动机缺少第 {} 个索引参数", index),
                });
            };
            if !is_defeq(self, &inner, &domain, &expected)? {
                return Err(CheckError::RecursorShape {
                    detail: format!(
                        "动机第 {} 个索引参数类型不符：期望 {}，实际 {}",
                        index, expected, domain
                    ),
                });
            }
            inner = inner.push_binder(&binder, (*domain).clone());
            telescope.push((binder, (*domain).clone()));
            current = (*body).clone();
        }
        let expected_value = inductive.family_applied().shift(0, context.len() as u32);
        let Term::Lam(binder, domain, body) = current else {
            return Err(CheckError::RecursorShape {
                detail: "动机缺少被消去的值参数".to_string(),
            });
        };
        if !is_defeq(self, &inner, &domain, &expected_value)? {
            return Err(CheckError::RecursorShape {
                detail: format!(
                    "动机的被消去值类型不符：期望 {}，实际 {}",
                    expected_value, domain
                ),
            });
        }
        inner = inner.push_binder(&binder, (*domain).clone());
        telescope.push((binder, (*domain).clone()));
        let body_type = self.infer_at(&inner, &body, depth + 1)?;
        let universe = match whnf(self, &body_type)? {
            Term::Sort(universe) => universe,
            other => {
                return Err(CheckError::RecursorShape {
                    detail: format!("动机的结果不是宇宙：{}", other),
                })
            }
        };
        let mut result = Term::Sort(universe);
        for (binder, domain) in telescope.into_iter().rev() {
            result = Term::pi(binder, domain, result);
        }
        Ok(result)
    }

    fn case_type_at(
        &self,
        context: &Context,
        inductive: &Inductive,
        constructor: &Constructor,
        motive: &Term,
    ) -> Result<Term, CheckError> {
        let Some(constructor_type) = self.signature.const_type(&constructor.name) else {
            return Err(CheckError::UnboundConstant {
                name: constructor.name.clone(),
            });
        };
        let mut current = constructor_type.shift(0, context.len() as u32);
        let mut telescope: Vec<(Binder, Term)> = Vec::new();
        let total = constructor.binders.len() + constructor.fields.len();
        for index in 0..total {
            let reduced = whnf(self, &current)?;
            let Term::Pi(binder, domain, codomain) = reduced else {
                return Err(CheckError::RecursorShape {
                    detail: format!(
                        "构造子 {} 的类型在第 {} 个参数处不是 Π",
                        constructor.name, index
                    ),
                });
            };
            telescope.push((binder, (*domain).clone()));
            current = (*codomain).clone();
        }
        let (family, index_terms) = {
            let (head, arguments) = current.head_arguments();
            let Term::Const(family) = head else {
                return Err(CheckError::ConstructorResultNotFamily {
                    ctor: constructor.name.clone(),
                    found: current.clone(),
                });
            };
            if family != &inductive.family {
                return Err(CheckError::ConstructorResultNotFamily {
                    ctor: constructor.name.clone(),
                    found: current.clone(),
                });
            }
            (
                family.clone(),
                arguments
                    .iter()
                    .map(|argument| (*argument).clone())
                    .collect::<Vec<Term>>(),
            )
        };
        if index_terms.len() != inductive.params.len() {
            return Err(CheckError::RecursorShape {
                detail: format!("构造子 {} 的结果索引个数不符", constructor.name),
            });
        }

        let base_len = context.len();
        let binders = constructor.binders.len();
        let fields = constructor.fields.len();
        let mut induction_hypotheses: Vec<(Binder, Term)> = Vec::new();
        for position in 0..fields {
            let field_type = &telescope[binders + position].1;
            if !crate::middle::dep_core::reduce::is_family_application(field_type, &family) {
                continue;
            }
            let (_, recursive_indices) = field_type.head_arguments();
            let ih_count = induction_hypotheses.len() as u32;
            let shift_amount = (fields - position) as u32 + ih_count;
            let depth_now = (base_len + telescope.len()) as u32 + ih_count;
            let moved_motive = motive.shift(0, depth_now);
            let moved_indices = recursive_indices
                .iter()
                .map(|index| (*index).clone().shift(0, shift_amount));
            let field_index = (fields - 1 - position) as u32 + ih_count;
            let ih_type = Term::apps(
                moved_motive,
                moved_indices.chain(std::iter::once(Term::var(field_index))),
            );
            induction_hypotheses.push((Binder::named(format!("ih_{position}")), ih_type));
        }

        let ih_total = induction_hypotheses.len() as u32;
        let final_depth = (base_len + telescope.len()) as u32 + ih_total;
        let moved_motive = motive.shift(0, final_depth);
        let moved_indices = index_terms
            .iter()
            .map(|index| index.clone().shift(0, ih_total));
        let constructor_applied = {
            let mut applied = Term::Const(constructor.name.clone());
            for position in 0..telescope.len() {
                let index = (telescope.len() - 1 - position) as u32 + ih_total;
                applied = Term::app(applied, Term::var(index));
            }
            applied
        };
        let body = Term::apps(
            moved_motive,
            moved_indices.chain(std::iter::once(constructor_applied)),
        );
        let mut result = body;
        for (binder, ty) in induction_hypotheses.into_iter().rev() {
            result = Term::pi(binder, ty, result);
        }
        for (binder, ty) in telescope.into_iter().rev() {
            result = Term::pi(binder, ty, result);
        }
        Ok(result)
    }

    // ===================== 用途读数 =====================

    fn space_of_at(
        &self,
        context: &Context,
        ty: &Term,
        depth: u32,
    ) -> Result<Option<Space>, CheckError> {
        if depth > MAX_CHECK_DEPTH {
            return Ok(None);
        }
        self.burn()?;
        let reduced = whnf(self, ty)?;
        match &reduced {
            Term::Sort(_) => Ok(Some(Space::TypeLevel)),
            Term::Pi(_, domain, codomain) => {
                let inner = context.push_binder(&Binder::anonymous(), (**domain).clone());
                self.space_of_at(&inner, codomain, depth + 1)
            }
            Term::RecordType(fields) => {
                let mut inner = context.clone();
                let mut space = Some(Space::Proof);
                for field in fields {
                    let field_space = self.space_of_at(&inner, &field.ty, depth + 1)?;
                    space = join_space(space, field_space);
                    inner = inner.push(field.name.clone(), field.ty.clone(), false);
                }
                Ok(space)
            }
            _ => {
                let (head, arguments) = reduced.head_arguments();
                match head {
                    Term::Const(name) => {
                        let arguments: Vec<Term> = arguments
                            .iter()
                            .map(|argument| (*argument).clone())
                            .collect();
                        self.const_space_at(context, name, &arguments, depth + 1)
                    }
                    _ => Ok(None),
                }
            }
        }
    }

    fn const_space_at(
        &self,
        context: &Context,
        name: &ConstId,
        arguments: &[Term],
        depth: u32,
    ) -> Result<Option<Space>, CheckError> {
        if let Some(inductive) = self.signature.inductive(name) {
            if arguments.len() < inductive.params.len() {
                return Ok(Some(Space::TypeLevel));
            }
            if arguments.len() > inductive.params.len() {
                return Ok(None);
            }
            return self.rule_space_at(context, &inductive.space, arguments, depth + 1);
        }
        match self.signature.const_decl(name) {
            Some(ConstDecl::Axiom { space, .. }) => Ok(*space),
            _ => Ok(None),
        }
    }

    fn rule_space_at(
        &self,
        context: &Context,
        rule: &SpaceRule,
        arguments: &[Term],
        depth: u32,
    ) -> Result<Option<Space>, CheckError> {
        match rule {
            SpaceRule::Constant(space) => Ok(Some(*space)),
            SpaceRule::JoinArgs(indices) => {
                let mut space = Some(Space::Proof);
                for index in indices {
                    let Some(argument) = arguments.get(*index as usize) else {
                        return Ok(None);
                    };
                    let argument_space = self.space_of_at(context, argument, depth + 1)?;
                    space = join_space(space, argument_space);
                }
                Ok(space)
            }
        }
    }

    // ===================== 签名校验 =====================

    fn validate(&self) -> Result<(), CheckError> {
        let empty = Context::new();
        for (name, declaration) in self.signature.iter_consts() {
            match declaration {
                ConstDecl::Axiom { ty, .. } => {
                    self.require_sort_at(&empty, ty, 0).map_err(|error| {
                        CheckError::InvalidDeclaration {
                            name: name.clone(),
                            reason: format!("公理类型不合法：{}", error),
                        }
                    })?;
                }
                ConstDecl::Definition {
                    ty,
                    body,
                    transparency,
                } => {
                    self.require_sort_at(&empty, ty, 0).map_err(|error| {
                        CheckError::InvalidDeclaration {
                            name: name.clone(),
                            reason: format!("定义的类型不合法：{}", error),
                        }
                    })?;
                    self.check_at(&empty, body, ty, 0).map_err(|error| {
                        CheckError::InvalidDeclaration {
                            name: name.clone(),
                            reason: format!("定义的体不满足声明类型：{}", error),
                        }
                    })?;
                    if *transparency == Transparency::Transparent && body.contains_const(name) {
                        return Err(CheckError::InvalidDeclaration {
                            name: name.clone(),
                            reason: "transparent 定义不能引用自身；结构递归用递归子表达"
                                .to_string(),
                        });
                    }
                }
                ConstDecl::Family { .. } | ConstDecl::Constructor { .. } => {}
            }
        }
        for (_, inductive) in self.signature.iter_inductives() {
            self.validate_inductive(inductive)?;
        }
        self.validate_transparent_acyclic()
    }

    fn validate_inductive(
        &self,
        inductive: &Inductive,
    ) -> Result<(), CheckError> {
        let name = inductive.family.clone();
        let empty = Context::new();
        let mut context = empty.clone();
        for (index, (binder, ty)) in inductive
            .params
            .iter()
            .zip(inductive.param_types.iter())
            .enumerate()
        {
            self.require_sort_at(&context, ty, 0).map_err(|error| {
                CheckError::InvalidDeclaration {
                    name: name.clone(),
                    reason: format!("第 {} 个索引参数的类型不合法：{}", index, error),
                }
            })?;
            context = context.push_binder(binder, ty.clone());
        }
        self.require_sort_at(&empty, &inductive.family_type(), 0)
            .map_err(|error| CheckError::InvalidDeclaration {
                name: name.clone(),
                reason: format!("族类型不合法：{}", error),
            })?;
        for constructor in &inductive.ctors {
            self.validate_constructor(inductive, constructor)?;
        }
        Ok(())
    }

    fn validate_constructor(
        &self,
        inductive: &Inductive,
        constructor: &Constructor,
    ) -> Result<(), CheckError> {
        let name = constructor.name.clone();
        let mut context = Context::new();
        for (index, (binder, ty)) in constructor
            .binders
            .iter()
            .zip(constructor.binder_types.iter())
            .enumerate()
        {
            self.require_sort_at(&context, ty, 0).map_err(|error| {
                CheckError::InvalidDeclaration {
                    name: name.clone(),
                    reason: format!("第 {} 个自由索引变量的类型不合法：{}", index, error),
                }
            })?;
            context = context.push_binder(binder, ty.clone());
        }
        for (index, (binder, ty)) in constructor
            .fields
            .iter()
            .zip(constructor.field_types.iter())
            .enumerate()
        {
            let level = self.require_sort_at(&context, ty, 0).map_err(|error| {
                CheckError::InvalidDeclaration {
                    name: name.clone(),
                    reason: format!("第 {} 个字段的类型不合法：{}", index, error),
                }
            })?;
            if level.level() > inductive.level.level() {
                return Err(CheckError::InvalidDeclaration {
                    name: name.clone(),
                    reason: format!(
                        "第 {} 个字段位于宇宙 {}，超过族所在的 {}",
                        index, level, inductive.level
                    ),
                });
            }
            self.check_field_positivity(&inductive.family, ty)?;
            context = context.push_binder(binder, ty.clone());
        }
        if constructor.indices.len() != inductive.params.len() {
            return Err(CheckError::ConstructorResultNotFamily {
                ctor: name,
                found: Term::apps(
                    Term::Const(inductive.family.clone()),
                    constructor.indices.clone(),
                ),
            });
        }
        for index in &constructor.indices {
            if index.contains_const(&inductive.family) {
                return Err(CheckError::PositiveOccurrence {
                    family: inductive.family.clone(),
                    detail: "族出现在自己的索引表达式里".to_string(),
                });
            }
        }
        for (position, index) in constructor.indices.iter().enumerate() {
            let actual = self.infer_at(&context, index, 0).map_err(|error| {
                CheckError::InvalidDeclaration {
                    name: name.clone(),
                    reason: format!("第 {} 个结果索引不合法：{}", position, error),
                }
            })?;
            let expected = Term::instantiate(
                &inductive.param_types[position],
                &constructor.indices[..position],
            );
            if !is_defeq(self, &context, &actual, &expected)? {
                return Err(CheckError::ConstructorIndexMismatch {
                    ctor: name,
                    expected,
                    found: actual,
                });
            }
        }
        Ok(())
    }

    fn check_field_positivity(
        &self,
        family: &ConstId,
        ty: &Term,
    ) -> Result<(), CheckError> {
        match ty {
            Term::Pi(_, domain, codomain) => {
                if domain.contains_const(family) {
                    return Err(CheckError::PositiveOccurrence {
                        family: family.clone(),
                        detail: format!("族出现在 Π 的负位置：{}", domain),
                    });
                }
                self.check_field_positivity(family, codomain)
            }
            _ => {
                let (head, arguments) = ty.head_arguments();
                if let Term::Const(name) = head {
                    if name == family {
                        if arguments
                            .iter()
                            .any(|argument| argument.contains_const(family))
                        {
                            return Err(CheckError::PositiveOccurrence {
                                family: family.clone(),
                                detail: format!("族出现在自己的索引实参里：{}", ty),
                            });
                        }
                        return Ok(());
                    }
                }
                if ty.contains_const(family) {
                    return Err(CheckError::PositiveOccurrence {
                        family: family.clone(),
                        detail: format!("族出现在非严格正的容器里：{}", ty),
                    });
                }
                Ok(())
            }
        }
    }

    fn validate_transparent_acyclic(&self) -> Result<(), CheckError> {
        let mut graph: BTreeMap<ConstId, Vec<ConstId>> = BTreeMap::new();
        for (name, declaration) in self.signature.iter_consts() {
            if let ConstDecl::Definition {
                body,
                transparency: Transparency::Transparent,
                ..
            } = declaration
            {
                let mut references = Vec::new();
                body.collect_consts(&mut references);
                graph.insert(name.clone(), references);
            }
        }
        let mut states: BTreeMap<ConstId, VisitState> = BTreeMap::new();
        for name in graph.keys() {
            self.visit_transparent(name, &graph, &mut states)?;
        }
        Ok(())
    }

    fn visit_transparent(
        &self,
        name: &ConstId,
        graph: &BTreeMap<ConstId, Vec<ConstId>>,
        states: &mut BTreeMap<ConstId, VisitState>,
    ) -> Result<(), CheckError> {
        match states.get(name) {
            Some(VisitState::Done) => return Ok(()),
            Some(VisitState::Visiting) => {
                return Err(CheckError::InvalidDeclaration {
                    name: name.clone(),
                    reason: "transparent 定义之间存在循环；结构递归用递归子表达".to_string(),
                })
            }
            None => {}
        }
        states.insert(name.clone(), VisitState::Visiting);
        if let Some(references) = graph.get(name) {
            for reference in references {
                if graph.contains_key(reference) {
                    self.visit_transparent(reference, graph, states)?;
                }
            }
        }
        states.insert(name.clone(), VisitState::Done);
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Visiting,
    Done,
}
