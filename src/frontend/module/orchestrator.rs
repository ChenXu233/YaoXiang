//! 多文件编排器（RFC-029）
//!
//! 将多个 `.yx` 文件编排为一次编译：
//!
//! 1. **发现**：从入口文件所在目录递归收集所有 `.yx` 文件
//! 2. **签名提取**：对每个文件跑 pass1（类型）+ pass2（签名），提取顶层绑定的真实 `MonoType`
//! 3. **Registry**：用户模块（`ModuleSource::User`）+ std 合并为预构建注册表——构建由 Driver 的 `registry` 臂承担（`src/driver/arms.rs:1298`）；本模块只提供 `extract_module_info` 等构件（旧 `build_registry` 链于 2026-10-26 随零调用者清账删除）
//! 4. **逐文件类型检查**：每个文件带着完整 Registry 独立 typecheck——强制模块边界
//!    （必须 `use` 才能访问其他文件的绑定，`use` 保持 record 解构语义）
//! 5. **逐文件 IR 生成 + IR 层链接**：每个文件独立生成 `ModuleIR`（预注册跨文件的
//!    结构体布局/方法绑定/全局名，使跨文件字段访问与全局引用能解析），再在 IR 层
//!    拼接函数/全局/FFI。每个文件始终是独立编译单元——**不合并 AST**。
//!
//! 为什么 typecheck 与 IR 生成都逐文件：
//! - 逐文件 typecheck 保证模块边界（`use` 有意义）。
//! - 逐文件 IR 生成保持每个文件是独立编译单元；跨文件函数调用按名字在链接后解析
//!   （解释器用扁平 name→func 表），跨文件字段/全局靠预注册的上下文解析。
//!
//! 发现策略：沿 `use` 追踪（#247，RFC-036 隔离需求驱动）——从入口 BFS 可达模块，
//! 双根解析（导入者目录优先，项目根兑底）。包内循环由 visited 集天然支持。
//! ponytail: 函数名带模块限定名（module=record 语义，a.helper 与 b.helper 是不同
//! record 的字段），在解释器扁平 name→func 表里天然共存，跨文件同名函数不冲突。

use crate::frontend::core::types::eval::written_table::TypeTable;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::ast::{Expr, StmtKind};
use crate::frontend::core::parser::{self, Module};
use crate::frontend::core::sema::checker::TypeChecker;
use crate::frontend::core::sema::inference::function_alias::{
    resolve_block_exit_evidence_with_resolver, target_has_task_safe_bound, ReturnTargetResolver,
};
use crate::frontend::core::sema::SemanticProbe;
use crate::frontend::core::tokenize;
use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::mono::MonoType;
use crate::frontend::core::types::PolyType;
use crate::frontend::module::registry::ModuleRegistry;
use crate::frontend::module::roles;
use crate::frontend::module::{
    Export, ExportKind, ModuleInfo, ModuleSource, ReturnedFunctionTarget,
};
use crate::middle::ModuleIR;
use crate::util::diagnostic::Diagnostic;

// manifest 解析依赖 package 模块（wasm32 下不编译）——角色上下文在 wasm 降级
#[cfg(not(target_arch = "wasm32"))]
use crate::package::manifest::PackageManifest;

/// 一个已发现的源文件：模块键 + 磁盘路径 + 源码
///
/// pub(crate)：P4 4.2.1 起 driver（L1）的 Discovery 臂消费本类型；
/// orchestrator 存量入口 4.2.2-4.2.4 迁完后随归属归位
pub(crate) struct DiscoveredFile {
    /// 模块键（相对入口目录的点分路径，如 `lib`、`math.geometry`）
    pub(crate) module_key: String,
    /// 磁盘路径
    pub(crate) path: PathBuf,
    /// 源码内容
    pub(crate) source: String,
}

/// 逐文件诊断集合：`(文件, 该文件的诊断)`，**每个发现文件一条**（干净文件
/// 为空 Vec）。
///
/// 这是多文件路径下诊断的**唯一**可渲染形态：`Diagnostic` 不携带文件身份
/// （`util::diagnostic::Diagnostic` 的 span 只有 line/column/offset），
/// 逐文件分组是唯一能把诊断渲染到定义所在文件的外发形状。
/// `compile_project`（警告面）与 `check_project`（诊断面）共用本别名——
/// 同一结构不在两处各拼一遍（clippy::type_complexity 与禁令一同一条理由）。
pub type FileDiagnostics = Vec<(PathBuf, Vec<Diagnostic>)>;

/// 编排错误
#[derive(Debug, thiserror::Error)]
pub enum OrchestratorError {
    #[error("无法读取入口文件 {path}: {reason}")]
    Io { path: String, reason: String },
    #[error("解析 {path} 失败: {message}")]
    Parse { path: String, message: String },
    #[error("类型检查 {path} 失败:\n{message}")]
    TypeCheck {
        path: String,
        message: String,
        /// 结构化诊断（span 相对 path 文件），供 CLI 按源文件渲染
        diagnostics: Vec<Diagnostic>,
    },
    #[error("编译 {path} 失败: {message}")]
    Compile {
        path: String,
        message: String,
        diagnostics: Vec<Diagnostic>,
    },
    #[error("模块限定名冲突 `{name}`（{first} 与 {second}）；通常是模块路径歧义——如 foo/bar.yx 与 foo/bar/mod.yx 同被解析为 foo.bar，请删除其中一个")]
    Collision {
        name: String,
        first: String,
        second: String,
    },
    #[error("模块 `{key}` 解析歧义：{first} 与 {second}（导入者目录与项目根存在同名模块，请重命名其一）")]
    Ambiguous {
        key: String,
        first: String,
        second: String,
    },
    /// RFC-014 §项目模式：vendor 与 yaoxiang.lock 不一致（Node 语义：
    /// 不静默自动安装，须显式 `yaoxiang install`）
    #[error("vendor 目录与 yaoxiang.lock 不一致：\n{}\n运行 `yaoxiang install` 同步", report.describe())]
    VendorLockInconsistent {
        report: super::consistency::ConsistencyReport,
    },
}

/// 编排一个项目：发现源文件 → 构建 Registry → 逐文件 typecheck → 整体编译。
///
/// 返回合并后的 `ModuleIR`（可直接交给 codegen；入口文件的 `main` 函数即
/// 程序入口）**与逐文件警告**（`Vec<(文件, 该文件警告)>`，每个发现文件一条，
/// 干净文件为空 Vec）。
///
/// 警告面（2026-10-19 用户裁决）：返回形态与 `check_project` 的
/// 逐文件通道同形——`Diagnostic` 不携带文件身份（`util/diagnostic/error.rs`
/// 的 span 只有 line/column/offset），逐文件载体是唯一能把 W 码渲染到**定义
/// 所在文件**的形态。警告的**产生**判据与 check 共用同一份实现
///（`driver::arms::dead_code_analysis_check`：角色感知 + 引用池），本函数
/// 只负责把它外发，不做第二份过滤判决。
///
/// 02 §改动清单：入口已瘦身为 `Program { kind: MultiFile }`
/// 构造器 + Driver 调用——阶段表以 `src/driver/program.rs` 的
/// `MULTI_FILE_STAGES`（由 `ProgramKind::MultiFile` 派生）为**唯一权威**，
/// 本注释不抄录清单（副本会随阶段增补腐烂：3.4.8 ② 追加 mono 时此处曾是
/// 一份过期副本）；各阶段的执行体见 `crate::driver` 的阶段臂。错误侧的外部
/// 契约（`OrchestratorError` 各 variant 的渲染与退出码）逐字节不变。
///
/// `config` 是 `Program` 的编译配置（单态化/死代码闸门等），由调用方灌入：
/// run 链传 yaoxiang.toml 读到的配置（#471），无配置来源的调用方传
/// `CompileConfig::default()` 保持既有行为。
pub fn compile_project(
    entry: &Path,
    config: crate::frontend::config::CompileConfig,
) -> Result<(ModuleIR, FileDiagnostics), OrchestratorError> {
    let program = crate::driver::Program::new(
        crate::driver::ProgramKind::MultiFile,
        // 占位入口单元：Discovery 臂沿 use 图重建完整单元集（key 同
        // `entry_module_key` 规则；source 由 Discovery 读盘填充）
        vec![crate::driver::Unit::new(
            entry_module_key(entry),
            entry.to_path_buf(),
            "",
        )],
        config,
    );
    let outcome = crate::driver::Driver::new()
        .run(program)
        .map_err(|e| OrchestratorError::Io {
            // MultiFile 阶段表全接线且恒有占位入口单元——结构性不可达
            path: entry.display().to_string(),
            reason: format!("driver: {e}"),
        })?;
    // 逐文件警告先取后判：故障路径（failure 为 Some）也带出已收集的警告
    // ——与 `into_outcome` 的「故障不清空收集」同一原则（3.4.8 ③）。
    let warnings = outcome.check_diagnostics;
    match outcome.failure {
        Some(e) => Err(e),
        None => {
            let module = outcome.module.ok_or_else(|| OrchestratorError::Io {
                // Linking 成功必产 merged IR——结构性不可达
                path: entry.display().to_string(),
                reason: "driver: linking produced no merged IR".to_string(),
            })?;
            Ok((module, warnings))
        }
    }
}

