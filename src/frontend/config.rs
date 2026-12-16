//! 编译配置
//!
//! 管理编译器配置选项。仅保留实际被 pipeline 读取的配置。

use serde::{Deserialize, Serialize};

/// 单态化配置
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonoConfig {
    /// 是否启用单态化
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 最大特化链深度（拦截无限类型增长递归）
    #[serde(default = "default_max_mono_depth")]
    pub max_depth: usize,
    /// 实例化总数上限（与递归深度分离，#335）
    #[serde(default = "default_max_mono_instantiations")]
    pub max_instantiations: usize,
}

fn default_max_mono_depth() -> usize {
    100
}

fn default_max_mono_instantiations() -> usize {
    10_000
}

impl Default for MonoConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_depth: 100,
            max_instantiations: 10_000,
        }
    }
}

/// 死代码分析配置
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadCodeConfig {
    /// 是否启用死代码分析
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for DeadCodeConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

fn default_true() -> bool {
    true
}

/// 静态验证分层（RFC-027 §7 按需开启）：
/// - `L0`: 快速检查，免 Z3（跳过精化谓词证明、终止证明与所有权回边 SMT 切断）
/// - `L1`: 默认惰性精化检查（仅当源码出现精化约束或显式 `Terminates(m)` 时才按需调用 Z3；
///   普通代码零 Z3 开销，精化变量不隐式触发未标注循环的 `E4021`）
/// - `L2`: 严格验证模式（在 L1 基础上对带精化变量的 `while` 循环启用全自动终止检查 `E4021`）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerifyLevel {
    L0,
    #[default]
    L1,
    L2,
}

/// 编译配置
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CompileConfig {
    /// 死代码分析配置
    #[serde(default)]
    pub dead_code: DeadCodeConfig,

    /// 单态化配置
    #[serde(default)]
    pub mono: MonoConfig,

    /// 静态验证分层（默认 `VerifyLevel::L1`）
    #[serde(default)]
    pub verify: VerifyLevel,

    /// 可选磁盘读取沙箱根目录（供 MCP 等受限调用方约束模块发现边界；`None` 表示不限制）。
    #[serde(skip)]
    pub allowed_root: Option<std::path::PathBuf>,
}

impl CompileConfig {
    /// 创建默认配置
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// 启用/禁用死代码分析
    #[inline]
    pub fn with_dead_code_enabled(
        mut self,
        enabled: bool,
    ) -> Self {
        self.dead_code.enabled = enabled;
        self
    }

    /// 设置静态验证分层（L0 / L1 / L2）
    #[inline]
    pub fn with_verify_level(
        mut self,
        level: VerifyLevel,
    ) -> Self {
        self.verify = level;
        self
    }
}
