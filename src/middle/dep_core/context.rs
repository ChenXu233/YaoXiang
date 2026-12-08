//! 类型上下文 Γ（A-01）
//!
//! Γ 只有一种绑定：变量绑定。命题假设就是 Proof 类型的变量（RFC-011c §5.1、§5.8）。
//! 条目保存的是绑定时刻之前的作用域里的类型；取用时按 de Bruijn 索引移位到当前
//! 作用域。

use crate::middle::dep_core::term::{Binder, Term};

/// 上下文条目。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    /// 变量名（诊断用）。
    pub name: String,
    /// 变量类型；作用域是该绑定之前的上下文。
    pub ty: Term,
    /// 是否隐式绑定（elaboration 按此插入实参）。
    pub implicit: bool,
}

impl Entry {
    /// 构造条目。
    pub fn new(
        name: impl Into<String>,
        ty: Term,
        implicit: bool,
    ) -> Self {
        Entry {
            name: name.into(),
            ty,
            implicit,
        }
    }
}

/// 类型上下文 Γ。
///
/// 条目按加入顺序保存；Var(0) 是最后一个条目。空上下文写作 ·。
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Context {
    entries: Vec<Entry>,
}

impl Context {
    /// 空上下文。
    pub fn new() -> Self {
        Context {
            entries: Vec::new(),
        }
    }

    /// 追加一个绑定，返回新上下文。
    ///
    /// ty 必须在当前上下文里合法。
    pub fn push(
        &self,
        name: impl Into<String>,
        ty: Term,
        implicit: bool,
    ) -> Context {
        let mut entries = self.entries.clone();
        entries.push(Entry::new(name, ty, implicit));
        Context { entries }
    }

    /// 按绑定追加。
    pub fn push_binder(
        &self,
        binder: &Binder,
        ty: Term,
    ) -> Context {
        self.push(binder.name().unwrap_or("_"), ty, binder.is_implicit())
    }

    /// 绑定数量。
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 是否为空上下文。
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 按 de Bruijn 索引查找条目；返回的条目类型未移位。
    pub fn entry(
        &self,
        index: u32,
    ) -> Option<&Entry> {
        let position = self.entries.len().checked_sub(index as usize + 1)?;
        self.entries.get(position)
    }

    /// 按 de Bruijn 索引查找类型，并移位到当前作用域。
    pub fn lookup(
        &self,
        index: u32,
    ) -> Option<Term> {
        self.entry(index).map(|entry| entry.ty.shift(0, index + 1))
    }

    /// 最内层条目的名字（诊断用）。
    pub fn last_name(&self) -> Option<&str> {
        self.entries.last().map(|entry| entry.name.as_str())
    }

    /// 从最外层到最内层遍历条目。
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter()
    }
}