/// 检查一个项目，返回**全部**诊断（按文件分组，不早退），供 `yaoxiang check`
/// 与 `run` 走同一条编译路径。
///
/// 阶段表以 `src/driver/program.rs` 的 `CHECK_STAGES`（由 `ProgramKind::Check`
/// 派生）为**唯一权威**——本注释不抄录清单：副本正是它腐烂到 4.2.2 的原因；
/// 各阶段的执行体见 `crate::driver` 的阶段臂。与 `compile_project` 共用发现/
/// 注册表骨架，差别只在阶段集合与聚合模式（`Check` + `CollectAll`）。
///
/// IR 语义（3.4.8 ③）：Check 形态**确实**生成 IR——`ir_generation_check` 逐
/// 单元生成并**仅驻内存**留存，供 Linking 的纯合并与 Monomorphization 的检查
/// 形态消费；IR 不外发（`DriverOutcome.module` 恒 None）、不写盘、不产快照，
/// 这两阶段的产物只服务诊断、成功即静默。
///
/// 02 §改动清单：入口已瘦身为 `Program { kind: Check }`
/// 构造器 + Driver 调用。外部契约不变：返回
/// `Vec<(文件, 诊断)>`（每个发现文件都有条目，干净文件为空 Vec）；
/// vendor/发现/解析失败仍经 `OrchestratorError` 硬中止（4.10.1 怪癖
/// 保留，driver 侧测试钉板）。文件内诊断顺序归一为阶段拓扑序
///（2026-10-09 用户裁决，02 §1 修订注记 #4）。
pub fn check_project(
    entry: &Path,
    config: crate::frontend::config::CompileConfig,
) -> Result<FileDiagnostics, OrchestratorError> {
    let program = crate::driver::Program::new(
        crate::driver::ProgramKind::Check,
        // 占位入口单元：Discovery 臂沿 use 图重建完整单元集
        vec![crate::driver::Unit::new(
            entry_module_key(entry),
            entry.to_path_buf(),
            "",
        )],
        config,
    );
    let outcome = crate::driver::Driver::new()
        .run(program)
        .map_err(|e| OrchestratorError::Io {
            // Check 阶段表全接线且恒有占位入口单元——结构性不可达
            path: entry.display().to_string(),
            reason: format!("driver: {e}"),
        })?;
    match outcome.failure {
        Some(e) => Err(e),
        None => Ok(outcome.check_diagnostics),
    }
}

/// LSP 项目内分析产物：目标文件诊断与全项目语义数据面
/// 出自**同一次编译**（Lsp 形态的同一趟 Driver 运行）——诊断与染色/
/// 跳转不再有各自编译、各看一份 AST 的口径分裂。
pub struct LspAnalysis {
    /// 目标文件的诊断集（ProgramKind::Lsp 契约：过滤到目标文件）
    pub diagnostics: Vec<Diagnostic>,
    /// 语义数据面：目标文件的全量语义信息（tokens/定义/引用/导入）+
    /// 非目标文件的顶层导出定义面（`external_definitions`，跨文件跳转
    /// 在定义文件未打开时也能命中）。文件身份为 OS 路径（URI 换算在
    /// LSP 摄入边界完成）。
    pub semantic_db: crate::frontend::core::sema::semantic_db::SemanticDB,
}

/// 用项目上下文分析一份**内存源码**（LSP 脏缓冲区 / 未落盘编辑）——
/// 一次编译同时产出诊断与语义数据。
///
/// 注册表来自磁盘发现（同 `check_project`），被检查的模块用传入源码——
/// 编辑器因此能得到与 `yaoxiang check` 一致的跨文件解析结果。
///
/// 入口瘦身为 `Program { kind: Lsp }` 构造器并转调 Driver（02 §改动清单）。
/// 降级策略按文件来源分流（2026-10-09 用户裁决）：磁盘
/// 文件 parse 失败同 Check 的方案 B（收集 + 退出编译单元——修复旧行为对无关
/// 磁盘文件硬中止、handler 静默退回单文件路径的怪癖）；被编辑缓冲区 parse
/// 失败保留残缺 AST 继续 typecheck（编辑器哲学）。
pub fn analyze_source_in_project(
    path: &Path,
    source: &str,
    config: crate::frontend::config::CompileConfig,
) -> Result<LspAnalysis, OrchestratorError> {
    let program = crate::driver::Program::new(
        crate::driver::ProgramKind::Lsp,
        // 占位入口单元携带缓冲区源码——Discovery 臂重建单元集时
        // 入口单元以缓冲区为准（覆盖磁盘陈旧内容）
        vec![crate::driver::Unit::new(
            entry_module_key(path),
            path.to_path_buf(),
            source,
        )],
        config,
    );
    let outcome = crate::driver::Driver::new()
        .run(program)
        .map_err(|e| OrchestratorError::Io {
            // Lsp 阶段表全接线且恒有占位入口单元——结构性不可达
            path: path.display().to_string(),
            reason: format!("driver: {e}"),
        })?;
    match outcome.failure {
        Some(e) => Err(e),
        // 诊断过滤到目标文件（ProgramKind::Lsp 契约）；语义数据面
        // 整体外发（目标文件全量 + 非目标文件顶层导出定义）
        None => Ok(LspAnalysis {
            diagnostics: outcome
                .check_diagnostics
                .into_iter()
                .find(|(p, _)| p.as_path() == path)
                .map(|(_, diagnostics)| diagnostics)
                .unwrap_or_default(),
            semantic_db: outcome.semantic_db,
        }),
    }
}

/// RFC-014 §项目模式前置检查（2026-09-15 决议）。
///
/// 项目处于 vendor 核心包源模式（`.yaoxiang/vendor/` 存在）时：
/// 1. 校验 vendor 与 `yaoxiang.lock` 一致，不一致报错并提示
///    `yaoxiang install`（Node 语义：不静默自动安装）；
/// 2. 返回 vendor 根路径供 typecheck 注入（缺依赖包的 E5001 追加 install
///    提示）。
///
/// 无 vendor（单文件/未 install 项目）返回 `Ok(None)`——零配置可用，
/// 「manifest 有依赖但从未 install」由 E5001 的 install 提示负责。
pub(crate) fn ensure_vendor_consistency(
    entry: &Path
) -> Result<Option<PathBuf>, OrchestratorError> {
    // wasm32 下 package 模块不编译（与角色上下文同一降级策略）
    #[cfg(target_arch = "wasm32")]
    {
        let _ = entry;
        Ok(None)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(project_root) = find_project_root(entry) else {
            return Ok(None);
        };

        // RFC-014c：目录处于工作空间内 → 一致性针对 ws 根（合并后的依赖 vs
        // 根 lock vs 根 vendor），vendor_root 也指向根共享 vendor
        if let Some(ws_root) = crate::package::workspace::find_workspace_root(&project_root) {
            if ws_root != project_root {
                let report =
                    super::consistency::check_workspace_consistency(&ws_root).map_err(|e| {
                        OrchestratorError::Io {
                            path: ws_root.display().to_string(),
                            reason: e.to_string(),
                        }
                    })?;
                if !report.is_consistent() {
                    return Err(OrchestratorError::VendorLockInconsistent { report });
                }
                return Ok(Some(ws_root.join(".yaoxiang").join("vendor")));
            }
            // 工作空间根自身（[workspace]，无包依赖语义）：跳过
            return Ok(None);
        }

        let vendor_root = project_root.join(".yaoxiang").join("vendor");
        if !vendor_root.is_dir() {
            return Ok(None);
        }
        let report =
            super::consistency::check_vendor_lock_consistency(&project_root).map_err(|e| {
                OrchestratorError::Io {
                    path: project_root.display().to_string(),
                    reason: e.to_string(),
                }
            })?;
        if !report.is_consistent() {
            return Err(OrchestratorError::VendorLockInconsistent { report });
        }
        Ok(Some(vendor_root))
    }
}

/// 提取一个文件定义的全局变量（顶层非函数绑定）的名字与类型。
///
/// 镜像 `generate_stmt_ir` 的函数/全局分流（`block_binding_is_function`
/// 单源判定）：Lambda 或 Fn 注解块为函数，其余为全局。
/// 用于跨文件全局解析——其他文件引用这些名字时生成 `Call(访问器函数)`。
/// 计算入口文件的模块键（文件 stem，`mod.yx` 折叠为目录名）。
pub(crate) fn entry_module_key(entry: &Path) -> String {
    let stem = entry
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "main".to_string());
    if stem == "mod" {
        entry
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or(stem)
    } else {
        stem
    }
}

