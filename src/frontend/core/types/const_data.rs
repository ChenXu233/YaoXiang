//! Const值和表达式定义
//!
//! 实现编译期常量：
//! - ConstValue: 编译期常量值
//! - ConstExpr: 编译期可求值表达式
//! - ConstKind: Const泛型变量的类型约束
//! - ConstVarDef: Const泛型变量定义

use std::fmt;
use std::hash::Hash;

/// Const值（编译期常量）
#[derive(Debug, Clone)]
pub enum ConstValue {
    /// 整数常量
    Int(i128),
    /// 布尔常量
    Bool(bool),
    /// 浮点常量
    Float(f32),
    /// LibraryRef 编译期常量值
    LibraryRef { mechanism: String, lib: String },

    /// ExternRef 编译期常量值
    ExternRef {
        mechanism: String,
        lib: String,
        symbol: String,
    },
}

impl ConstValue {
    /// 检查是否是数值类型
    pub fn is_numeric(&self) -> bool {
        matches!(self, ConstValue::Int(_) | ConstValue::Float(_))
    }

    /// 获取Const值的类型。
    ///
    /// 编译期 FFI 描述值（LibraryRef / ExternRef，RFC-026 §1.1/1.2）不是 Const
    /// 泛型值、没有值类型——返回 None。病史：此函数曾对这两个变体 `todo!()`。
    pub fn kind(&self) -> Option<ConstKind> {
        match self {
            ConstValue::Int(_) => Some(ConstKind::Int(None)),
            ConstValue::Bool(_) => Some(ConstKind::Bool),
            ConstValue::Float(_) => Some(ConstKind::Float(None)),
            ConstValue::LibraryRef { .. } | ConstValue::ExternRef { .. } => None,
        }
    }

    /// 从字面量名称解析 ConstValue
    /// 例如: "5" -> ConstValue::Int(5), "3.14" -> ConstValue::Float(3.14), "true" -> ConstValue::Bool(true)
    pub fn from_literal_name(name: &str) -> Option<Self> {
        // Try to parse as integer first (to prioritize "5" over "5.0")
        if let Ok(n) = name.parse::<i128>() {
            return Some(ConstValue::Int(n));
        }
        // Try to parse as float (to handle cases like "3.14")
        if let Ok(f) = name.parse::<f64>() {
            return Some(ConstValue::Float(f as f32));
        }
        // Try to parse as boolean
        match name {
            "true" => Some(ConstValue::Bool(true)),
            "false" => Some(ConstValue::Bool(false)),
            _ => None,
        }
    }

    /// 检查名称是否是有效的字面量
    pub fn is_valid_literal_name(name: &str) -> bool {
        // 整数优先于浮点数（5.0 应该被解析为浮点数，但如果输入是 "5" 则解析为整数）
        name.parse::<i128>().is_ok()
            || name.parse::<f64>().is_ok()
            || name == "true"
            || name == "false"
    }
}

impl PartialEq for ConstValue {
    fn eq(
        &self,
        other: &Self,
    ) -> bool {
        match (self, other) {
            (ConstValue::Int(a), ConstValue::Int(b)) => a == b,
            (ConstValue::Bool(a), ConstValue::Bool(b)) => a == b,
            (ConstValue::Float(a), ConstValue::Float(b)) => a.to_bits() == b.to_bits(),
            (
                ConstValue::LibraryRef {
                    mechanism: a,
                    lib: b,
                },
                ConstValue::LibraryRef { mechanism, lib },
            ) => a == mechanism && b == lib,
            (
                ConstValue::ExternRef {
                    mechanism: a,
                    lib: b,
                    symbol: c,
                },
                ConstValue::ExternRef {
                    mechanism,
                    lib,
                    symbol,
                },
            ) => a == mechanism && b == lib && c == symbol,
            _ => false,
        }
    }
}

impl Eq for ConstValue {}

impl Hash for ConstValue {
    fn hash<H: std::hash::Hasher>(
        &self,
        state: &mut H,
    ) {
        match self {
            ConstValue::Int(n) => {
                n.hash(state);
            }
            ConstValue::Bool(b) => {
                b.hash(state);
            }
            ConstValue::Float(f) => {
                f.to_bits().hash(state);
            }
            ConstValue::LibraryRef { mechanism, lib } => {
                mechanism.hash(state);
                lib.hash(state);
            }
            ConstValue::ExternRef {
                mechanism,
                lib,
                symbol,
            } => {
                mechanism.hash(state);
                lib.hash(state);
                symbol.hash(state);
            }
        }
    }
}
impl fmt::Display for ConstValue {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            ConstValue::Int(n) => write!(f, "{}", n),
            ConstValue::Bool(b) => write!(f, "{}", b),
            ConstValue::Float(v) => write!(f, "{}", v),
            ConstValue::LibraryRef { mechanism, lib } => {
                write!(f, "LibraryRef({mechanism}, \"{lib}\")")
            }
            ConstValue::ExternRef {
                mechanism,
                lib,
                symbol,
            } => write!(f, "ExternRef({mechanism}, \"{lib}\", \"{symbol}\")"),
        }
    }
}

