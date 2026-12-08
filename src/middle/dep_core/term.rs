//! RFC-011c §5.1 的核心项表示（A-01）
//!
//! 一套项语言：类型、命题、证明、程序都是 [Term]；Type_i 是 [Term::Sort]。
//! 绑定用 de Bruijn 索引：[Term::Var] 的 0 是当前作用域最内层的绑定。名字只用于
//! 诊断与显示，不参与相等判定。
//!
//! 作用域约定（全部由本模块的移位/替换函数维持）：
//!
//! - [Term::Pi]/[Term::Lam]：domain 在被遍历到的绑定深度，codomain/body 多一层绑定；
//! - [Term::RecordType]：第 i 个字段的类型可引用前 i 个字段（望远镜）；
//! - [Term::Record]：字段值都在外层作用域，不互相引用；
//! - [Term::Rec]：motive/cases/scrutinee 都在外层作用域。

use std::fmt;
use std::rc::Rc;

/// 宇宙层 i（Type_i）。
pub type Level = u32;

/// 宇宙 Type_i。
///
/// 源级只写 Type；层由 elaboration 推断或由声明给出。宇宙只有一套，space 是用途读数。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Universe(Level);

impl Universe {
    /// Type_0。
    pub const ZERO: Universe = Universe(0);

    /// 构造第 level 层宇宙。
    pub const fn new(level: Level) -> Self {
        Universe(level)
    }

    /// 取出层号。
    pub const fn level(self) -> Level {
        self.0
    }

    /// 两个宇宙层的上界。
    pub const fn max(
        self,
        other: Universe,
    ) -> Universe {
        Universe(if self.0 >= other.0 { self.0 } else { other.0 })
    }

    /// 后继层：Type_i : Type_{i+1}。
    pub const fn succ(self) -> Universe {
        Universe(self.0 + 1)
    }
}

impl fmt::Display for Universe {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        if self.0 == 0 {
            write!(f, "Type")
        } else {
            write!(f, "Type_{}", self.0)
        }
    }
}

/// 用途读数（RFC-011c §5.1）。
///
/// space 是项的读数，不是第二套类型：Data 有运行期表示，Proof 是证明/命题值，
/// TypeLevel 是类型与类型构造子（整体擦除）。内核只接受这三种读数。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Space {
    /// 运行期数据。
    Data,
    /// 命题/证明值；同类型的两项在定义相等下不可区分。
    Proof,
    /// 类型与类型构造子；整体擦除。
    TypeLevel,
}

/// 两个用途读数的上界（RFC-011c §5.1 的 join）。
///
/// Data 支配，其次 TypeLevel，全 Proof 才是 Proof；未知读数传播为未知。
pub fn join_space(
    left: Option<Space>,
    right: Option<Space>,
) -> Option<Space> {
    match (left, right) {
        (Some(Space::Data), _) | (_, Some(Space::Data)) => Some(Space::Data),
        (None, _) | (_, None) => None,
        (Some(Space::TypeLevel), _) | (_, Some(Space::TypeLevel)) => Some(Space::TypeLevel),
        (Some(Space::Proof), Some(Space::Proof)) => Some(Space::Proof),
    }
}

/// 绑定：名字（诊断用）与隐式标记。
///
/// 隐式绑定由 elaboration 插入实参；内核不区分显隐，只按 Π 检查应用。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Binder {
    name: Option<String>,
    implicit: bool,
}

impl Binder {
    /// 具名显式绑定。
    pub fn named(name: impl Into<String>) -> Self {
        Binder {
            name: Some(name.into()),
            implicit: false,
        }
    }

    /// 匿名显式绑定（无法从源级命名的绑定，如动机参数）。
    pub fn anonymous() -> Self {
        Binder {
            name: None,
            implicit: false,
        }
    }

    /// 设置隐式标记。
    pub fn with_implicit(
        mut self,
        implicit: bool,
    ) -> Self {
        self.implicit = implicit;
        self
    }

    /// 名字（若有）。
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// 是否隐式。
    pub fn is_implicit(&self) -> bool {
        self.implicit
    }
}

/// 全局常量名。
///
/// 常量按名字相等；签名负责把名字映射到声明。名字进诊断，索引进项。
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ConstId(Rc<str>);

impl ConstId {
    /// 用名字构造常量标识。
    pub fn new(name: impl Into<Rc<str>>) -> Self {
        ConstId(name.into())
    }

    /// 名字。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for ConstId {
    fn from(name: &str) -> Self {
        ConstId::new(name)
    }
}

impl From<String> for ConstId {
    fn from(name: String) -> Self {
        ConstId::new(name)
    }
}

