//! 可跨模块携带的返回借用来源摘要 — RFC-009 §2.2 / RFC-009a 导出签名。
//!
//! 只保存符号性来源（相对形参序号/名 + 字段路径）与本地分析结论，不含 AST、
//! BrandId 或 CFG，供 `Export`、导入面与调用点所有权实例化共用同一模型。

use crate::util::span::Span;

/// 从根所有者到被借用位置的字段路径。本切片只认具名字段。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccessPath(Vec<String>);

impl AccessPath {
    pub fn root() -> Self {
        Self(Vec::new())
    }

    pub fn from_segments(segments: Vec<String>) -> Self {
        Self(segments)
    }

    pub fn append(
        &self,
        other: &Self,
    ) -> Self {
        let mut path = self.0.clone();
        path.extend(other.0.iter().cloned());
        Self(path)
    }

    pub fn push_field(
        &mut self,
        field: String,
    ) {
        self.0.push(field);
    }

    /// 两路径是否在根前缀处相交：根覆盖全部后代，兄弟字段互不重叠。
    pub fn overlaps(
        &self,
        other: &Self,
    ) -> bool {
        self.is_prefix_of(other) || other.is_prefix_of(self)
    }

    fn is_prefix_of(
        &self,
        other: &Self,
    ) -> bool {
        self.0.len() <= other.0.len() && self.0.iter().zip(other.0.iter()).all(|(a, b)| a == b)
    }
}

/// 返回值借用的相对来源：第 `param_index` 个形参（名为 `param_name`）的 `path` 投影。
///
/// 保存形参名是为了在调用点同时支持按位置与具名实参，不能按调用实参顺序猜。
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BorrowOrigin {
    pub param_index: usize,
    pub param_name: String,
    pub path: AccessPath,
}

/// 单个直接 `&T` 返回的自由函数摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FunctionBorrowSummary {
    /// 所有可执行返回路径的可能来源集合；按 `BorrowOrigin` 的排序键稳定排列并去重，
    /// 非空。同一参数可带多条不相交路径，也可包含不同参数。
    SharedParams(Vec<BorrowOrigin>),
    /// 返回借用来自局部所有者，离开函数即失效。
    LocalEscape { owner: String, span: Span },
    /// 当前切片不能闭合该返回来源，必须按 Unproven 拒绝。
    Unproven { reason: String, span: Span },
}