/// Const表达式（编译期可求值的表达式）
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ConstExpr {
    /// 字面量常量
    Lit(ConstValue),
    /// Const变量引用
    Var(super::var::ConstVar),
    /// 二元运算
    BinOp {
        op: BinOp,
        left: Box<ConstExpr>,
        right: Box<ConstExpr>,
    },
    /// 一元运算
    UnOp { op: UnOp, expr: Box<ConstExpr> },
    /// 函数调用（仅限const函数）
    Call { func: String, args: Vec<ConstExpr> },
    /// 条件表达式
    If {
        condition: Box<ConstExpr>,
        then_branch: Box<ConstExpr>,
        else_branch: Box<ConstExpr>,
    },
    /// 范围表达式
    Range {
        start: Box<ConstExpr>,
        end: Box<ConstExpr>,
    },
    /// 命名变量引用（谓词体中引用程序变量，如 `{ x > 0 }` 中的 x）
    /// 与 Var(ConstVar) 不同：ConstVar 是索引化的 const 泛型变量，NamedVar 是名字化的程序变量
    NamedVar(String),
    /// 类型级证据字段路径（RFC-027 §14.5）：`b.w`。
    /// V1 的 `base` 只允许 `NamedVar`（应用面/判定面拒绝其他基座，见提交信息）；
    /// `field` 是源码字段名，声明序由 `RecordModel.field_path` 解析（不固化下标）。
    FieldPath { base: Box<ConstExpr>, field: String },
}

impl ConstExpr {
    /// 收集表达式树中所有函数调用头（`Call.func`，含实参内的嵌套调用）。
    ///
    /// B.4 `libraries` 派生的**单源**收集器（不写第二份遍历）。
    pub fn call_heads(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.collect_call_heads(&mut out);
        out
    }

    fn collect_call_heads<'a>(
        &'a self,
        out: &mut Vec<&'a str>,
    ) {
        match self {
            ConstExpr::Call { func, args } => {
                out.push(func.as_str());
                for arg in args {
                    arg.collect_call_heads(out);
                }
            }
            ConstExpr::BinOp { left, right, .. } => {
                left.collect_call_heads(out);
                right.collect_call_heads(out);
            }
            ConstExpr::UnOp { expr, .. } => expr.collect_call_heads(out),
            ConstExpr::If {
                condition,
                then_branch,
                else_branch,
            } => {
                condition.collect_call_heads(out);
                then_branch.collect_call_heads(out);
                else_branch.collect_call_heads(out);
            }
            ConstExpr::Range { start, end } => {
                start.collect_call_heads(out);
                end.collect_call_heads(out);
            }
            ConstExpr::FieldPath { base, .. } => base.collect_call_heads(out),
            ConstExpr::Lit(_) | ConstExpr::Var(_) | ConstExpr::NamedVar(_) => {}
        }
    }
}

impl fmt::Display for ConstExpr {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            ConstExpr::Lit(v) => write!(f, "{}", v),
            ConstExpr::Var(v) => write!(f, "{}", v),
            ConstExpr::BinOp { op, left, right } => write!(f, "({} {} {})", left, op, right),
            ConstExpr::UnOp { op, expr } => match expr.as_ref() {
                // 负号作用于整数字面量按值打印（issue #469 处 2b）：
                // 诊断里 `-3` 不应显示成 AST 形态的 `-(3)`。
                // 只折这一种常量值形态；非字面量表达式仍按结构直印。
                ConstExpr::Lit(ConstValue::Int(n)) if *op == UnOp::Neg => write!(f, "-{n}"),
                other => write!(f, "{}({})", op, other),
            },
            ConstExpr::Call { func, args } => {
                write!(f, "{}(", func)?;
                for (i, arg) in args.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", arg)?;
                }
                write!(f, ")")
            }
            ConstExpr::If {
                condition,
                then_branch,
                else_branch,
            } => write!(
                f,
                "if {} {{ {} }} else {{ {} }}",
                condition, then_branch, else_branch
            ),
            ConstExpr::Range { start, end } => write!(f, "{}..{}", start, end),
            ConstExpr::NamedVar(name) => write!(f, "{}", name),
            ConstExpr::FieldPath { base, field } => write!(f, "{}.{}", base, field),
        }
    }
}

/// 二元运算符
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BinOp {
    /// 算术运算
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    /// 比较运算
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// 逻辑运算
    And,
    Or,
    /// 位运算
    BitAnd,
    BitOr,
    BitXor,
    /// 左移/右移（`Shr` 在源码层是 `>>`，算术右移）
    Shl,
    Shr,
}