/// 路径是否位于某个项目的 `.yaoxiang/vendor/` 下。
pub(crate) fn is_vendor_path(path: &Path) -> bool {
    let mut prev = None;
    for component in path.components() {
        let name = component.as_os_str().to_string_lossy();
        if prev.as_deref() == Some(".yaoxiang") && name == "vendor" {
            return true;
        }
        prev = Some(name.to_string());
    }
    false
}

/// 遮蔽事件：文件路径、use 路径、use 的 span、被遮蔽的包名
///
/// pub(crate)：P4 4.2.2 起 driver（L1）的 Discovery 臂消费本类型；
/// 编排辅助类型随 4.2.3-4.2.4 迁移完随归属归位
pub(crate) type ShadowEvent = (PathBuf, String, crate::util::span::Span, String);

/// 发现产物：可达文件、use 边集合、遮蔽事件
///
/// pub(crate)：同 `ShadowEvent` 的过渡性放宽（4.2.2）
pub(crate) type Discovery = (Vec<DiscoveredFile>, HashSet<PathBuf>, Vec<ShadowEvent>);

/// 同 `discover_with_used` 的前身 `discover`（2026-10-26 随零调用者清账删除），
/// 附带 use 边信息：被 ≥1 个文件 `use` 的文件路径集合
/// （canonical 化，与发现文件路径同口径比对）——角色推断的 Lib 信号（RFC-029f）；
/// 以及本地模块遮蔽依赖包事件（RFC-014 §项目模式，W1006）。
///
/// pub(crate)：P4 4.2.2 起 driver 的 Discovery 臂直调（MultiFile 取文件
/// 集，Check 另取 use 边与遮蔽事件）；随 4.2.3-4.2.4 迁移归位
/// 沿 `use` BFS 发现编译单元集；若指定 `allowed_root`，在每次读取真实磁盘文件前
/// 强制校验 canonical 路径落在 `allowed_root` 内（阻断经符号链接或间接导入越界读取）。
pub(crate) fn discover_with_used(
    entry: &Path,
    allowed_root: Option<&Path>,
) -> Result<Discovery, OrchestratorError> {
    let canon_allowed_root =
        allowed_root.map(|r| r.canonicalize().unwrap_or_else(|_| r.to_path_buf()));
    let project_root = find_project_root(entry);
    // RFC-014c 6c：工作空间成员上下文——严格可见性（成员只见自己声明的依赖）
    // 与成员引用/path 依赖的路径解析都从这里出发
    let member_ctx = project_root.as_deref().and_then(member_context);
    // RFC-014 §项目模式：lock 优先的 vendor 解析——lock 有条目的依赖只解析
    // 锁定版本目录（读取失败降级为无 lock，回退最高版本）。
    // 成员的 lock/vendor 都在工作空间根（决议 3：根 lockfile 唯一）
    let lock_base: Option<PathBuf> = member_ctx
        .as_ref()
        .map(|c| c.ws_root.clone())
        .or_else(|| project_root.clone());
    // lock 读取依赖 package 模块（wasm32 下不编译），降级为无 lock
    #[cfg(not(target_arch = "wasm32"))]
    let lock_versions: HashMap<String, String> = lock_base
        .as_deref()
        .and_then(|root| super::consistency::lock_versions(root).ok())
        .unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    let lock_versions: HashMap<String, String> = HashMap::new();
    let mut files: Vec<DiscoveredFile> = Vec::new();
    let mut used_by: HashSet<PathBuf> = HashSet::new();
    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut key_to_path: HashMap<String, PathBuf> = HashMap::new();
    // (路径, 模块键, 嵌入源)——嵌入 std 模块（std.test）的路径是虚拟的，源随身带
    let mut queue: VecDeque<(PathBuf, String, Option<&'static str>)> = VecDeque::new();
    queue.push_back((entry.to_path_buf(), entry_module_key(entry), None));
    // RFC-014 §项目模式：本地模块遮蔽依赖包事件（文件路径, use 路径, span, 包名）
    let mut shadow_events: Vec<ShadowEvent> = Vec::new();

    while let Some((path, key, embedded)) = queue.pop_front() {
        let canon = if embedded.is_none() {
            if let Some(root) = canon_allowed_root.as_deref() {
                let real = path.canonicalize().map_err(|e| OrchestratorError::Io {
                    path: path.display().to_string(),
                    reason: e.to_string(),
                })?;
                if !real.starts_with(root) {
                    return Err(OrchestratorError::Io {
                        path: path.display().to_string(),
                        reason: format!(
                            "path resolves outside allowed project root '{}'",
                            root.display()
                        ),
                    });
                }
                real
            } else {
                path.canonicalize().unwrap_or_else(|_| path.clone())
            }
        } else {
            path.clone()
        };
        if !visited.insert(canon) {
            continue; // 包内循环导入：已处理过
        }
        if let Some(prev) = key_to_path.get(&key) {
            // 同一模块键映射到两个不同文件：双根产生歧义，显式报错而非静默遮蔽
            return Err(OrchestratorError::Ambiguous {
                key: key.clone(),
                first: prev.display().to_string(),
                second: path.display().to_string(),
            });
        }
        let source = match embedded {
            Some(src) => src.to_string(),
            None => std::fs::read_to_string(&path).map_err(|e| OrchestratorError::Io {
                path: path.display().to_string(),
                reason: e.to_string(),
            })?,
        };
        key_to_path.insert(key.clone(), path.clone());

        let importer_dir = path.parent().map(|p| p.to_path_buf());
        for use_ref in scan_use_refs(&source) {
            let use_path = use_ref.path;
            // std 整体或 native std 模块不走文件解析
            if use_path == "std" {
                continue;
            }
            if use_path.starts_with("std.") {
                // RFC-036 §4：native 未命中时查嵌入源（std.test 等纯 YaoXiang std）
                if let Some(src) = crate::std::yx_sources::embedded_std_source(&use_path) {
                    let virtual_path = PathBuf::from(format!("<{}>", use_path.replace('.', "/")));
                    queue.push_back((virtual_path, use_path, Some(src)));
                }
                continue;
            }
            // 未命中留给 typecheck 报「模块未找到」，发现阶段不判死
            if let Some((resolved, shadows_dep)) = resolve_module_path(
                &use_path,
                importer_dir.as_deref(),
                project_root.as_deref(),
                &lock_versions,
                member_ctx.as_ref(),
            ) {
                if shadows_dep {
                    // RFC-014 §项目模式：本地模块遮蔽依赖包（W1006，
                    // span 指向 use 路径）
                    let pkg = use_path.split('.').next().unwrap_or(&use_path).to_string();
                    shadow_events.push((path.clone(), use_path.clone(), use_ref.span, pkg));
                }
                // use 边：被引用文件记入 used_by（角色推断 Lib 信号）
                used_by.insert(resolved.canonicalize().unwrap_or_else(|_| resolved.clone()));
                queue.push_back((resolved, use_path, None));
            }
        }
        files.push(DiscoveredFile {
            module_key: key,
            path,
            source,
        });
    }

    // #117 硬切换补齐：for 循环脱糖调用迭代协议
    // std.list.iter/has_next/next，该协议由纯 yx 模块提供（src/std/list.yx），
    // 必须无条件纳入编译单元——单文件路径由 merge_embedded_std_ir 注入，
    // 多文件发现此前只认显式 use（不对称缺陷：编译通过、运行期 E6006，
    // 2026-10-09 探针实证）。规则与单文件同源：已显式 use 则不重复纳入。
    if !files.iter().any(|f| f.module_key == "std.list") {
        if let Some(src) = crate::std::yx_sources::embedded_std_source("std.list") {
            files.push(DiscoveredFile {
                module_key: "std.list".to_string(),
                path: PathBuf::from("<std/list>"),
                source: src.to_string(),
            });
        }
    }

    // 稳定顺序，保证编译/合并可复现
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((files, used_by, shadow_events))
}

/// 从 entry 向上找最近的含 yaoxiang.toml 的目录（项目根）。
///
/// 返回值恒为绝对路径。相对入口（`yaoxiang run main.yx`）的
/// entry.parent() 是空路径；原样返回会让消费方的 canonicalize 失败并
/// 退化为空路径，而 Path::starts_with("") 对任意路径恒真——「项目内文件」
/// 判据随之全放行（#578：std 虚拟单元 <std/list> 被判成项目内文件，项目
/// 模式 run 对 std 内部函数误报 23-25 条 W1001）。空路径按 cwd 处理；
/// std::path::absolute 只做词法归一，不解析符号链接、不加 Windows
/// verbatim 前缀，避免把 \\?\ 形态泄漏进错误渲染路径。
pub(crate) fn find_project_root(entry: &Path) -> Option<PathBuf> {
    let mut dir = entry.parent();
    while let Some(d) = dir {
        if d.join("yaoxiang.toml").exists() {
            return Some(absolute_dir(d));
        }
        dir = d.parent();
    }
    None
}

/// 目录的绝对形态（find_project_root 的唯一规范化点）。
///
/// 空路径 = cwd（相对入口的父目录形态）；其余交给 std::path::absolute
/// ——它同时消掉 . 与 .. 组件，使「根 + 模块相对路径」拼出的发现路径
/// 保持可读、可排序。
fn absolute_dir(dir: &Path) -> PathBuf {
    if dir.as_os_str().is_empty() {
        return std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    }
    std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf())
}

