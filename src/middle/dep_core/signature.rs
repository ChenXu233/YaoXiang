//! 常量、定义与归纳族签名（A-01）
//!
//! 签名是内核的信任面 TCB-1（RFC-011c §5.11）：公理、定义、构造子与归纳族都显式登记；
//! 内核在 [`crate::middle::dep_core::check::Kernel::new`] 里逐条校验声明。
//!
//! 归纳族的头部参数全部按索引处理（RFC-011c §5.3）：族类型是
//! `(p_0 : P_0) -> ... -> (p_n : P_n) -> Type_k`；构造子的自由索引变量隐式量化，
//! 结果索引引用这些自由变量与构造子字段。

use std::collections::BTreeMap;

use crate::middle::dep_core::error::CheckError;
use crate::middle::dep_core::term::{Binder, ConstId, Space, Term, Universe};
use crate::util::content_hash::ContentHash;

/// 定义是否参与 δ 展开。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Transparency {
    /// 可展开（核心只接受由递归子表达的结构递归）。
    Transparent,
    /// 不展开；在证明里等价于登记公理。
    Opaque,
}

/// 常量声明的形态。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ConstDecl {
    /// 公理/不透明类型常量；space 是用途读数登记。
    Axiom { ty: Term, space: Option<Space> },
    /// 定义：类型与体。
    Definition {
        ty: Term,
        body: Term,
        transparency: Transparency,
    },
    /// 归纳族的类型构造子。
    Family { ty: Term, family: ConstId },
    /// 构造子常量。
    Constructor {
        ty: Term,
        family: ConstId,
        index: usize,
    },
}

impl ConstDecl {
    /// 常量的类型。
    pub fn ty(&self) -> &Term {
        match self {
            ConstDecl::Axiom { ty, .. }
            | ConstDecl::Definition { ty, .. }
            | ConstDecl::Family { ty, .. }
            | ConstDecl::Constructor { ty, .. } => ty,
        }
    }
}

/// 用途读数模板（RFC-011c §5.1）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SpaceRule {
    /// 常量读数：族的居民固定是 Data/Proof/TypeLevel。
    Constant(Space),
    /// 实参读数的 join：`JoinArgs([0, 1])` 表示 And/Or 形态。
    JoinArgs(Vec<u32>),
}

/// 归纳族声明。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Inductive {
    /// 族名。
    pub family: ConstId,
    /// 头部参数（全部按索引处理）。
    pub params: Vec<Binder>,
    /// 参数类型；作用域为前序参数。
    pub param_types: Vec<Term>,
    /// 族所在的宇宙层：`D : ... -> Type_level`。
    pub level: Universe,
    /// 构造子；顺序即递归子 case 的顺序。
    pub ctors: Vec<Constructor>,
    /// 族居民（`D(args)` 的值）的用途读数模板。
    pub space: SpaceRule,
}

impl Inductive {
    /// 构造族声明。
    pub fn new(
        family: impl Into<ConstId>,
        params: Vec<Binder>,
        param_types: Vec<Term>,
        level: Universe,
        ctors: Vec<Constructor>,
        space: SpaceRule,
    ) -> Self {
        Inductive {
            family: family.into(),
            params,
            param_types,
            level,
            ctors,
            space,
        }
    }

    /// 族的常量类型：`(p_0 : P_0) -> ... -> Type_level`。
    pub fn family_type(&self) -> Term {
        let mut result = Term::Sort(self.level);
        for index in (0..self.params.len()).rev() {
            result = Term::pi(
                self.params[index].clone(),
                self.param_types[index].clone(),
                result,
            );
        }
        result
    }

    /// 族在自身参数作用域里的应用：`D(#p-1, ..., #0)`。
    pub fn family_applied(&self) -> Term {
        let arguments = (0..self.params.len())
            .rev()
            .map(|index| Term::var(index as u32));
        Term::apps(Term::Const(self.family.clone()), arguments)
    }
}

