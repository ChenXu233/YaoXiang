//! 诊断数据结构
//!
//! 提供统一的错误报告机制
//!
//! # 设计原则
//!
//! - `Diagnostic` 是运行时直接使用的结构，`message` 和 `help` 在编译期已渲染完成
//! - 所有构造方法都产生已渲染的最终字符串，AOT 二进制无需查表
//! - **只允许通过 `DiagnosticBuilder` 创建诊断**，禁止直接构造自定义错误
//!   所有错误码必须在注册表中注册
//!
//! # 创建方式
//!
//! ```ignore
//! // 方式 1: 通过 ErrorCodeDefinition 快捷方法
//! ErrorCodeDefinition::unknown_variable("x")
//!     .at(span)
//!     .build(&i18n);
//!
//! // 方式 2: 通过 error! 宏
//! error!(E1001, name = "x");
//!
//! // 方式 3: 通过注册表查找
//! ErrorCodeDefinition::find("E1001").unwrap()
//!     .builder()
//!     .param("name", "x")
//!     .at(span)
//!     .build(&i18n);
//! ```

use crate::util::span::Span;
use serde::{Deserialize, Serialize};

/// 结构化反例证据（Phase 3 Slice 3.3）：承载 Z3 / 精化 / 终止性证明器给出的
/// 违反约束与具体反例变量赋值，随 `Diagnostic` 贯穿 JSON 诊断与 MCP Server，
/// 供外部 AI Agent 直接消费并形成自动修复闭环。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counterexample {
    /// 被违反的约束表达式文本（如 `"x > 0"`）
    pub constraint: String,
    /// 使约束为假的变量赋值列表（`(变量名, 反例值)`）
    pub assignments: Vec<(String, String)>,
}

/// 诊断严重级别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

impl Severity {
    /// 获取严重级别对应的数字值
    pub fn as_u8(&self) -> u8 {
        match self {
            Severity::Error => 1,
            Severity::Warning => 2,
            Severity::Info => 3,
            Severity::Hint => 4,
        }
    }

    /// 检查是否为错误级别
    pub fn is_error(&self) -> bool {
        matches!(self, Severity::Error)
    }
}

impl TryFrom<i32> for Severity {
    type Error = String;

    fn try_from(val: i32) -> Result<Self, String> {
        match val {
            1 => Ok(Severity::Error),
            2 => Ok(Severity::Warning),
            3 => Ok(Severity::Info),
            4 => Ok(Severity::Hint),
            _ => Err(format!("Invalid severity value: {}", val)),
        }
    }
}

impl std::fmt::Display for Severity {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Severity::Error => write!(f, "error"),
            Severity::Warning => write!(f, "warning"),
            Severity::Info => write!(f, "info"),
            Severity::Hint => write!(f, "hint"),
        }
    }
}

/// 诊断信息（运行时直接使用，message 已渲染完成）
///
/// **不可直接构造**。必须通过 `DiagnosticBuilder::build()` 创建，
/// 确保所有错误码都经过注册表验证。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// 严重级别
    pub severity: Severity,
    /// 错误码
    pub code: String,
    /// 完整消息（编译期已渲染）
    pub message: String,
    /// 帮助信息（编译期已渲染）
    pub help: String,
    /// 位置信息
    pub span: Option<Span>,
    /// 相关诊断
    pub related: Vec<Box<Diagnostic>>,
    /// 结构化反例（精化/终止性证明被反驳时填充，供 `--json` 与 MCP 直接消费）
    pub counterexample: Option<Counterexample>,
}

impl Diagnostic {
    /// 创建错误诊断（message 已渲染）
    ///
    /// `pub(crate)`: 仅由 `DiagnosticBuilder::build()` 调用，
    /// 外部代码必须通过注册表 + Builder 路径创建诊断。
    pub(crate) fn error(
        code: String,
        message: String,
        help: String,
        span: Option<Span>,
    ) -> Self {
        Self {
            severity: Severity::Error,
            code,
            message,
            help,
            span,
            related: Vec::new(),
            counterexample: None,
        }
    }

    /// 创建警告诊断
    ///
    /// `pub(crate)`: 仅由 `DiagnosticBuilder::build()` 调用。
    pub(crate) fn warning(
        code: String,
        message: String,
        help: String,
        span: Option<Span>,
    ) -> Self {
        Self {
            severity: Severity::Warning,
            code,
            message,
            help,
            span,
            related: Vec::new(),
            counterexample: None,
        }
    }

    /// 创建信息诊断（Note 级别）
    ///
    /// `pub(crate)`: 仅由 `DiagnosticBuilder::build()` 调用。
    pub(crate) fn info(
        code: String,
        message: String,
        help: String,
        span: Option<Span>,
    ) -> Self {
        Self {
            severity: Severity::Info,
            code,
            message,
            help,
            span,
            related: Vec::new(),
            counterexample: None,
        }
    }

    /// 创建提示诊断（Hint 级别）
    ///
    /// `pub(crate)`: 仅由 `DiagnosticBuilder::build()` 调用。
    pub(crate) fn hint(
        code: String,
        message: String,
        help: String,
        span: Option<Span>,
    ) -> Self {
        Self {
            severity: Severity::Hint,
            code,
            message,
            help,
            span,
            related: Vec::new(),
            counterexample: None,
        }
    }

    /// 添加相关诊断
    pub(crate) fn with_related(
        mut self,
        related: Vec<Diagnostic>,
    ) -> Self {
        self.related = related.into_iter().map(Box::new).collect();
        self
    }

    /// 挂载结构化反例（由 `DiagnosticBuilder::build()` 填充）。
    pub fn with_counterexample(
        mut self,
        counterexample: Counterexample,
    ) -> Self {
        self.counterexample = Some(counterexample);
        self
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(f, "{}[{}]: {}", self.severity, self.code, self.message)
    }
}