/// 解析模块路径为文件：`a.b` → `<base>/a/b.yx` 或 `<base>/a/b/mod.yx`。
/// 顺序（RFC-014 §模块解析顺序）：导入者目录 → 项目根（本地，最高优先级）
/// → 工作空间成员引用 / path 依赖（6c，成员上下文）→ vendor 依赖（lock 优先）。
///
/// 返回 `(路径, 是否遮蔽依赖包)`：本地命中且 vendor 中存在同名首段的包
/// 目录时为 true（RFC-014 §项目模式：遮蔽发 W1006）。
fn resolve_module_path(
    use_path: &str,
    importer_dir: Option<&Path>,
    project_root: Option<&Path>,
    lock_versions: &HashMap<String, String>,
    member: Option<&MemberCtx>,
) -> Option<(PathBuf, bool)> {
    let pkg = use_path.split('.').next().unwrap_or(use_path);

    // RFC-014c 6c：成员引用与 path 依赖按路径解析（总纲：path 依赖视同
    // 本地模块的延伸，不经核心包源）
    if let Some(ctx) = member {
        if let Some(ref_root) = ctx.refs.get(pkg) {
            return resolve_in_package_root(use_path, ref_root).map(|p| (p, false));
        }
        if let Some(dep_root) = ctx.path_deps.get(pkg) {
            return resolve_in_package_root(use_path, dep_root).map(|p| (p, false));
        }
    }

    let rel: PathBuf = use_path.split('.').collect();
    for base in [importer_dir, project_root].into_iter().flatten() {
        for cand in [
            base.join(&rel).with_extension("yx"),
            base.join(&rel).join("mod.yx"),
        ] {
            if cand.is_file() {
                // 遮蔽判定：vendor 中存在同首段包目录（本地已优先胜出）。
                // 成员的 vendor 在工作空间根，且只对可见依赖有意义
                let vendor_base = member.as_ref().map(|c| c.ws_root.as_path());
                let shadowed = match vendor_base {
                    Some(root) => {
                        vendor_has_package(root, use_path)
                            && member.map(|c| c.visible.contains(pkg)).unwrap_or(true)
                    }
                    None => project_root
                        .map(|root| vendor_has_package(root, use_path))
                        .unwrap_or(false),
                };
                return Some((cand, shadowed));
            }
        }
    }

    // vendor：成员 → 工作空间根（严格可见性：只解析自己声明的依赖）；
    // 非成员 → 项目根全量
    let (vendor_base, visible): (&Path, Option<&HashSet<String>>) = match member {
        Some(ctx) => (ctx.ws_root.as_path(), Some(&ctx.visible)),
        None => (project_root?, None),
    };
    if let Some(path) = resolve_in_vendor_with_lock(
        use_path,
        vendor_base,
        lock_versions.get(pkg).map(|v| v.as_str()),
        visible,
    ) {
        return Some((path, false));
    }
    None
}

/// RFC-014c 6c：工作空间成员的解析上下文（严格可见性）
struct MemberCtx {
    /// 工作空间根（共享 vendor 与共享 lock 所在，2026-09-15 决议 3）
    ws_root: PathBuf,
    /// 成员引用：依赖名 → 被引用成员的包根
    refs: HashMap<String, PathBuf>,
    /// path 依赖：依赖名 → 依赖包根（相对成员根展开）
    path_deps: HashMap<String, PathBuf>,
    /// 严格可见集：成员声明的版本类依赖（git/裸版本）包名——
    /// 共享 vendor 只解析这些（防幽灵依赖，pnpm 纪律）
    visible: HashSet<String>,
}

/// 计算入口文件所属工作空间成员的解析上下文；非成员（独立项目/工作空间根
/// 自身）返回 None
#[cfg(not(target_arch = "wasm32"))]
fn member_context(project_root: &Path) -> Option<MemberCtx> {
    let ws_root = crate::package::workspace::find_workspace_root(project_root)?;
    if ws_root == project_root {
        return None; // 工作空间根自身不是成员（根 toml 无 [package]）
    }
    let ws = crate::package::workspace::load_workspace(&ws_root).ok()?;
    let member = ws.members.iter().find(|m| m.root == project_root)?;

    let mut refs = HashMap::new();
    let mut path_deps = HashMap::new();
    let mut visible = HashSet::new();
    for (name, value) in member
        .manifest
        .dependencies
        .iter()
        .chain(member.manifest.dev_dependencies.iter())
    {
        match value {
            toml::Value::Table(t) => match t.get("workspace") {
                Some(toml::Value::String(key)) => {
                    if let Some(target) = ws.members.iter().find(|m| m.name == *key) {
                        refs.insert(name.clone(), target.root.clone());
                    }
                }
                _ => {
                    if let Some(p) = t.get("path").and_then(|v| v.as_str()) {
                        path_deps.insert(name.clone(), member.root.join(p));
                    } else {
                        visible.insert(name.clone());
                    }
                }
            },
            // 裸版本 → 版本类依赖，vendor 可见
            _ => {
                visible.insert(name.clone());
            }
        }
    }

    Some(MemberCtx {
        ws_root,
        refs,
        path_deps,
        visible,
    })
}

#[cfg(target_arch = "wasm32")]
fn member_context(_project_root: &Path) -> Option<MemberCtx> {
    // package 模块（工作空间解析）在 wasm32 下不编译，降级为非成员
    None
}

/// 在包根的 `src/` 布局中解析 `use <pkg>[.<rest>]`（成员引用与 path 依赖；
/// 布局与 vendor 条目同构，无版本后缀），应用该包的导入面（RFC-029f）
fn resolve_in_package_root(
    use_path: &str,
    pkg_root: &Path,
) -> Option<PathBuf> {
    let (pkg, rest) = match use_path.split_once('.') {
        Some((pkg, rest)) => (pkg, Some(rest)),
        None => (use_path, None),
    };
    let surface = dep_import_surface(pkg_root);
    let src = pkg_root.join("src");

    // 裸名时同时尝试 key 与 [package].name 形态的目录（014c：两者可不同）
    // manifest 读取依赖 package 模块（wasm32 下不编译），降级为只尝试 key
    let mut pkg_names = vec![pkg.to_string()];
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(manifest) = PackageManifest::load(pkg_root) {
        let pn = manifest.package.name;
        if pn != *pkg && !pkg_names.contains(&pn) {
            pkg_names.push(pn);
        }
    }

    let mut tries: Vec<PathBuf> = Vec::new();
    match rest {
        Some(rest) => {
            let rel: PathBuf = rest.split('.').collect();
            for name in &pkg_names {
                tries.push(src.join(name).join(&rel).with_extension("yx"));
                tries.push(src.join(name).join(&rel).join("mod.yx"));
            }
            tries.push(src.join(&rel).with_extension("yx"));
            tries.push(src.join(&rel).join("mod.yx"));
        }
        None => {
            for name in &pkg_names {
                tries.push(src.join(name).with_extension("yx"));
                tries.push(src.join(name).join("mod.yx"));
            }
            tries.push(src.join("lib.yx"));
            tries.push(src.join("main.yx"));
            tries.push(pkg_root.join("mod.yx"));
        }
    }

    for cand in tries {
        if cand.is_file() {
            if let Some(allowed) = &surface {
                let cand_canon = cand.canonicalize().unwrap_or_else(|_| cand.clone());
                if !allowed.contains(&cand_canon) {
                    continue; // 不在导出面：跨包不可见
                }
            }
            return Some(cand);
        }
    }
    None
}

/// vendor 中是否存在该 use 路径首段对应的包目录（`<pkg>-*`）
fn vendor_has_package(
    project_root: &Path,
    use_path: &str,
) -> bool {
    let vendor_dir = project_root.join(".yaoxiang").join("vendor");
    if !vendor_dir.is_dir() {
        return false;
    }
    let pkg = use_path.split('.').next().unwrap_or(use_path);
    let prefix = format!("{pkg}-");
    std::fs::read_dir(&vendor_dir)
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(&prefix) && e.path().is_dir())
        })
        .unwrap_or(false)
}

