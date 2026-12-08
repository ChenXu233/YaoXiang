//! 核心检查错误（RFC-011c §5.12 的诊断形状）
//!
//! 每条错误给「违反的一般规则 + 最小反例 + 修法」；具体诊断码在接入编排层时按
//! RFC-013 登记，本层只保证消息自足、可独立定位。

use std::fmt;

use crate::middle::dep_core::term::{ConstId, MetaId, Term};

/// 内核、签名与 elaboration 共用的失败代数。
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CheckError {
    /// 变量索引超出上下文。
    UnboundVariable { index: u32 },
    /// 常量未在签名登记。
    UnboundConstant { name: ConstId },
    /// 应用了不是函数的项。
    NotAFunction { found: Term },
    /// 需要类型的位置给了非类型。
    NotAType { found: Term },
    /// 投影/记录操作的期望类型不是记录。
    NotARecordType { found: Term },
    /// 消去目标不是归纳族。
    NotAnInductive { name: ConstId },
    /// 不是该族的构造子。
    NotAConstructor { name: ConstId },
    /// 记录字段不存在。
    FieldNotFound {
        name: String,
        position: usize,
        count: usize,
    },
    /// 类型不匹配。
    TypeMismatch { expected: Term, found: Term },
    /// 宇宙层约束不可解（含 Type : Type 同层）。
    UniverseInconsistency { detail: String },
    /// 声明不合法（参数/构造子/正性/宇宙等）。
    InvalidDeclaration { name: ConstId, reason: String },
    /// 重复声明。
    DuplicateDeclaration { name: ConstId },
    /// 构造子/字段的严格正性违反。
    PositiveOccurrence { family: ConstId, detail: String },
    /// 构造子返回类型不是本族的应用。
    ConstructorResultNotFamily { ctor: ConstId, found: Term },
    /// 构造子结果索引与族参数类型不一致。
    ConstructorIndexMismatch {
        ctor: ConstId,
        expected: Term,
        found: Term,
    },
    /// 递归子的动机/case/被消去项形状不符。
    RecursorShape { detail: String },
    /// 需要命题（Proof 读数）的位置给了其它读数。
    NotAProposition { ty: Term },
    /// λ 的期望类型不是 Π。
    ExpectedFunctionType { expected: Term },
    /// 内核遇到未解出的元变量。
    UnsolvedMetavariable { meta: MetaId },
    /// 元变量解出现自引用。
    MetaOccursCheck { meta: MetaId },
    /// 元变量解逃出创建时的作用域。
    MetaScopeViolation { meta: MetaId },
    /// 无法在不给期望类型时推断 lambda。
    CannotInferLambda,
    /// 无法在不给期望类型时推断记录值。
    CannotInferRecord,
    /// 不透明定义不能在 defeq 中展开。
    OpaqueDefinition { name: ConstId },
    /// 无法在不给期望类型时推断 match 的动机。
    CannotInferMatch { family: ConstId },
    /// match 缺少某个构造子的分支。
    MissingCase { family: ConstId, ctor: ConstId },
    /// match 分支的构造子不属于被消去的族。
    UnknownConstructor { family: ConstId, ctor: ConstId },
    /// match 分支重复。
    DuplicateCase { ctor: ConstId },
    /// Proof/TypeLevel 族的消去目标违反消去矩阵或单例消去判据。
    EliminationRestriction { family: ConstId, detail: String },
    /// 无法确定类型/族的用途读数。
    CannotDetermineSpace { ty: Term },
    /// 引用了未登记审计的 opaque 常量。
    UnregisteredOpaque { name: ConstId },
    /// 擦除无法在不改变运行期行为的前提下完成。
    ErasureRestriction { detail: String },
    /// 归约/检查燃料耗尽。
    FuelExhausted,
}