impl fmt::Display for ConstId {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// 元变量标识（只出现在 elaboration 中间态；内核拒绝）。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct MetaId(pub u32);

impl fmt::Display for MetaId {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        write!(f, "?{}", self.0)
    }
}

/// 记录/Σ 的字段声明。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FieldType {
    /// 字段名。
    pub name: String,
    /// 字段类型；作用域为外层上下文加前序字段。
    pub ty: Term,
}

impl FieldType {
    /// 构造字段声明。
    pub fn new(
        name: impl Into<String>,
        ty: Term,
    ) -> Self {
        FieldType {
            name: name.into(),
            ty,
        }
    }
}

/// 记录值的字段。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FieldValue {
    /// 字段名。
    pub name: String,
    /// 字段值；在外层作用域。
    pub value: Term,
}

impl FieldValue {
    /// 构造记录字段值。
    pub fn new(
        name: impl Into<String>,
        value: Term,
    ) -> Self {
        FieldValue {
            name: name.into(),
            value,
        }
    }
}

/// 递归子应用（RFC-011c §5.3）。
///
/// rec 按构造子分派：cases 与族的构造子一一对应；motive 抽象族的全部头部参数
/// （索引）与被消去的值。scrutinee 为构造子应用时按 ι 归约。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Recursor {
    /// 归纳族常量。
    pub family: ConstId,
    /// 动机 (i_0..i_n) -> D(i..) -> Type_k。
    pub motive: Term,
    /// 每个构造子一个 case，顺序与声明一致。
    pub cases: Vec<Term>,
    /// 被消去的项。
    pub scrutinee: Term,
}

impl Recursor {
    /// 构造递归子应用。
    pub fn new(
        family: ConstId,
        motive: Term,
        cases: Vec<Term>,
        scrutinee: Term,
    ) -> Self {
        Recursor {
            family,
            motive,
            cases,
            scrutinee,
        }
    }
}

/// 核心项。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Term {
    /// de Bruijn 变量；0 是最内层绑定。
    Var(u32),
    /// 全局常量（定义/公理/构造子/归纳族）。
    Const(ConstId),
    /// 宇宙 Type_i。
    Sort(Universe),
    /// 依赖函数类型 (x : A) -> B。
    Pi(Binder, Rc<Term>, Rc<Term>),
    /// 函数 fun (x : A) => t；注解是核心项的一部分。
    Lam(Binder, Rc<Term>, Rc<Term>),
    /// 应用。
    App(Rc<Term>, Rc<Term>),
    /// 记录/Σ 类型；字段类型是望远镜。
    RecordType(Vec<FieldType>),
    /// 记录值。
    Record(Vec<FieldValue>),
    /// 字段投影；数字是字段序号。
    Proj(Rc<Term>, usize),
    /// 递归子应用。
    Rec(Rc<Recursor>),
    /// 元变量（elaboration 中间态）。
    Meta(MetaId),
}

impl Term {
    /// de Bruijn 变量。
    pub fn var(index: u32) -> Term {
        Term::Var(index)
    }

    /// 全局常量引用。
    pub fn constant(name: impl Into<ConstId>) -> Term {
        Term::Const(name.into())
    }

    /// 宇宙。
    pub fn sort(level: Level) -> Term {
        Term::Sort(Universe::new(level))
    }

    /// 依赖函数类型。
    pub fn pi(
        binder: Binder,
        domain: Term,
        codomain: Term,
    ) -> Term {
        Term::Pi(binder, Rc::new(domain), Rc::new(codomain))
    }

    /// 函数。
    pub fn lam(
        binder: Binder,
        domain: Term,
        body: Term,
    ) -> Term {
        Term::Lam(binder, Rc::new(domain), Rc::new(body))
    }

    /// 应用。
    pub fn app(
        function: Term,
        argument: Term,
    ) -> Term {
        Term::App(Rc::new(function), Rc::new(argument))
    }

    /// 多元应用：apps(f, a, b) 等价于 f a b。
    pub fn apps(
        function: Term,
        arguments: impl IntoIterator<Item = Term>,
    ) -> Term {
        let mut result = function;
        for argument in arguments {
            result = Term::app(result, argument);
        }
        result
    }

    /// 记录/Σ 类型。
    pub fn record_type(fields: Vec<FieldType>) -> Term {
        Term::RecordType(fields)
    }

    /// 记录值。
    pub fn record(fields: Vec<FieldValue>) -> Term {
        Term::Record(fields)
    }

    /// 字段投影。
    pub fn proj(
        record: Term,
        field: usize,
    ) -> Term {
        Term::Proj(Rc::new(record), field)
    }