/// 依赖包的导入面（RFC-029f）：`[exports]` 值集合优先，`[lib].path` 次之；
/// 无 manifest 或两者皆无 → None（全放行）。wasm32 下 package 模块不编译，
/// 返回 None（不过滤，行为安全）。
#[cfg(not(target_arch = "wasm32"))]
fn dep_import_surface(dep_root: &Path) -> Option<std::collections::HashSet<PathBuf>> {
    let manifest = PackageManifest::load(dep_root).ok()?;
    let exports: Vec<String> = manifest.exports.values().cloned().collect();
    let lib_path = manifest.lib.as_ref().map(|lib| lib.path.clone());
    roles::import_surface_views(dep_root, &exports, lib_path.as_deref())
}

#[cfg(target_arch = "wasm32")]
fn dep_import_surface(_dep_root: &Path) -> Option<std::collections::HashSet<PathBuf>> {
    None
}

/// 在 `<project_root>/.yaoxiang/vendor/` 中解析 `use <pkg>[.<rest>]`。
///
/// 布局（RFC-014 §模块解析顺序）：`<pkg>-<ver>/src/<pkg>/<rest>.yx`；
/// 裸包名回退 `<pkg>-<ver>/src/<pkg>.yx`、`src/lib.yx`、`src/main.yx`、`mod.yx`。
/// 版本选择：lock 锁定的版本优先（RFC-014 §项目模式， vendor/lock 一致性由
/// `consistency` 前置把关）；lock 无条目时取最高版本（旧语义，未 install 的
/// 项目仍可解析手放的 vendor 目录）。
/// `locked_version` 为 `Some(v)` 时仅尝试 `<pkg>-v` 目录（精确命中 lock）；
/// 为 `None` 时回退最高版本（供 LSP 与单文件等无 lock 上下文的调用方）。
/// `visible`（RFC-014c 6c 严格可见性）为 Some 时，包名不在集合内一律不解析
/// ——工作空间成员只见自己声明的依赖，共享 vendor 里别人声明的包不可见。
pub(crate) fn resolve_in_vendor_with_lock(
    use_path: &str,
    project_root: &Path,
    locked_version: Option<&str>,
    visible: Option<&HashSet<String>>,
) -> Option<PathBuf> {
    let vendor_dir = project_root.join(".yaoxiang").join("vendor");
    if !vendor_dir.is_dir() {
        return None;
    }
    let (pkg, rest) = match use_path.split_once('.') {
        Some((pkg, rest)) => (pkg, Some(rest)),
        None => (use_path, None),
    };
    // 严格可见性：未声明即未安装（pnpm 纪律，防幽灵依赖）
    if let Some(vis) = visible {
        if !vis.contains(pkg) {
            return None;
        }
    }
    let prefix = format!("{pkg}-");

    let mut candidates: Vec<(String, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(&vendor_dir).ok()?.flatten() {
        let dir_name = entry.file_name().to_string_lossy().to_string();
        let Some(version) = dir_name.strip_prefix(&prefix) else {
            continue;
        };
        // lock 精确选择：只收锁定版本（其余候选不进入解析）
        if let Some(locked) = locked_version {
            if version != locked {
                continue;
            }
        }
        let path = entry.path();
        if path.is_dir() {
            candidates.push((version.to_string(), path));
        }
    }
    candidates.sort_by(|a, b| compare_version(&b.0, &a.0));

    for (_, dep) in candidates {
        // RFC-029f 导入面：依赖包有声明面（[exports]/[lib]）时，仅面内文件
        // 可被跨包 use——越界候选视为未命中，留给 typecheck 报模块未找到
        let surface = dep_import_surface(&dep);
        let src = dep.join("src");
        let tries: Vec<PathBuf> = match rest {
            Some(rest) => {
                let rel: PathBuf = rest.split('.').collect();
                vec![
                    src.join(pkg).join(&rel).with_extension("yx"),
                    src.join(pkg).join(&rel).join("mod.yx"),
                    src.join(&rel).with_extension("yx"),
                    src.join(&rel).join("mod.yx"),
                ]
            }
            None => vec![
                src.join(pkg).with_extension("yx"),
                src.join(pkg).join("mod.yx"),
                src.join("lib.yx"),
                src.join("main.yx"),
                dep.join("mod.yx"),
            ],
        };
        for cand in tries {
            if cand.is_file() {
                if let Some(allowed) = &surface {
                    let cand_canon = cand.canonicalize().unwrap_or_else(|_| cand.clone());
                    if !allowed.contains(&cand_canon) {
                        continue; // 不在导出面：跨包不可见
                    }
                }
                return Some(cand);
            }
        }
    }
    None
}

/// 版本比较：点分数字段数值比较（非数字前缀记 0）；数值相等时正式版排在
/// 预发布版（带非数字后缀，如 `1.0.0-beta`）之前——semver 语义，否则降序
/// 选择会让预发布目录遮蔽正式版；两者同为预发布（或同为正式）时回退字符串。
pub(crate) fn compare_version(
    a: &str,
    b: &str,
) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|part| {
                part.split(|c: char| !c.is_ascii_digit())
                    .next()
                    .and_then(|digits| digits.parse::<u64>().ok())
                    .unwrap_or(0)
            })
            .collect()
    };
    let is_prerelease = |s: &str| {
        s.split('.')
            .any(|part| part.chars().any(|c| !c.is_ascii_digit()))
    };
    parse(a)
        .cmp(&parse(b))
        .then_with(|| match (is_prerelease(a), is_prerelease(b)) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (true, true) | (false, false) => a.cmp(b),
        })
}

#[cfg(test)]
mod tests;

/// use 路径及其源码位置（`use` 关键字到路径末段）
pub(crate) struct UsePathRef {
    pub path: String,
    pub span: crate::util::span::Span,
}

/// 只读 use 行：词法级扫描源码中的模块路径（不解析函数体——RFC-029 发现协议）。
/// 词法失败的文件返回空，真正的错误由后续 parse 阶段报告。
pub(crate) fn scan_use_paths(source: &str) -> Vec<String> {
    scan_use_refs(source).into_iter().map(|u| u.path).collect()
}

/// 同 [`scan_use_paths`]，附带各 use 路径的 span（W1006 遮蔽诊断定位用）
pub(crate) fn scan_use_refs(source: &str) -> Vec<UsePathRef> {
    use crate::frontend::core::lexer::TokenKind;
    let Ok(tokens) = tokenize(source) else {
        return Vec::new();
    };
    let mut paths: Vec<UsePathRef> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if !matches!(tokens[i].kind, TokenKind::KwUse) {
            i += 1;
            continue;
        }
        let use_start = tokens[i].span.start;
        i += 1;
        let mut segments: Vec<String> = Vec::new();
        let mut last_end = use_start;
        while let Some(TokenKind::Identifier(name)) = tokens.get(i).map(|t| &t.kind) {
            segments.push(name.clone());
            last_end = tokens[i].span.end;
            i += 1;
            match tokens.get(i).map(|t| &t.kind) {
                // `use lib.{x}`：模块路径到 { 为止
                Some(TokenKind::Dot)
                    if matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokenKind::LBrace)) =>
                {
                    break;
                }
                Some(TokenKind::Dot) => {
                    i += 1;
                }
                _ => break,
            }
        }
        if segments.is_empty() {
            continue;
        }
        let prefix = segments.join(".");
        let prefix_span = crate::util::span::Span::new(use_start, last_end);
        // `use std.{io, list}`：花括号里的每个名字都是**同一前缀下的子模块**，
        // 需展开成 `std.io` / `std.list`。此前只收集到前缀 `std`，
        // 于是纯 yx 子模块（std.list）永远不被纳入编译单元——`use std.list`
        // 形式正常而 inline 形式报「Native function not found」
        // （`std.test` 同样受影响）。
        let mut expanded = false;
        // 只对 `std.{...}` 展开：`std` 的成员是子模块（`std.list`）；
        // 其他前缀（`use lib.{add_one}`）的成员是**具体导出名**，不是模块路径，
        // 展开会让模块发现阶段去找不存在的 `lib.add_one` 文件（LSP 跨文件导入用例）。
        if prefix == "std"
            && matches!(tokens.get(i).map(|t| &t.kind), Some(TokenKind::Dot))
            && matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokenKind::LBrace))
        {
            i += 2; // 跳过 `.{`
            while let Some(TokenKind::Identifier(name)) = tokens.get(i).map(|t| &t.kind) {
                paths.push(UsePathRef {
                    path: DefPath::item(&prefix, name).project(),
                    span: tokens[i].span,
                });
                expanded = true;
                i += 1;
                match tokens.get(i).map(|t| &t.kind) {
                    Some(TokenKind::Comma) => {
                        i += 1;
                    }
                    _ => break,
                }
            }
        }
        if !expanded {
            paths.push(UsePathRef {
                path: prefix,
                span: prefix_span,
            });
        }
    }
    paths
}