impl fmt::Display for CheckError {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            CheckError::UnboundVariable { index } => write!(
                f,
                "变量越界：#{} 不在当前上下文中（规则：自由变量必须绑定；修法：补绑定或检查 de Bruijn 索引）",
                index
            ),
            CheckError::UnboundConstant { name } => write!(
                f,
                "未登记常量：{}（规则：核心项只能引用签名里的常量；修法：先 declare_* 或去掉引用）",
                name
            ),
            CheckError::NotAFunction { found } => write!(
                f,
                "应用目标不是函数：{}（规则：f a 要求 f 的类型是 Π；修法：检查 f 的类型）",
                found
            ),
            CheckError::NotAType { found } => write!(
                f,
                "不是类型：{}（规则：类型位置要求 Γ ⊢ T : Type_i；修法：给出类型或修正项）",
                found
            ),
            CheckError::NotARecordType { found } => write!(
                f,
                "不是记录/Σ 类型：{}（规则：投影与记录值要求记录类型；修法：检查期望类型）",
                found
            ),
            CheckError::NotAnInductive { name } => write!(
                f,
                "不是归纳族：{}（规则：递归子只消去归纳族；修法：检查族名）",
                name
            ),
            CheckError::NotAConstructor { name } => write!(
                f,
                "不是构造子：{}（规则：构造子由声明登记；修法：检查构造子名）",
                name
            ),
            CheckError::FieldNotFound { name, position, count } => write!(
                f,
                "字段不存在：{}（记录有 {} 个字段；位置 {} 越界）",
                name, count, position
            ),
            CheckError::TypeMismatch { expected, found } => write!(
                f,
                "类型不匹配：期望 {}，实际 {}（规则：Γ ⊢ t : A 且 A ≡ B 才能把 t 当 B 用；修法：补转换或修正类型）",
                expected, found
            ),
            CheckError::UniverseInconsistency { detail } => write!(
                f,
                "宇宙不一致：{}（规则：Type_i : Type_{{i+1}}，累积但不同层不能相等；修法：调整层或去掉 Type : Type）",
                detail
            ),
            CheckError::InvalidDeclaration { name, reason } => {
                write!(f, "声明不合法：{}：{}", name, reason)
            }
            CheckError::DuplicateDeclaration { name } => {
                write!(f, "重复声明：{}（规则：常量名在签名内唯一）", name)
            }
            CheckError::PositiveOccurrence { family, detail } => write!(
                f,
                "严格正性违反：{}：{}（规则：归纳族不得出现在构造子字段的负位置或索引里；修法：把递归字段放到直接位置）",
                family, detail
            ),
            CheckError::ConstructorResultNotFamily { ctor, found } => write!(
                f,
                "构造子 {} 的返回类型不是本族应用：{}（规则：返回类型必须是 D(...)；修法：检查声明）",
                ctor, found
            ),
            CheckError::ConstructorIndexMismatch { ctor, expected, found } => write!(
                f,
                "构造子 {} 的索引不一致：期望 {}，实际 {}（规则：结果索引必须满足族参数的类型；修法：检查索引表达式）",
                ctor, expected, found
            ),
            CheckError::RecursorShape { detail } => write!(
                f,
                "递归子形状不符：{}（规则：motive 抽象全部索引与被消去值，cases 与构造子一一对应；修法：补全 motive/case）",
                detail
            ),
            CheckError::NotAProposition { ty } => write!(
                f,
                "不是命题：{}（规则：只有 Proof 读数的类型才有证明；修法：检查 space 登记或改用命题类型）",
                ty
            ),
            CheckError::ExpectedFunctionType { expected } => write!(
                f,
                "期望函数类型：{}（规则：λ 只能检查为 Π；修法：给出 Π 期望类型）",
                expected
            ),
            CheckError::UnsolvedMetavariable { meta } => write!(
                f,
                "未解出的元变量：{}（规则：内核只接受显式项；修法：给隐式参数补实参）",
                meta
            ),
            CheckError::MetaOccursCheck { meta } => write!(
                f,
                "元变量自引用：{}（规则：解不能包含自身；修法：写出显式项）",
                meta
            ),
            CheckError::MetaScopeViolation { meta } => write!(
                f,
                "元变量解超出作用域：{}（规则：解只能引用创建时的上下文；修法：在相同作用域内求解）",
                meta
            ),
            CheckError::CannotInferLambda => write!(
                f,
                "无法推断 lambda 的类型（规则：λ 只在已知 Π 期望时检查；修法：给期望类型或注解）"
            ),
            CheckError::CannotInferRecord => write!(
                f,
                "无法推断记录值的类型（规则：记录值按期望记录类型检查；修法：给期望类型）"
            ),
            CheckError::OpaqueDefinition { name } => write!(
                f,
                "不透明定义不能展开：{}（规则：只有 transparent 定义参与 δ；修法：在证明里经公理/契约使用）",
                name
            ),
            CheckError::CannotInferMatch { family } => write!(
                f,
                "无法推断族 {} 的 match 动机（规则：match 只在已知期望类型时推断动机；修法：给期望类型或显式动机）",
                family
            ),
            CheckError::MissingCase { family, ctor } => write!(
                f,
                "match 缺少分支：族 {} 的构造子 {}（规则：递归子要求每个构造子一个 case；修法：补分支）",
                family, ctor
            ),
            CheckError::UnknownConstructor { family, ctor } => write!(
                f,
                "match 分支的构造子 {} 不属于族 {}（规则：case 与族的构造子一一对应；修法：改分支或换族）",
                ctor, family
            ),
            CheckError::DuplicateCase { ctor } => write!(
                f,
                "match 分支重复：{}（规则：每个构造子至多一个 case；修法：合并分支）",
                ctor
            ),
            CheckError::EliminationRestriction { family, detail } => write!(
                f,
                "消去限制：族 {} 的消去目标不合法：{}（规则：Proof/TypeLevel 的消去受消去矩阵与单例消去判据约束；修法：把动机结果改为 Proof/TypeLevel，或改用索引化写法）",
                family, detail
            ),
            CheckError::CannotDetermineSpace { ty } => write!(
                f,
                "无法确定用途读数：{}（规则：内核只接受 Data/Proof/TypeLevel 三种读数；修法：给类型标注或让 elaboration 先解出 space）",
                ty
            ),
            CheckError::UnregisteredOpaque { name } => write!(
                f,
                "未登记的不透明常量：{}（规则：opaque 常量等同公理，必须登记审计后才能出现在证明里；修法：调用 Signature::audit_opaque 或改用 transparent 定义）",
                name
            ),
            CheckError::ErasureRestriction { detail } => write!(
                f,
                "擦除受限：{}（规则：擦除不得丢掉运行期数据；修法：先把项归约到构造子，或改写运行期表示）",
                detail
            ),
            CheckError::FuelExhausted => write!(
                f,
                "检查燃料耗尽（规则：归约/检查有硬上限；修法：简化项或确认终止）"
            ),
        }
    }
}

impl std::error::Error for CheckError {}