/// 构造子声明。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Constructor {
    /// 构造子名。
    pub name: ConstId,
    /// 自由索引变量（隐式量化）。
    pub binders: Vec<Binder>,
    /// 自由索引变量的类型；作用域为前序 binders。
    pub binder_types: Vec<Term>,
    /// 字段（数据/证明/类型级字段都在核心项里）。
    pub fields: Vec<Binder>,
    /// 字段类型；作用域为 binders 加前序 fields。
    pub field_types: Vec<Term>,
    /// 结果索引：族应用的全部实参；作用域为 binders 加 fields。
    pub indices: Vec<Term>,
}

impl Constructor {
    /// 构造构造子声明。
    pub fn new(
        name: impl Into<ConstId>,
        binders: Vec<Binder>,
        binder_types: Vec<Term>,
        fields: Vec<Binder>,
        field_types: Vec<Term>,
        indices: Vec<Term>,
    ) -> Self {
        Constructor {
            name: name.into(),
            binders,
            binder_types,
            fields,
            field_types,
            indices,
        }
    }

    /// 构造子的常量类型：`(binders) -> (fields) -> D(indices)`。
    pub fn ctor_type(
        &self,
        family: &ConstId,
    ) -> Term {
        let mut result = Term::apps(Term::Const(family.clone()), self.indices.clone());
        for index in (0..self.fields.len()).rev() {
            result = Term::pi(
                self.fields[index].clone(),
                self.field_types[index].clone(),
                result,
            );
        }
        for index in (0..self.binders.len()).rev() {
            result = Term::pi(
                self.binders[index].clone(),
                self.binder_types[index].clone(),
                result,
            );
        }
        result
    }
}

/// 签名：常量表与归纳族表。
#[derive(Clone, Default, Debug)]
pub struct Signature {
    consts: BTreeMap<ConstId, ConstDecl>,
    inductives: BTreeMap<ConstId, Inductive>,
    ctor_family: BTreeMap<ConstId, (ConstId, usize)>,
    opaque_audits: BTreeMap<ConstId, u64>,
}

impl Signature {
    /// 空签名。
    pub fn new() -> Self {
        Signature {
            consts: BTreeMap::new(),
            inductives: BTreeMap::new(),
            ctor_family: BTreeMap::new(),
            opaque_audits: BTreeMap::new(),
        }
    }

    /// 登记公理/不透明类型常量。
    pub fn declare_axiom(
        &mut self,
        name: impl Into<ConstId>,
        ty: Term,
        space: Option<Space>,
    ) -> Result<ConstId, CheckError> {
        let name = name.into();
        self.ensure_fresh(&name)?;
        self.consts
            .insert(name.clone(), ConstDecl::Axiom { ty, space });
        Ok(name)
    }

    /// 登记定义。
    pub fn declare_definition(
        &mut self,
        name: impl Into<ConstId>,
        ty: Term,
        body: Term,
        transparency: Transparency,
    ) -> Result<ConstId, CheckError> {
        let name = name.into();
        self.ensure_fresh(&name)?;
        self.consts.insert(
            name.clone(),
            ConstDecl::Definition {
                ty,
                body,
                transparency,
            },
        );
        Ok(name)
    }

    /// 登记归纳族（连同全部构造子）。
    pub fn declare_inductive(
        &mut self,
        inductive: Inductive,
    ) -> Result<ConstId, CheckError> {
        let family = inductive.family.clone();
        self.ensure_fresh(&family)?;
        for ctor in &inductive.ctors {
            self.ensure_fresh(&ctor.name)?;
        }
        let family_ty = inductive.family_type();
        self.consts.insert(
            family.clone(),
            ConstDecl::Family {
                ty: family_ty,
                family: family.clone(),
            },
        );
        for (index, ctor) in inductive.ctors.iter().enumerate() {
            let ctor_ty = ctor.ctor_type(&family);
            self.consts.insert(
                ctor.name.clone(),
                ConstDecl::Constructor {
                    ty: ctor_ty,
                    family: family.clone(),
                    index,
                },
            );
            self.ctor_family
                .insert(ctor.name.clone(), (family.clone(), index));
        }
        self.inductives.insert(family.clone(), inductive);
        Ok(family)
    }