    /// 递归子应用。
    pub fn rec(
        family: ConstId,
        motive: Term,
        cases: Vec<Term>,
        scrutinee: Term,
    ) -> Term {
        Term::Rec(Rc::new(Recursor::new(family, motive, cases, scrutinee)))
    }

    /// 元变量。
    pub fn meta(id: MetaId) -> Term {
        Term::Meta(id)
    }

    /// 若项是常量引用则返回名字。
    pub fn as_const(&self) -> Option<&ConstId> {
        match self {
            Term::Const(id) => Some(id),
            _ => None,
        }
    }

    /// 剥掉应用，返回头部与实参。
    pub fn head_arguments(&self) -> (&Term, Vec<&Term>) {
        let mut arguments = Vec::new();
        let mut head = self;
        while let Term::App(function, argument) = head {
            arguments.push(argument.as_ref());
            head = function.as_ref();
        }
        arguments.reverse();
        (head, arguments)
    }

    /// 项中是否出现某个常量。
    pub fn contains_const(
        &self,
        id: &ConstId,
    ) -> bool {
        match self {
            Term::Const(found) => found == id,
            Term::Var(_) | Term::Sort(_) | Term::Meta(_) => false,
            Term::Pi(_, domain, codomain) | Term::Lam(_, domain, codomain) => {
                domain.contains_const(id) || codomain.contains_const(id)
            }
            Term::App(function, argument) => {
                function.contains_const(id) || argument.contains_const(id)
            }
            Term::RecordType(fields) => fields.iter().any(|field| field.ty.contains_const(id)),
            Term::Record(fields) => fields.iter().any(|field| field.value.contains_const(id)),
            Term::Proj(record, _) => record.contains_const(id),
            Term::Rec(recursor) => {
                recursor.motive.contains_const(id)
                    || recursor.cases.iter().any(|case| case.contains_const(id))
                    || recursor.scrutinee.contains_const(id)
            }
        }
    }

    /// 收集项中出现的全部常量。
    pub fn collect_consts(
        &self,
        found: &mut Vec<ConstId>,
    ) {
        match self {
            Term::Const(id) => found.push(id.clone()),
            Term::Var(_) | Term::Sort(_) | Term::Meta(_) => {}
            Term::Pi(_, domain, codomain) | Term::Lam(_, domain, codomain) => {
                domain.collect_consts(found);
                codomain.collect_consts(found);
            }
            Term::App(function, argument) => {
                function.collect_consts(found);
                argument.collect_consts(found);
            }
            Term::RecordType(fields) => {
                for field in fields {
                    field.ty.collect_consts(found);
                }
            }
            Term::Record(fields) => {
                for field in fields {
                    field.value.collect_consts(found);
                }
            }
            Term::Proj(record, _) => record.collect_consts(found),
            Term::Rec(recursor) => {
                recursor.motive.collect_consts(found);
                for case in &recursor.cases {
                    case.collect_consts(found);
                }
                recursor.scrutinee.collect_consts(found);
            }
        }
    }

    /// 项中是否出现某个元变量。
    pub fn contains_meta(
        &self,
        id: MetaId,
    ) -> bool {
        match self {
            Term::Meta(found) => *found == id,
            Term::Var(_) | Term::Sort(_) | Term::Const(_) => false,
            Term::Pi(_, domain, codomain) | Term::Lam(_, domain, codomain) => {
                domain.contains_meta(id) || codomain.contains_meta(id)
            }
            Term::App(function, argument) => {
                function.contains_meta(id) || argument.contains_meta(id)
            }
            Term::RecordType(fields) => fields.iter().any(|field| field.ty.contains_meta(id)),
            Term::Record(fields) => fields.iter().any(|field| field.value.contains_meta(id)),
            Term::Proj(record, _) => record.contains_meta(id),
            Term::Rec(recursor) => {
                recursor.motive.contains_meta(id)
                    || recursor.cases.iter().any(|case| case.contains_meta(id))
                    || recursor.scrutinee.contains_meta(id)
            }
        }
    }

    /// 第一个出现的元变量（诊断与内核拒绝用）。
    pub fn first_meta(&self) -> Option<MetaId> {
        match self {
            Term::Meta(id) => Some(*id),
            Term::Var(_) | Term::Sort(_) | Term::Const(_) => None,
            Term::Pi(_, domain, codomain) | Term::Lam(_, domain, codomain) => {
                domain.first_meta().or_else(|| codomain.first_meta())
            }
            Term::App(function, argument) => {
                function.first_meta().or_else(|| argument.first_meta())
            }
            Term::RecordType(fields) => fields.iter().find_map(|field| field.ty.first_meta()),
            Term::Record(fields) => fields.iter().find_map(|field| field.value.first_meta()),
            Term::Proj(record, _) => record.first_meta(),
            Term::Rec(recursor) => recursor
                .motive
                .first_meta()
                .or_else(|| recursor.cases.iter().find_map(Term::first_meta))
                .or_else(|| recursor.scrutinee.first_meta()),
        }
    }