impl BinOp {
    /// 检查是否是算术运算
    pub fn is_arithmetic(&self) -> bool {
        matches!(
            self,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod
        )
    }

    /// 检查是否是比较运算
    pub fn is_comparison(&self) -> bool {
        matches!(
            self,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        )
    }

    /// 检查是否是逻辑运算
    pub fn is_logical(&self) -> bool {
        matches!(self, BinOp::And | BinOp::Or)
    }

    /// 检查是否是位运算
    pub fn is_bitwise(&self) -> bool {
        matches!(
            self,
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr
        )
    }
}

impl fmt::Display for BinOp {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            BinOp::Add => write!(f, "+"),
            BinOp::Sub => write!(f, "-"),
            BinOp::Mul => write!(f, "*"),
            BinOp::Div => write!(f, "/"),
            BinOp::Mod => write!(f, "%"),
            BinOp::Eq => write!(f, "=="),
            BinOp::Ne => write!(f, "!="),
            BinOp::Lt => write!(f, "<"),
            BinOp::Le => write!(f, "<="),
            BinOp::Gt => write!(f, ">"),
            BinOp::Ge => write!(f, ">="),
            BinOp::And => write!(f, "&&"),
            BinOp::Or => write!(f, "||"),
            BinOp::BitAnd => write!(f, "&"),
            BinOp::BitOr => write!(f, "|"),
            BinOp::BitXor => write!(f, "^"),
            BinOp::Shl => write!(f, "<<"),
            BinOp::Shr => write!(f, ">>"),
        }
    }
}

/// 一元运算符
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnOp {
    /// 正号
    Pos,
    /// 负号
    Neg,
    /// 逻辑非
    Not,
    /// 位反
    BitNot,
}

impl UnOp {
    /// 检查是否是正号或负号
    pub fn is_arithmetic(&self) -> bool {
        matches!(self, UnOp::Pos | UnOp::Neg)
    }

    /// 检查是否是逻辑非
    pub fn is_logical(&self) -> bool {
        matches!(self, UnOp::Not)
    }

    /// 检查是否是位运算
    pub fn is_bitwise(&self) -> bool {
        matches!(self, UnOp::BitNot)
    }
}

impl fmt::Display for UnOp {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            UnOp::Pos => write!(f, "+"),
            UnOp::Neg => write!(f, "-"),
            UnOp::Not => write!(f, "!"),
            UnOp::BitNot => write!(f, "~"),
        }
    }
}

/// Const泛型变量的类型约束
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConstKind {
    /// 整数类型（可带位宽约束）
    Int(Option<usize>),
    /// 布尔类型
    Bool,
    /// 浮点类型（可带位宽约束）
    Float(Option<usize>),
}

impl ConstKind {
    /// 检查是否匹配给定的ConstValue
    pub fn matches(
        &self,
        value: &ConstValue,
    ) -> bool {
        matches!(
            (self, value),
            (ConstKind::Int(_), ConstValue::Int(_))
                | (ConstKind::Bool, ConstValue::Bool(_))
                | (ConstKind::Float(_), ConstValue::Float(_))
        )
    }

    /// 获取类型的字符串表示
    pub fn type_name(&self) -> &'static str {
        match self {
            ConstKind::Int(_) => "Int",
            ConstKind::Bool => "Bool",
            ConstKind::Float(_) => "Float",
        }
    }

    /// 从 AST 类型名创建 ConstKind
    ///
    /// 解析器遇到 `N: Int` 时，const_type 为 `Type::Name("Int")`（删除了
    /// `Int(64)` 这类专用变体，所有内置标量一律走 Name），此处按类型名字符串
    /// 转成 ConstKind。
    pub fn from_ast_type_name(name: &str) -> Option<Self> {
        match name {
            "Int" | "Int64" | "Int32" | "Int16" | "Int8" => Some(ConstKind::Int(None)),
            "Bool" => Some(ConstKind::Bool),
            "Float" | "Float64" | "Float32" => Some(ConstKind::Float(None)),
            _ => None,
        }
    }
}

/// Const泛型变量（包含名称、类型约束和索引）
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConstVarDef {
    /// 变量名称
    pub name: String,
    /// 类型约束
    pub kind: ConstKind,
    /// 变量索引
    pub index: usize,
    /// 值约束表达式（如 N > 0），空 vec = 无约束
    pub constraints: Vec<ConstExpr>,
}

impl ConstVarDef {
    /// 创建新的Const变量定义
    pub fn new(
        name: String,
        kind: ConstKind,
        index: usize,
    ) -> Self {
        ConstVarDef {
            name,
            kind,
            index,
            constraints: vec![],
        }
    }
}

impl fmt::Display for ConstVarDef {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}