    /// 审计一个 opaque 定义：记录类型与体的指纹，内核据此拒绝未登记或已漂移的 opaque 引用。
    pub fn audit_opaque(
        &mut self,
        name: &ConstId,
    ) -> Result<u64, CheckError> {
        let Some(declaration) = self.consts.get(name) else {
            return Err(CheckError::UnboundConstant { name: name.clone() });
        };
        let ConstDecl::Definition {
            ty,
            body,
            transparency: Transparency::Opaque,
        } = declaration
        else {
            return Err(CheckError::InvalidDeclaration {
                name: name.clone(),
                reason:
                    "只有 opaque 定义需要审计；transparent 定义参与 δ，公理用 declare_axiom 登记"
                        .to_string(),
            });
        };
        let fingerprint = opaque_fingerprint(name, ty, body);
        self.opaque_audits.insert(name.clone(), fingerprint);
        Ok(fingerprint)
    }

    /// 已登记的 opaque 审计指纹。
    pub fn opaque_audit(
        &self,
        name: &ConstId,
    ) -> Option<u64> {
        self.opaque_audits.get(name).copied()
    }

    /// 遍历已登记的 opaque 审计。
    pub fn iter_opaque_audits(&self) -> impl Iterator<Item = (&ConstId, &u64)> {
        self.opaque_audits.iter()
    }

    fn ensure_fresh(
        &self,
        name: &ConstId,
    ) -> Result<(), CheckError> {
        if self.consts.contains_key(name) {
            return Err(CheckError::DuplicateDeclaration { name: name.clone() });
        }
        Ok(())
    }

    /// 常量声明。
    pub fn const_decl(
        &self,
        name: &ConstId,
    ) -> Option<&ConstDecl> {
        self.consts.get(name)
    }

    /// 常量类型。
    pub fn const_type(
        &self,
        name: &ConstId,
    ) -> Option<&Term> {
        self.consts.get(name).map(ConstDecl::ty)
    }

    /// 归纳族。
    pub fn inductive(
        &self,
        family: &ConstId,
    ) -> Option<&Inductive> {
        self.inductives.get(family)
    }

    /// 构造子所属的族；
    pub fn inductive_of_ctor(
        &self,
        ctor: &ConstId,
    ) -> Option<&Inductive> {
        self.ctor_family
            .get(ctor)
            .and_then(|(family, _)| self.inductives.get(family))
    }

    /// 构造子在族里的序号（递归子 case 下标）。
    pub fn ctor_index(
        &self,
        ctor: &ConstId,
    ) -> Option<usize> {
        self.ctor_family.get(ctor).map(|(_, index)| *index)
    }

    /// 构造子是否属于指定族。
    pub fn ctor_of_family(
        &self,
        ctor: &ConstId,
    ) -> Option<&ConstId> {
        self.ctor_family.get(ctor).map(|(family, _)| family)
    }

    /// 遍历常量表。
    pub fn iter_consts(&self) -> impl Iterator<Item = (&ConstId, &ConstDecl)> {
        self.consts.iter()
    }

    /// 遍历归纳族表。
    pub fn iter_inductives(&self) -> impl Iterator<Item = (&ConstId, &Inductive)> {
        self.inductives.iter()
    }

    /// 已登记常量数（测试/诊断用）。
    pub fn const_count(&self) -> usize {
        self.consts.len()
    }
}

/// opaque 常量的跨进程稳定审计指纹：复用仓内唯一 SHA-256 单源 [`ContentHash`]，
/// 对名字、类型与体的规范表示取摘要并截前 8 字节大端整数。
pub fn opaque_fingerprint(
    name: &ConstId,
    ty: &Term,
    body: &Term,
) -> u64 {
    let canonical = format!("opaque|{}|{ty:?}|{body:?}", name.as_str());
    let digest = ContentHash::of_text(&canonical);
    let bytes = digest.as_bytes();
    u64::from_be_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
}
