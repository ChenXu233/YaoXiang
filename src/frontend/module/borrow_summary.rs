//! 可跨模块携带的返回借用来源摘要 — RFC-009 §2.2 / RFC-009a 导出签名。
//!
//! 只保存相对形参序号、字段路径及本地分析结论，不含 AST、
//! BrandId 或 CFG，供 `Export`、导入面与调用点所有权实例化共用同一模型。

use crate::util::span::Span;

/// 从根所有者到被借用位置的字段路径。本切片只认具名字段。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AccessPath(pub Vec<usize>);

impl AccessPath {
    pub fn root() -> Self {
        Self(Vec::new())
    }

    pub fn from_segments(segments: Vec<usize>) -> Self {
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
        field: usize,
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

/// 返回借用的来源形参序号与路径；调用点用声明的参数槽位还原实参。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BorrowOrigin {
    pub param: usize,
    pub path: AccessPath,
}

/// 单个直接引用结果的来源契约（自由函数与方法共用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FunctionBorrowSummary {
    /// 每条可达返回路径闭合到一个参数位置；按槽位及路径排序去重。
    Parameters(Vec<BorrowOrigin>),
    /// 返回借用来自局部所有者，离开函数即失效。
    LocalEscape { owner: String, span: Span },
    /// 当前切片不能闭合该返回来源，必须按 Unproven 拒绝。
    Unproven { reason: String, span: Span },
}