/// 编译一个嵌入 std 模块（std.test 等纯 YaoXiang std，RFC-036 §4）为独立 ModuleIR。
///
/// 单文件模式（pipeline）在入口 IR 生成后调用，把嵌入模块的函数体合并进来——
/// 入口调用经 `short_to_qualified_map` 命名成 `std.test.assert_eq`，合并后即可解析。
/// `registry` 必须与入口 IR 生成共用（共享 SymbolTable），否则嵌入函数与入口调用点的
/// DefId 分属两张表，数值撞车会导致字节码按 DefId 分发到错误函数（#94）。
///
/// 02 §改动清单：入口已瘦身为 `Program { kind: Embedded }`
/// 构造器并转调 Driver——阶段表以 `src/driver/program.rs` 的
/// `EMBEDDED_STAGES`（由 `ProgramKind::Embedded` 派生）为**唯一权威**，
/// 本注释不抄录清单；各阶段的执行体见 `crate::driver` 的阶段臂
///（共享 registry 经 `Program::with_shared_registry` 注入）。错误路径文本从
/// `<std.test> (embedded std)` 归一为单元虚拟路径 `<std/test>`
///（仅编译器内部错误面——嵌入 std 自身损坏才可达，无测试钉住）。
pub fn compile_embedded_module(
    key: &str,
    registry: &ModuleRegistry,
    config: crate::frontend::config::CompileConfig,
) -> Result<ModuleIR, OrchestratorError> {
    let source =
        crate::std::yx_sources::embedded_std_source(key).ok_or_else(|| OrchestratorError::Io {
            path: key.to_string(),
            reason: format!("不是嵌入 std 模块: {key}"),
        })?;
    let program = crate::driver::Program::new(
        crate::driver::ProgramKind::Embedded,
        vec![crate::driver::Unit::new(
            key,
            format!("<{}>", key.replace('.', "/")),
            source,
        )],
        config,
    )
    .with_shared_registry(registry.clone());
    let outcome = crate::driver::Driver::new()
        .run(program)
        .map_err(|e| OrchestratorError::Io {
            // Embedded 阶段表全接线且恒为 1 单元——结构性不可达
            path: key.to_string(),
            reason: format!("driver: {e}"),
        })?;
    match outcome.failure {
        Some(e) => Err(e),
        None => outcome.module.ok_or_else(|| OrchestratorError::Io {
            // IrGeneration 成功必产 ModuleIR——结构性不可达
            path: key.to_string(),
            reason: "driver: embedded ir generation produced no module".to_string(),
        }),
    }
}

/// 解析单个文件为 AST。
pub(crate) fn parse_file(
    path: &Path,
    source: &str,
) -> Result<Module, OrchestratorError> {
    let tokens = tokenize(source).map_err(|e| OrchestratorError::Parse {
        path: path.display().to_string(),
        message: format!("{:?}", e),
    })?;
    let result = parser::parse_with_probe(&tokens, &SemanticProbe);
    if result.has_errors {
        let msg = result
            .errors
            .iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        return Err(OrchestratorError::Parse {
            path: path.display().to_string(),
            message: msg,
        });
    }
    Ok(result.module)
}

/// 提取一个文件的模块信息：跑签名收集，导出所有顶层绑定的真实类型。
///
/// `namespace`：谓词名可见面（#522）——签名收集阶段不跑
/// 第零遍、导入未并，谓词判定只能走声明级 namespace；调用方（driver 的
/// Registry 臂）须传全部可见单元的 scan 并集。
pub(crate) fn extract_module_info(
    module_key: &str,
    ast: &Module,
    namespace: &crate::frontend::core::sema::probe::TypeLevelNamespace,
) -> ModuleInfo {
    let mut checker = TypeChecker::new(module_key);
    // 单元键与限定开关：Registry 面产出的是**跨单元**的
    // 方法身份与 IR 名，与 lower 的多文件形态同源（单元键存在 ⇒ 限定）。
    checker.env().unit_key = module_key.to_string();
    checker.env().qualify_methods = true;
    // 编译期谓词 def（#524 甲案）：构建判据与第零遍同源（单源自由函数，
    // `predicate_resolver::collect_predicate_defs`）。H1：必须在 pass1 前补种，
    // 否则 Registry 面把谓词分类成 `Call{Pos,[v]}`（B.4 §四.1）。
    let predicate_defs =
        crate::frontend::core::sema::predicate_resolver::collect_predicate_defs(ast);
    checker.collect_signatures(ast, namespace, &predicate_defs);
    // Registry 面也只能导出已完成既有签名证明的 Dup/Drop 契约。
    checker.finalize_interface_instantiations();
    // #397：无标注顶层绑定也要进导出面——收割推断出的具体类型。
    // 此前这类绑定既不在签名表也无标注可读，导出面直接丢弃，
    // 导入方访问时报误导性的「成员未找到」。
    checker.harvest_untyped_value_bindings(ast);

    // 声明期类型参数名（按声明序）：跨模块调用的单态化需要它们绑定签名里的
    // `TypeRef("A")`。随导出一并携带，调用方不必从签名形态反推
    // （反推区分不了类型参数与普通类型名，会误伤 `Dict(K,V)` / `File` 等）。
    let fn_type_params = checker.generic_fn_type_params_snapshot();
    let fn_type_bounds = checker.generic_fn_type_bounds_snapshot();
    let return_function_targets =
        collect_returned_function_targets(ast, module_key, &fn_type_bounds);
    // 返回借用来源随导出携带：先对库自身做固定点，转发链随被调摘要闭合；
    // 无法闭合的候选保留 Unproven，导入方不会将其当作普通函数放行。
    let borrow_summaries =
        crate::frontend::core::sema::layers::ownership::summarize_module_borrows(ast, |key| {
            if let Some((type_name, method)) = key.rsplit_once('.') {
                if checker
                    .env()
                    .get_method_binding(type_name, method)
                    .is_some_and(|ty| {
                        matches!(
                            ty,
                            MonoType::Fn { return_type, .. }
                                if matches!(return_type.as_ref(), MonoType::Ref { .. })
                        )
                    })
                {
                    return true;
                }
            }
            checker.env().get_var(key).is_some_and(|poly| {
                matches!(
                    &poly.body,
                    MonoType::Fn { return_type, .. }
                        if matches!(return_type.as_ref(), MonoType::Ref { .. })
                )
            })
        });

    // 谓词 def 随导出携带（#524 甲案）：按名附到对应导出上随 Registry 面
    // 携带——导入方 `register_use_export` 按 use 门控并入 `env.predicate_defs`；
    // 未导入的谓词解析失败是正确行为（2026-11-03 用户裁决：use 是唯一跨单元
    // 名引入机制）。同一结果已在 pass1 前补种给签名收集器（H1）。

    // TypeEnvironment 不实现 Clone，只克隆需要的几张表。
    let vars = checker.env().vars.clone();
    let types = checker.env().types.clone();
    let mut info = ModuleInfo::new(module_key.to_string(), ModuleSource::User);
    info.return_function_targets = return_function_targets;
    // RFC-029：导出本文件的方法绑定（如 Point.get_x），供其他文件导入类型后调用。
    info.method_bindings = checker.env().method_bindings.clone();
    // 方法返回借用摘要随模块导出面携带；键与 method_bindings 同源为
    // `DefPath::method(module_key, Type, method)`，不按全局裸名覆盖同名类型。
    for (key, summary) in &borrow_summaries {
        if let Some((type_name, method)) = key.rsplit_once('.') {
            info.method_borrow_summaries.insert(
                DefPath::method(module_key, type_name, method),
                summary.clone(),
            );
        }
    }
    // RFC-029f 改进 4（#464）：方法**重载候选**同源导出。与
    // `method_bindings` 同一趟签名收集产出（pass2 + flush_pending_body_bindings），
    // 候选序 = 定义侧声明序（与 ir_gen 的定义侧混编序同源）——跨单元调用点的
    // 决议按它取名，序一旦错位，调用名与定义名就不再对应。
    info.method_overloads = checker
        .env()
        .method_overload_snapshot()
        .into_iter()
        .collect();
    // issue #568：方法面的调用点槽位事实与 method_bindings 同源导出
    // （方法集合以 env.method_bindings 的键为权威，槽位表按同一投影回查）。
    info.method_call_site_slots = checker.method_call_site_slots();

    for stmt in &ast.items {
        match &stmt.kind {
            StmtKind::TypeDefinition {
                name, definition, ..
            } => {
                if let Some(ty) = lookup_type(&types, name) {
                    // 类型导出不填定义位置：AST 的 TypeDefinition 节点不携带
                    // 名字标识符 span，且 typecheck 侧类型注册不产生定义事件
                    //（4.6.1 口径——两侧都无锚点，保持一致的空缺）
                    let mut export = make_export(
                        module_key,
                        name,
                        ExportKind::Type,
                        ty,
                        &fn_type_params,
                        &fn_type_bounds,
                        None,
                    );
                    // 跨模块类型传播：泛型模板 + 和类型变体 + 接口实现随导出携带
                    export.type_payload = checker.type_def_export_payload(name, definition);
                    // 谓词 def 随导出携带（#524 甲案）——谓词按 TypeDefinition
                    // 形态导出（kind=Type），def 是导入方谓词正格化的唯一模板源
                    if let Some(def) = predicate_defs.get(name.as_str()) {
                        export.predicate_def = Some(def.clone());
                    }
                    // proof-fn 形参清单随导出携带（#527/#551）：**全部** proof-fn
                    // 形态（单参数与多参数）统一直读定义方 `env.vars` 的已登记
                    // 形态（判据单源，不从 AST 重推），导入方经
                    // `PredicateDef::proof_fn_type` 重建同构变量。
                    // #551 缘起：此臂此前只在 def 缺席时走（#527 的多参数分流），
                    // 单参数无标注形参的谓词 def 有登记但 vars 形参表为空（本地
                    // Phase 2.5 臂丢弃无标注形参），导入面便拿 `def.param_type`
                    // 的 Int(64) 默认值重建出本地面没有的形参表——两臂构造的
                    // Fn 形态分歧，本地拒绝、导入放行。分流取消后两臂同源。
                    // 模板面不随行：多参数谓词 `predicate_def` 保持 None，与
                    // 本地面的第零遍收窄一致（E1093 设计面不扩权）。
                    export.proof_fn_params = vars.get(name.as_str())
                        .and_then(|p| {
                            crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_params(&p.body)
                        });
                    info.add_export(export);
                }
            }
            StmtKind::Assign {
                target,
                type_annotation,
                ..
            } => {
                if let Expr::Var(name, name_span) = target.as_ref() {
                    // 定义位置 = 左值标识符自身 span——与 typecheck 定义事件的
                    // `def_span = name_span`（statements.rs 的 Assign 臂）同源同值，
                    // 跨文件 `resolves_to` 的 DefId 因此能命中本文件直接检查
                    // 产出的定义条目。
                    // 谓词 def（#524 甲案）：Assign 形态谓词（体是 lambda/表达
                    // 式，不走类型体）按 Function/Constant 导出，def 同样随
                    // 导出携带——模板面不因声明拼写降级。
                    let predicate_def = predicate_defs.get(name.as_str()).cloned();
                    if let Some(ty) = lookup_var(&vars, name) {
                        // 函数/lambda 绑定由 collect_signatures 收集 → 在 vars 中。
                        let kind = if matches!(ty, MonoType::Fn { .. }) {
                            ExportKind::Function
                        } else {
                            ExportKind::Constant
                        };
                        let mut export = make_export(
                            module_key,
                            name,
                            kind,
                            ty,
                            &fn_type_params,
                            &fn_type_bounds,
                            Some(*name_span),
                        );
                        export.predicate_def = predicate_def;
                        // q=0 事实随导出携带（#539）：**定义方已登记形态直读**
                        //（判据单源，不从 AST 重推）——binder 清单读签名收集期
                        // 写入 vars 的 `PolyType`（`collect_function_signature` 的
                        // `new_with_const` 登记口），调用点形参名读同一次 walk 的
                        // 槽位表（`call_site_slot`）。常量导出的 PolyType 无
                        // binder、槽位表无条目，两字段自然为空表。
                        export.const_binders = vars
                            .get(name.as_str())
                            .map(|p| p.const_binders.clone())
                            .unwrap_or_default();
                        export.call_site_params = checker
                            .call_site_slot(name)
                            .map(|s| s.names)
                            .unwrap_or_default();
                        export.borrow_summary = borrow_summaries.get(name).cloned();
                        info.add_export(export);
                    } else if let Some(type_ann) = type_annotation {
                        // 普通常量（如 `value: Int = 7`）不会被当作签名收集，
                        // 从类型标注导出其类型。
                        let ty = MonoType::from(type_ann.clone());
                        let mut export = make_export(
                            module_key,
                            name,
                            ExportKind::Constant,
                            ty,
                            &fn_type_params,
                            &fn_type_bounds,
                            Some(*name_span),
                        );
                        export.predicate_def = predicate_def;
                        info.add_export(export);
                    }
                }
            }
            _ => {}
        }
    }

    info.return_function_targets
        .retain(|name, _| info.exports.contains_key(name));
    info
}

