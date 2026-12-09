//! match 的核心表示（A-07）
//!
//! 源级 match 由 elaboration 编译为递归子；本模块只承载中间形态：族、被消去项、
//! 可选动机与分支。分支体是 core 项，在「构造子的字段按声明顺序 + 每个递归字段
//! 一个归纳假设」的上下文里由内核检查；字段/归纳假设的绑定名与类型由构造子声明决定
//! （RFC-011c §5.3）。

use crate::middle::dep_core::term::{ConstId, Term};

/// 一个 match 分支。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MatchArm {
    /// 分支对应的构造子。
    pub ctor: ConstId,
    /// 分支体；上下文是构造子字段与归纳假设。
    pub body: Term,
}

impl MatchArm {
    /// 构造分支。
    pub fn new(
        ctor: impl Into<ConstId>,
        body: Term,
    ) -> Self {
        MatchArm {
            ctor: ctor.into(),
            body,
        }
    }
}

/// 一次 match：族、被消去项、动机与分支。
///
/// 动机为 None 时只在检查方向可用：elaboration 用期望类型抽象出动机（RFC-011c §5.6）。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Match {
    /// 被消去的归纳族。
    pub family: ConstId,
    /// 被消去的项。
    pub scrutinee: Term,
    /// 动机 (索引...) -> D(索引...) -> Type_k；None 表示按期望类型推断。
    pub motive: Option<Term>,
    /// 每个构造子一个分支。
    pub arms: Vec<MatchArm>,
}

impl Match {
    /// 构造 match。
    pub fn new(
        family: impl Into<ConstId>,
        scrutinee: Term,
        motive: Option<Term>,
        arms: Vec<MatchArm>,
    ) -> Self {
        Match {
            family: family.into(),
            scrutinee,
            motive,
            arms,
        }
    }
}