    /// 在 cutoff 之上把所有自由变量上移 delta。
    pub fn shift(
        &self,
        cutoff: u32,
        delta: u32,
    ) -> Term {
        if delta == 0 {
            return self.clone();
        }
        match self {
            Term::Var(index) => {
                if *index >= cutoff {
                    Term::Var(index + delta)
                } else {
                    Term::Var(*index)
                }
            }
            Term::Const(id) => Term::Const(id.clone()),
            Term::Sort(level) => Term::Sort(*level),
            Term::Meta(id) => Term::Meta(*id),
            Term::Pi(binder, domain, codomain) => Term::Pi(
                binder.clone(),
                Rc::new(domain.shift(cutoff, delta)),
                Rc::new(codomain.shift(cutoff + 1, delta)),
            ),
            Term::Lam(binder, domain, body) => Term::Lam(
                binder.clone(),
                Rc::new(domain.shift(cutoff, delta)),
                Rc::new(body.shift(cutoff + 1, delta)),
            ),
            Term::App(function, argument) => Term::App(
                Rc::new(function.shift(cutoff, delta)),
                Rc::new(argument.shift(cutoff, delta)),
            ),
            Term::RecordType(fields) => Term::RecordType(
                fields
                    .iter()
                    .enumerate()
                    .map(|(index, field)| FieldType {
                        name: field.name.clone(),
                        ty: field.ty.shift(cutoff + index as u32, delta),
                    })
                    .collect(),
            ),
            Term::Record(fields) => Term::Record(
                fields
                    .iter()
                    .map(|field| FieldValue {
                        name: field.name.clone(),
                        value: field.value.shift(cutoff, delta),
                    })
                    .collect(),
            ),
            Term::Proj(record, field) => Term::Proj(Rc::new(record.shift(cutoff, delta)), *field),
            Term::Rec(recursor) => Term::Rec(Rc::new(Recursor {
                family: recursor.family.clone(),
                motive: recursor.motive.shift(cutoff, delta),
                cases: recursor
                    .cases
                    .iter()
                    .map(|case| case.shift(cutoff, delta))
                    .collect(),
                scrutinee: recursor.scrutinee.shift(cutoff, delta),
            })),
        }
    }

    /// 用 argument 替换最内层绑定（Var(0)），并让其余变量下移一层。
    ///
    /// body 的作用域是「外层上下文 + 一个绑定」；结果在外层上下文。
    pub fn subst_top(
        body: &Term,
        argument: &Term,
    ) -> Term {
        subst_top_at(body, argument, 0)
    }

    /// 用 arguments 同时替换最内层 arguments.len() 个绑定。
    ///
    /// 实参列表的第一个元素对应最外层绑定；例如望远镜 (x : A), (y : B) 的实例化参数
    /// 顺序是 x 在前、y 在后。
    pub fn instantiate(
        body: &Term,
        arguments: &[Term],
    ) -> Term {
        let mut result = body.clone();
        for argument in arguments.iter().rev() {
            result = Term::subst_top(&result, argument);
        }
        result
    }

    /// 项的自由变量（相对当前作用域，0 是最内层）。
    pub fn free_variables(&self) -> Vec<u32> {
        let mut variables = Vec::new();
        collect_free_variables(self, 0, &mut variables);
        variables.sort_unstable();
        variables.dedup();
        variables
    }
}