struct ExportReturnTargetResolver<'a> {
    fn_type_bounds: &'a HashMap<String, Vec<Vec<MonoType>>>,
    function_targets: &'a HashMap<String, String>,
}

impl ReturnTargetResolver for ExportReturnTargetResolver<'_> {
    fn resolve_value_target(
        &self,
        expr: &Expr,
    ) -> Option<String> {
        let Expr::Var(name, _) = expr else {
            return None;
        };
        if self.fn_type_bounds.contains_key(name) {
            Some(name.clone())
        } else {
            self.function_targets.get(name).cloned()
        }
    }
    fn has_task_safe_bound(
        &self,
        target: &str,
    ) -> bool {
        target_has_task_safe_bound(self.fn_type_bounds, target)
    }
}

/// 顶层不可变 getter 的静态返回目标：复用共享 ReturnTargetFlow 判断所有出口
/// 严格同一泛型函数目标（含同目标条件/早退）时，携带其全路径与声明期 bounds；
/// 混合/动态/未知目标不导出元数据。
fn collect_returned_function_targets(
    ast: &Module,
    module_key: &str,
    fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
) -> HashMap<String, ReturnedFunctionTarget> {
    let mut function_targets: HashMap<String, String> = HashMap::new();
    let mut returned_targets: HashMap<String, (String, bool)> = HashMap::new();
    for stmt in &ast.items {
        let StmtKind::Assign {
            target,
            value,
            is_mut,
            ..
        } = &stmt.kind
        else {
            continue;
        };
        let Expr::Var(name, _) = target.as_ref() else {
            continue;
        };
        let selected = if *is_mut {
            None
        } else if let Some(value) = value.as_deref() {
            match value {
                Expr::Var(source, _) => {
                    if let Some((target, conservative)) = returned_targets.get(source) {
                        Some((true, target.clone(), *conservative))
                    } else {
                        function_targets
                            .get(source)
                            .cloned()
                            .or_else(|| {
                                fn_type_bounds
                                    .contains_key(source)
                                    .then_some(source.clone())
                            })
                            .map(|target| (false, target, false))
                    }
                }
                Expr::Lambda { body, .. } => {
                    let resolver = ExportReturnTargetResolver {
                        fn_type_bounds,
                        function_targets: &function_targets,
                    };
                    resolve_block_exit_evidence_with_resolver(body, &resolver, true)
                        .map(|evidence| (true, evidence.target, evidence.conservative))
                }
                _ => None,
            }
        } else {
            None
        };
        function_targets.remove(name);
        returned_targets.remove(name);
        if let Some((is_return, target, conservative)) = selected {
            if is_return {
                returned_targets.insert(name.clone(), (target, conservative));
            } else {
                function_targets.insert(name.clone(), target);
            }
        }
    }
    returned_targets
        .into_iter()
        .filter_map(|(name, (local_target, conservative))| {
            let bounds = fn_type_bounds.get(&local_target)?.clone();
            let target = DefPath::item(module_key, &local_target).project();
            Some((
                name,
                ReturnedFunctionTarget {
                    target,
                    bounds: Some(bounds),
                    conservative,
                },
            ))
        })
        .collect()
}

