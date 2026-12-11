//! 义务生成：把规格变成内核可检查的目标（C-01）
//!
//! 一个义务是「在 Γ 下证明 P」或「在 Γ 下检查 t 对 T」；候选证明/实现是
//! **不可信输入**，与目标分开存放。目标来自 [Spec]，上下文来自调用方；
//! 原型不解析 surface 语法，也不把 `ConstExpr` 伪装成核心项。
//!
//! 规则来源：RFC-027 §2.3（义务生成）、§4（Kernel::check）、
//! RFC-011c §5.8（Γ 与内核入口）。

use std::fmt;

use crate::middle::dep_core::context::Context;
use crate::middle::dep_core::signature::{ConstDecl, Signature};
use crate::middle::dep_core::term::{ConstId, Term};
use crate::util::span::Span;

/// 义务编号（集合内稳定，不跨集合复用）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ObligationId(u64);

impl ObligationId {
    /// 序号（从 0 开始）。
    pub fn index(self) -> u64 {
        self.0
    }
}

impl fmt::Display for ObligationId {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// 内核要检查的目标。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Goal {
    /// 证明命题（Proof 读数）。
    Prove(Term),
    /// 检查候选项对期望类型（任意读数；Proof 读数走 `check_proof`）。
    Check(Term),
}

impl Goal {
    /// 命题形态（`Prove` 才有）。
    pub fn proposition(&self) -> Option<&Term> {
        match self {
            Goal::Prove(proposition) => Some(proposition),
            Goal::Check(_) => None,
        }
    }

    /// 期望类型形态（`Check` 才有）。
    pub fn expected_type(&self) -> Option<&Term> {
        match self {
            Goal::Check(ty) => Some(ty),
            Goal::Prove(_) => None,
        }
    }

    /// 诊断用的目标文本：命题本身，或「候选对 T」。
    pub fn display_text(&self) -> String {
        match self {
            Goal::Prove(proposition) => proposition.to_string(),
            Goal::Check(ty) => format!("候选对 {ty}"),
        }
    }
}

/// 义务的来源（诊断与证明状态用）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ObligationOrigin {
    /// 一条具名规格。
    Spec { name: String },
    /// 函数参数的前置类型。
    Precondition { function: String, parameter: String },
    /// 函数返回的后置类型。
    Postcondition { function: String },
    /// 类型/类型族的良构性。
    TypeWellFormed { name: String },
}

impl fmt::Display for ObligationOrigin {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            ObligationOrigin::Spec { name } => write!(f, "规格 {name}"),
            ObligationOrigin::Precondition {
                function,
                parameter,
            } => write!(f, "前置 {function}({parameter})"),
            ObligationOrigin::Postcondition { function } => write!(f, "后置 {function}"),
            ObligationOrigin::TypeWellFormed { name } => write!(f, "类型良构 {name}"),
        }
    }
}

/// 一个待检查义务。
#[derive(Clone, Debug)]
pub struct Obligation {
    id: ObligationId,
    goal: Goal,
    context: Context,
    candidate: Option<Term>,
    origin: ObligationOrigin,
    span: Span,
}

impl Obligation {
    /// 编号。
    pub fn id(&self) -> ObligationId {
        self.id
    }

    /// 目标。
    pub fn goal(&self) -> &Goal {
        &self.goal
    }

    /// 检查该目标的上下文 Γ。
    pub fn context(&self) -> &Context {
        &self.context
    }

    /// producer 的候选证明/实现（不可信）。
    pub fn candidate(&self) -> Option<&Term> {
        self.candidate.as_ref()
    }

    /// 来源。
    pub fn origin(&self) -> &ObligationOrigin {
        &self.origin
    }

    /// 源码位置。
    pub fn span(&self) -> Span {
        self.span
    }
}

/// 一条规格：目标 + 可选候选 + 上下文 + 位置。
#[derive(Clone, Debug)]
pub struct Spec {
    name: String,
    goal: Goal,
    context: Context,
    candidate: Option<Term>,
    origin: ObligationOrigin,
    span: Span,
}

impl Spec {
    /// 构造规格（空上下文、dummy 位置）。
    pub fn new(
        name: impl Into<String>,
        goal: Goal,
    ) -> Self {
        let name = name.into();
        Spec {
            origin: ObligationOrigin::Spec { name: name.clone() },
            name,
            goal,
            context: Context::new(),
            candidate: None,
            span: Span::dummy(),
        }
    }

    /// 带候选证明/实现。
    pub fn with_candidate(
        mut self,
        candidate: Term,
    ) -> Self {
        self.candidate = Some(candidate);
        self
    }

    /// 带上下文 Γ。
    pub fn with_context(
        mut self,
        context: Context,
    ) -> Self {
        self.context = context;
        self
    }

    /// 带源码位置。
    pub fn with_span(
        mut self,
        span: Span,
    ) -> Self {
        self.span = span;
        self
    }

    /// 带来源（前置/后置/类型良构）。
    pub fn with_origin(
        mut self,
        origin: ObligationOrigin,
    ) -> Self {
        self.origin = origin;
        self
    }

    /// 从已登记的核心定义生成义务：目标是「检查定义体对定义类型」。
    ///
    /// 这是原型在现有核心子集上的义务来源；surface 精化谓词到核心项的
    /// lowering 属 P1/P2，不在此假装接通。
    pub fn from_definition(
        signature: &Signature,
        name: &str,
    ) -> Option<Self> {
        let declaration = signature.const_decl(&ConstId::new(name))?;
        let ConstDecl::Definition { ty, body, .. } = declaration else {
            return None;
        };
        Some(Spec::new(name, Goal::Check(ty.clone())).with_candidate(body.clone()))
    }

    /// 规格名。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 目标。
    pub fn goal(&self) -> &Goal {
        &self.goal
    }

    /// 候选。
    pub fn candidate(&self) -> Option<&Term> {
        self.candidate.as_ref()
    }

    /// 上下文。
    pub fn context(&self) -> &Context {
        &self.context
    }

    /// 位置。
    pub fn span(&self) -> Span {
        self.span
    }

    /// 来源。
    pub fn origin(&self) -> &ObligationOrigin {
        &self.origin
    }
}

/// 义务集合：编号在集合内分配。
#[derive(Clone, Debug, Default)]
pub struct ObligationSet {
    obligations: Vec<Obligation>,
}

impl ObligationSet {
    /// 空集合。
    pub fn new() -> Self {
        ObligationSet {
            obligations: Vec::new(),
        }
    }

    /// 从规格集合生成义务；顺序即编号顺序。
    pub fn from_specs(specs: impl IntoIterator<Item = Spec>) -> Self {
        let mut set = ObligationSet::new();
        for spec in specs {
            set.push_spec(spec);
        }
        set
    }

    /// 追加一个规格。
    pub fn push_spec(
        &mut self,
        spec: Spec,
    ) {
        let id = ObligationId(self.obligations.len() as u64);
        self.obligations.push(Obligation {
            id,
            goal: spec.goal,
            context: spec.context,
            candidate: spec.candidate,
            origin: spec.origin,
            span: spec.span,
        });
    }

    /// 遍历义务。
    pub fn iter(&self) -> impl Iterator<Item = &Obligation> {
        self.obligations.iter()
    }

    /// 数量。
    pub fn len(&self) -> usize {
        self.obligations.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.obligations.is_empty()
    }
}