fn subst_top_at(
    body: &Term,
    argument: &Term,
    depth: u32,
) -> Term {
    match body {
        Term::Var(index) => {
            if *index == depth {
                argument.shift(0, depth)
            } else if *index > depth {
                Term::Var(index - 1)
            } else {
                Term::Var(*index)
            }
        }
        Term::Const(id) => Term::Const(id.clone()),
        Term::Sort(level) => Term::Sort(*level),
        Term::Meta(id) => Term::Meta(*id),
        Term::Pi(binder, domain, codomain) => Term::Pi(
            binder.clone(),
            Rc::new(subst_top_at(domain, argument, depth)),
            Rc::new(subst_top_at(codomain, argument, depth + 1)),
        ),
        Term::Lam(binder, domain, body) => Term::Lam(
            binder.clone(),
            Rc::new(subst_top_at(domain, argument, depth)),
            Rc::new(subst_top_at(body, argument, depth + 1)),
        ),
        Term::App(function, arg) => Term::App(
            Rc::new(subst_top_at(function, argument, depth)),
            Rc::new(subst_top_at(arg, argument, depth)),
        ),
        Term::RecordType(fields) => Term::RecordType(
            fields
                .iter()
                .enumerate()
                .map(|(index, field)| FieldType {
                    name: field.name.clone(),
                    ty: subst_top_at(&field.ty, argument, depth + index as u32),
                })
                .collect(),
        ),
        Term::Record(fields) => Term::Record(
            fields
                .iter()
                .map(|field| FieldValue {
                    name: field.name.clone(),
                    value: subst_top_at(&field.value, argument, depth),
                })
                .collect(),
        ),
        Term::Proj(record, field) => {
            Term::Proj(Rc::new(subst_top_at(record, argument, depth)), *field)
        }
        Term::Rec(recursor) => Term::Rec(Rc::new(Recursor {
            family: recursor.family.clone(),
            motive: subst_top_at(&recursor.motive, argument, depth),
            cases: recursor
                .cases
                .iter()
                .map(|case| subst_top_at(case, argument, depth))
                .collect(),
            scrutinee: subst_top_at(&recursor.scrutinee, argument, depth),
        })),
    }
}

fn collect_free_variables(
    term: &Term,
    depth: u32,
    variables: &mut Vec<u32>,
) {
    match term {
        Term::Var(index) => {
            if *index >= depth {
                variables.push(index - depth);
            }
        }
        Term::Const(_) | Term::Sort(_) | Term::Meta(_) => {}
        Term::Pi(_, domain, codomain) | Term::Lam(_, domain, codomain) => {
            collect_free_variables(domain, depth, variables);
            collect_free_variables(codomain, depth + 1, variables);
        }
        Term::App(function, argument) => {
            collect_free_variables(function, depth, variables);
            collect_free_variables(argument, depth, variables);
        }
        Term::RecordType(fields) => {
            for (index, field) in fields.iter().enumerate() {
                collect_free_variables(&field.ty, depth + index as u32, variables);
            }
        }
        Term::Record(fields) => {
            for field in fields {
                collect_free_variables(&field.value, depth, variables);
            }
        }
        Term::Proj(record, _) => collect_free_variables(record, depth, variables),
        Term::Rec(recursor) => {
            collect_free_variables(&recursor.motive, depth, variables);
            for case in &recursor.cases {
                collect_free_variables(case, depth, variables);
            }
            collect_free_variables(&recursor.scrutinee, depth, variables);
        }
    }
}

fn write_operand(
    f: &mut fmt::Formatter<'_>,
    term: &Term,
) -> fmt::Result {
    if matches!(
        term,
        Term::Pi(_, _, _)
            | Term::Lam(_, _, _)
            | Term::App(_, _)
            | Term::RecordType(_)
            | Term::Record(_)
            | Term::Proj(_, _)
            | Term::Rec(_)
    ) {
        write!(f, "({term})")
    } else {
        write!(f, "{term}")
    }
}

impl fmt::Display for Term {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            Term::Var(index) => write!(f, "#{index}"),
            Term::Const(id) => write!(f, "{id}"),
            Term::Sort(level) => write!(f, "{level}"),
            Term::Pi(binder, domain, codomain) => match binder.name() {
                Some(name) => write!(f, "({name} : {domain}) -> {codomain}"),
                None => write!(f, "({domain}) -> {codomain}"),
            },
            Term::Lam(binder, domain, body) => match binder.name() {
                Some(name) => write!(f, "fun {name} : {domain} => {body}"),
                None => write!(f, "fun _ : {domain} => {body}"),
            },
            Term::App(function, argument) => {
                write_operand(f, function)?;
                f.write_str(" ")?;
                write_operand(f, argument)
            }
            Term::RecordType(fields) => {
                f.write_str("{ ")?;
                for (index, field) in fields.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{} : {}", field.name, field.ty)?;
                }
                f.write_str(" }")
            }
            Term::Record(fields) => {
                f.write_str("{ ")?;
                for (index, field) in fields.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{} = {}", field.name, field.value)?;
                }
                f.write_str(" }")
            }
            Term::Proj(record, field) => {
                write_operand(f, record)?;
                write!(f, ".{field}")
            }
            Term::Rec(recursor) => write!(
                f,
                "rec({}, {}, [{}], {})",
                recursor.family,
                recursor.motive,
                recursor
                    .cases
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
                recursor.scrutinee
            ),
            Term::Meta(id) => write!(f, "{id}"),
        }
    }
}