/// 构造单个导出项。
///
/// `fn_type_params` 是本模块的**声明期类型参数名快照**（名字 → 按声明序的参数名，
/// 签名收集阶段填表；见 [`TypeChecker::generic_fn_type_params_snapshot`]）。
/// 只有**函数类导出**把它带进 [`Export::type_params`]**：
/// 类型/常量导出没有「声明期类型参数」可言；非泛型函数在快照里查不到键 → `None`。
/// 与 std 路径（`embedded_std_module_info`）同构——两条导出面都从同一张声明表取值。
fn make_export(
    module_key: &str,
    name: &str,
    kind: ExportKind,
    ty: MonoType,
    fn_type_params: &HashMap<String, Vec<String>>,
    fn_type_bounds: &HashMap<String, Vec<Vec<MonoType>>>,
    definition_span: Option<crate::util::span::Span>,
) -> Export {
    // 快照只登记泛型函数，故 `Function` 之外的 kind 即使同名也拿不到值；
    // 仍显式按 kind 收敛，避免将来快照语义扩展时把类型/常量卷进来。
    let type_params = if matches!(kind, ExportKind::Function) {
        fn_type_params.get(name).cloned()
    } else {
        None
    };
    let type_param_bounds = type_params.as_ref().map(|params| {
        fn_type_bounds
            .get(name)
            .cloned()
            .unwrap_or_else(|| vec![Vec::new(); params.len()])
    });
    Export {
        name: name.to_string(),
        // 限定名是路径的**投影**：拼接只在 `DefPath::project` 一处发生。
        full_path: DefPath::item(module_key, name).project(),
        kind,
        signature: String::new(),
        mono_type: Some(ty),
        type_params,
        type_param_bounds,
        param_names: None,
        type_payload: None,
        definition_span,
        predicate_def: None,
        proof_fn_params: None,
        // q=0 事实（#539）由调用方按定义方已登记形态填充；此处默认空表
        //（非函数导出 / 无 q=0 位）。
        const_binders: Vec::new(),
        call_site_params: Vec::new(),
        borrow_summary: None,
    }
}

/// 类型表按**写名**取类型体（解析经 TypeTable::get 的唯一解析点）。
fn lookup_type(
    map: &TypeTable,
    name: &str,
) -> Option<MonoType> {
    map.get(name).map(|p| p.body.clone())
}

/// 值环境（env.vars，键是写名）按名取类型体。
fn lookup_var(
    map: &HashMap<String, PolyType>,
    name: &str,
) -> Option<MonoType> {
    map.get(name).map(|p| p.body.clone())
}

#[cfg(test)]
mod export_type_params_tests {
    //! RFC-039 §3.4.8 ①（D2 裁甲，2026-10-10）：用户模块导出携带声明期类型参数快照。
    //!
    //! 快照按声明序给出被调函数的真实类型参数名——跨模块限定调用的单态化只有
    //! 拿到名字才能绑定签名里的 `TypeRef("A")`；类型/常量导出不携带。

    use super::extract_module_info;
    use crate::frontend::module::Export;

    /// 取导出面里名为 `name` 的导出；缺失即断言失败（附可用导出清单）。
    fn export_named(
        info: &crate::frontend::module::ModuleInfo,
        name: &str,
    ) -> Export {
        info.exports
            .get(name)
            .cloned()
            .unwrap_or_else(|| panic!("导出面缺少 {name}，实际: {:?}", info.exports.keys()))
    }

    /// 函数导出带声明名快照，类型/常量导出一律 None——按 `ExportKind` 区分。
    #[test]
    fn test_user_module_function_exports_carry_declared_type_params_snapshot() {
        // Arrange：一个模块同时给出泛型函数、非泛型函数、类型与常量
        let source = "read: (T: Type) -> (x: &T) -> T = (x) => x\n\
                      \nplain: (n: Int) -> Int = (n) => n\n\
                      \nBox: Type = { inner: Int }\n\
                      \nvalue: Int = 7\n";
        let tokens = crate::frontend::core::tokenize(source).expect("模块源码必须可词法分析");
        let parsed = crate::frontend::core::parser::parse_with_probe(
            &tokens,
            &crate::frontend::core::sema::SemanticProbe,
        );
        assert!(
            !parsed.has_errors,
            "模块源码必须可解析：{:?}",
            parsed.errors
        );

        // Act
        let info = extract_module_info(
            "lib",
            &parsed.module,
            &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&parsed.module),
        );

        // Assert：按 kind 区分——仅函数类导出携带，其余一律 None
        assert_eq!(
            export_named(&info, "read").type_params,
            Some(vec!["T".to_string()]),
            "泛型函数导出的 type_params 必须是声明序声明名 [T]（权威来源）"
        );
        assert_eq!(
            export_named(&info, "plain").type_params,
            None,
            "非泛型函数导出的 type_params 必须保持 None"
        );
        assert_eq!(
            export_named(&info, "Box").type_params,
            None,
            "类型导出的 type_params 必须保持 None（声明期类型参数只属于函数）"
        );
        assert_eq!(
            export_named(&info, "value").type_params,
            None,
            "常量导出的 type_params 必须保持 None（声明期类型参数只属于函数）"
        );
    }

    /// #511：接口约束 `(T: Add)`（type-system.md:151）与值依赖 const `(N: Int)`
    /// （type-system.md:47）的形参名必须随导出携带——修前登记口只认
    /// `(T: Type)`（MetaType），这两个形态的 `Export::type_params` 为 None。
    #[test]
    fn test_user_module_function_exports_carry_interface_and_const_param_names() {
        // Arrange：同一模块给出接口约束泛型、const 泛型（语料
        // fn_const_generic.yx 同构）、混合签名（约束段 + const 段，
        // t3-low② 名字表按声明序合排的导出面锚）与普通值参数函数作不变式对照
        let source = "add_of: (T: Add) -> (x: T) -> T = (x) => x\n\
                      \nf: (N: Int) -> (n: N) -> Int = (n) => n\n\
                      \nmixed: (T: Type) -> (N: Int) -> (x: T) -> (n: N) -> T = (x, n) => x\n\
                      \nplain: (n: Int) -> Int = (n) => n\n";
        let tokens = crate::frontend::core::tokenize(source).expect("模块源码必须可词法分析");
        let parsed = crate::frontend::core::parser::parse_with_probe(
            &tokens,
            &crate::frontend::core::sema::SemanticProbe,
        );
        assert!(
            !parsed.has_errors,
            "模块源码必须可解析：{:?}",
            parsed.errors
        );

        // Act
        let info = extract_module_info(
            "lib",
            &parsed.module,
            &crate::frontend::core::sema::probe::TypeLevelNamespace::scan_one(&parsed.module),
        );

        // Assert
        assert_eq!(
            export_named(&info, "add_of").type_params,
            Some(vec!["T".to_string()]),
            "接口约束 (T: Add) 的形参名必须随导出携带"
        );
        assert_eq!(
            export_named(&info, "f").type_params,
            Some(vec!["N".to_string()]),
            "值依赖 const (N: Int) 的形参名必须随导出携带（用途精筛命中）"
        );
        assert_eq!(
            export_named(&info, "mixed").type_params,
            Some(vec!["T".to_string(), "N".to_string()]),
            "混合签名（约束段 T + const 段 N）的名字表必须按声明序合排携带"
        );
        assert_eq!(
            export_named(&info, "plain").type_params,
            None,
            "普通值参数函数（无泛型参数）必须保持 None（登记口扩容不得污染）"
        );
    }

    /// #522 / 3.20.9 批次 t2-M2 阴性发现的补锚：`extract_module_info` 的
    /// namespace 实参必须**跨单元消费**——lib 声明的谓词名经项目并集进入
    /// namespace 后，main 侧 `sum: (N: Int) -> (x: IsPositive(N)) -> Int`
    /// 的 `N` 不得进导出面 `type_params`。CLI 面观察不到此差异（诊断形态
    /// 被 #523 缺口遮蔽），这里直测 ModuleInfo——namespace 实参被弃用
    /// （如换成空集）时本锚红。
    #[test]
    fn test_extract_module_info_consumes_namespace_across_units() {
        // Arrange：lib 声明谓词；main `use` 后声明 const 形参签名——
        // 谓词应用实参位 `N` 是编译期表达式（值），不是类型引用
        let parse = |src: &str| {
            let tokens = crate::frontend::core::tokenize(src).expect("模块源码必须可词法分析");
            let parsed = crate::frontend::core::parser::parse(&tokens);
            assert!(
                !parsed.has_errors,
                "模块源码必须可解析：{:?}",
                parsed.errors
            );
            parsed.module
        };
        let lib = parse("IsPositive: (x: Int) -> Type = { x > 0 }\n");
        let main = parse(
            "use lib.{IsPositive}\n\
             sum: (N: Int) -> (x: IsPositive(N)) -> Int = (x) => x\n",
        );

        // Act：namespace = 全项目声明并集（driver registry 臂的形态），
        // 覆盖 lib 的谓词声明
        let namespace = crate::frontend::core::sema::probe::TypeLevelNamespace::scan([&lib, &main]);
        let info = extract_module_info("main", &main, &namespace);

        // Assert：IsPositive ∈ namespace ⇒ 谓词实参位排除 ⇒ N 不进导出面
        assert_eq!(
            export_named(&info, "sum").type_params,
            None,
            "跨单元谓词声明的实参位 N 不得进导出面 type_params（namespace 跨单元消费锚；\
             实参被弃用为空集时此断言翻红）"
        );
    }
}
