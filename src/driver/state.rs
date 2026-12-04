//! 执行状态与产物类型（4.2.9 自 mod.rs 拆出）。
//!
//! `State` 是一次编译的可变执行上下文（只对 driver 模块树可见）；
//! `DriverOutcome` / `DriverError` / `SkipReason` / `SkippedStage`
//! 是 driver 的对外类型面（经 mod.rs 重导出，路径不变）。

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;

use crate::frontend::core::parser::Module;
use crate::frontend::core::sema::probe::TypeLevelNamespace;
use crate::frontend::core::sema::TypeCheckResult;
use crate::frontend::core::types::mono::MonoType;
use crate::frontend::module::orchestrator::{self, OrchestratorError};
use crate::frontend::module::registry::ModuleRegistry;
use crate::frontend::module::roles::FileRole;
use crate::frontend::pipeline::{CompilationResult, PipelineError};
use crate::middle::passes::mono::instance::InstantiationRequest;
use crate::middle::ModuleIR;
use crate::util::diagnostic::Diagnostic;

use super::obligations::{DeliveryLedger, ObligationSettlement};
use super::{Aggregation, Program, ProgramKind, Stage};

/// 阶段跳过原因（02 §4 文案表的三类）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SkipReason {
    /// 上游阶段失败（Abort 沿数据依赖传播）
    UpstreamFailed(Stage),
    /// 前置义务为空（正常跳过；02 §4：Info 级、不计入警告数）
    NoObligations,
    /// 配置未启用（如 `config.mono.enabled == false`）
    ConfigDisabled,
}

/// 一条跳过记录：阶段 + 原因。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SkippedStage {
    /// 被跳过的阶段
    pub stage: Stage,
    /// 跳过原因
    pub reason: SkipReason,
}

/// Driver 一次运行的产出。
///
/// 产物通道按 ProgramKind 分（各入口的外部契约各归其主，02 草图的单一
/// CompilationResult 无法表达 OrchestratorError 契约）：
/// - SingleFile/WasmPlayground：`result`（pipeline 契约；IR 在 `result.ir`）；
/// - MultiFile：`module`（Linking 产物）+ `failure`（OrchestratorError
///   契约）+ `check_diagnostics`（**仅 W 码警告面**，3.4.6：警告按定义文件
///   归属，`Diagnostic` 不携带文件身份，逐文件载体是唯一可渲染形态）；
///   Check/Lsp：`check_diagnostics`（逐文件收集通道，4.2.2/4.2.3——Lsp
///   由调用方过滤到目标文件）；Embedded 随 4.2.4 落地。
#[derive(Debug)]
pub struct DriverOutcome {
    /// 编译结果（诊断集与 pipeline 时代逐字节相同，C2 判据）
    pub result: CompilationResult,
    /// 多文件合并 IR（Linking 产物；MultiFile 成功时 Some）/ 嵌入 std
    /// 模块的独立 ModuleIR（Embedded 成功时 Some，4.2.4）。Check 形态
    /// 的 merged IR 只作 mono 的输入（3.4.8 ③），此处恒 None
    pub module: Option<ModuleIR>,
    /// 多文件结构化故障（OrchestratorError 契约；失败时 Some）
    pub failure: Option<OrchestratorError>,
    /// 逐文件诊断收集（Check 契约：`Vec<(文件, 该文件诊断)>`，每个发现文件
    /// 都有条目——干净文件为空 Vec；4.2.2）。故障路径（failure 为 Some）
    /// 同样带出已收集条目——故障不清空收集（3.4.8 ③）。
    ///
    /// 3.4.6：MultiFile 也填本字段（只装 W 码警告——错误仍走 `failure`
    /// 契约），故 compile 与 check 两条路径的警告面同源同形。
    pub check_diagnostics: Vec<(PathBuf, Vec<Diagnostic>)>,
    /// 语义数据面（WBS 4.6.1）：仅 CollectAll 形态（LSP 项目内 / LSP 单文件
    /// 兜底）填充——目标文件的全量语义信息 + 非目标文件的顶层导出定义面；
    /// 其余形态恒空（无消费者）。文件身份为 OS 路径（`Unit.path` 的
    /// display 形态），URI 换算在 LSP 摄入边界完成。
    pub semantic_db: crate::frontend::core::sema::semantic_db::SemanticDB,
    /// 被跳过的阶段及原因——仅内部记录；**跳过原因本身不外发诊断**（4.3.1
    /// 契约：上游失败 / 配置关闭导致的跳过不报），它只作为义务结算的
    /// 豁免判据与审计面（02 §4 文案表的外发归后续轮次）
    pub skipped: Vec<SkippedStage>,
    /// 义务账本结算结果（4.3.1；02 §2）——唯一调用点 = `Driver::run` 阶段表
    /// 尾部。`skipped` 之外的第二个内部审计面：谁欠了交付、红名单有没有动
    pub obligations: ObligationSettlement,
}

/// Driver 的结构化错误。
///
/// 4.1.3 下从 `Pipeline::run` 不可达（SingleFile 阶段表全接线、恒为
/// 1 单元），但 `Driver` 是 pub 接口：显式错误优于 panic / `todo!()`。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DriverError {
    /// 阶段臂未接线（4.2 入口合并逐臂落地）
    StageNotWired(Stage),
    /// 程序没有任何编译单元
    EmptyUnits,
    /// 该臂只支持单单元程序（多文件 IR / 单态化随 4.2 / 3.4.8 落地）
    MultiUnitNotWired(Stage),
}

impl fmt::Display for DriverError {
    fn fmt(
        &self,
        f: &mut fmt::Formatter<'_>,
    ) -> fmt::Result {
        match self {
            DriverError::StageNotWired(stage) => write!(
                f,
                "stage {} ({stage:?}) is not wired into the Driver yet (lands with WBS 4.2)",
                stage.slug()
            ),
            DriverError::EmptyUnits => write!(f, "program has no compilation units"),
            DriverError::MultiUnitNotWired(stage) => write!(
                f,
                "stage {} ({stage:?}) supports only single-unit programs until WBS 4.2/3.4.8",
                stage.slug()
            ),
        }
    }
}

impl std::error::Error for DriverError {}

/// 一次编译的可变状态（`Driver::run` 的执行上下文）。
pub(in crate::driver) struct State {
    /// 正在解释的程序
    pub(in crate::driver) program: Program,
    /// 逐编译单元的阶段产物（与 `program.units` 等长、按下标对应）
    pub(in crate::driver) units: Vec<UnitState>,
    /// Parsing 产物（独立存放：多文件 IrGeneration 需要全部 AST 的引用
    /// 视图——挂在 UnitState 上会与逐单元可变访问冲突；orchestrator 时代
    /// asts 同样是独立 Vec）
    pub(in crate::driver) asts: Vec<Option<Module>>,
    /// 已产出的错误诊断（FailFast 下恰为首个失败阶段的那批）
    pub(in crate::driver) errors: Vec<PipelineError>,
    /// 已产出的警告诊断
    pub(in crate::driver) warnings: Vec<Diagnostic>,
    /// 跳过记录（内部审计；4.3 前不外发）
    pub(in crate::driver) skipped: Vec<SkippedStage>,
    /// 已失败的阶段（拓扑跳过的判定依据）
    pub(in crate::driver) failed_stages: Vec<Stage>,
    /// 入口路径与模块键（Discovery 重建 units 前从占位入口单元捕获）
    pub(in crate::driver) entry_path: PathBuf,
    /// 入口模块键（Linking 的 `{entry_key}.main` 查找用）
    pub(in crate::driver) entry_key: String,
    /// 多文件结构化故障（OrchestratorError 契约；与 errors 通道互斥——
    /// 通道选择见 `uses_pipeline_channel`）
    pub(in crate::driver) failure: Option<OrchestratorError>,
    /// Discovery 产物：被 ≥1 个文件 `use` 的文件路径集（canonical 化）——
    /// RoleClassification 的 Lib 信号（RFC-029f；4.2.2）
    pub(in crate::driver) used_by: HashSet<PathBuf>,
    /// Discovery 产物：本地模块遮蔽依赖包事件（W1006，RFC-014 §项目模式）
    /// ——DeadCodeAnalysis 的 Check 形态消费（4.2.2）
    pub(in crate::driver) shadow_events: Vec<orchestrator::ShadowEvent>,
    /// VendorConsistency 产物（Typecheck 的 E5001 install 提示注入用）
    pub(in crate::driver) vendor_root: Option<PathBuf>,
    /// Registry 产物（多文件 Typecheck / IrGeneration 的共享注册表）
    pub(in crate::driver) registry: Option<ModuleRegistry>,
    /// Registry 产物（跨文件方法调用解析，RFC-029）。键是方法身份（WBS 4.9.10 D-1）
    pub(in crate::driver) method_bindings:
        Option<HashMap<crate::frontend::core::types::identity::DefPath, MonoType>>,
    /// Registry 产物：方法面的**调用点槽位事实**（issue #568），与
    /// `method_bindings` 同一可见面、同一趟 Registry 臂产出。Typecheck 臂按单元
    /// 注入 checker（E1113 的槽位判据）。
    pub(in crate::driver) method_call_site_slots:
        Option<HashMap<String, crate::frontend::core::sema::checker::CallSiteSlots>>,
    /// GlobalSlotAlloc 产物（限定名 → 绝对槽位号）
    pub(in crate::driver) global_layout: Option<Vec<(String, usize)>>,
    /// GlobalSlotAlloc 产物（各文件槽位基址）
    pub(in crate::driver) slot_bases: Vec<usize>,
    /// Linking 产物（Check 形态下只作 mono 的输入，不进 DriverOutcome）
    pub(in crate::driver) merged_ir: Option<ModuleIR>,
    /// 义务账本结算结果（`assert_drained` 的产出；随 `DriverOutcome` 外发）
    pub(in crate::driver) obligations: ObligationSettlement,
    /// 语义数据面（WBS 4.6.1）：CollectAll 形态（LSP 项目内 / LSP 单文件
    /// 兜底）由 Typecheck 臂按单元汇入——Lsp 取目标文件（无论诊断成败，
    /// 染色/跳转在打字中间态不消失），SingleFile 兜底取唯一单元；此外
    /// Lsp 形态在臂尾从 registry 注入非目标文件的顶层导出定义面
    /// （`external_definitions`）。FailFast 形态不产出（无消费者）。
    pub(in crate::driver) semantic_db: crate::frontend::core::sema::semantic_db::SemanticDB,
    /// 类型级命名空间（谓词名可见面）的缓存：`None` = 尚未算，首次消费时由
    /// [`State::type_level_namespace`] 算出并缓存。
    ///
    /// 缓存的意义是「**唯一一份**」：Registry / Typecheck / IrGeneration 三处
    /// 消费同一个值，生成期不再按本单元自扫（F14-A：那会让生成期与走查期的
    /// 范围分叉——`TypeLevelNamespace::scan` 的契约是「多文件项目传全部单元」）。
    pub(in crate::driver) type_level_namespace: Option<TypeLevelNamespace>,
    /// 全程序实例化请求表（3.4.8 ②）：Linking 臂在**消费各单元 IR 之前**
    /// 聚合产出（`aggregate_instantiation_requests`）——`containing_fn`
    /// 限定化需要逐单元的函数名集合，而那正是 Linking 取走的产物；
    /// Monomorphization 臂读它（多文件形态的请求来源）。
    pub(in crate::driver) aggregated_requests: Vec<InstantiationRequest>,
}

impl State {
    /// 类型级命名空间（谓词名可见面）的**唯一计算点**：全部已 parse 单元的
    /// `scan` 并集，首次消费时算出并缓存。
    ///
    /// 为什么必须是并集：`TypeLevelNamespace::scan` 的契约是「多文件项目传全部
    /// 单元」；走查期（Registry / Typecheck）与生成期（IrGeneration）必须消费
    /// **同一份**（F14-A）。生成期曾按 `scan(once(module))` 自扫，范围比走查期窄；
    /// #527 跨模块谓词注册落地后，两阶段会对同一形参给出相反裁决。
    ///
    /// 前提：Parsing 阶段已结束（所有消费点都在其拓扑后继）。在 parse 之前
    /// 调用会缓存空集——`asts` 为空时的并集确实为空，不是静默降级。
    pub(in crate::driver) fn type_level_namespace(&mut self) -> TypeLevelNamespace {
        if let Some(namespace) = &self.type_level_namespace {
            return namespace.clone();
        }
        let namespace = TypeLevelNamespace::scan(self.asts.iter().flatten());
        self.type_level_namespace = Some(namespace.clone());
        namespace
    }
}

/// 逐编译单元的阶段产物（PerModule 阶段的执行粒度）。
#[derive(Default)]
pub(in crate::driver) struct UnitState {
    /// Typecheck 产物
    pub(in crate::driver) type_result: Option<TypeCheckResult>,
    /// typecheck 警告暂存——外发与否由 DeadCodeAnalysis 臂的门控决定
    /// （pipeline 现状耦合，见该臂注释）
    pub(in crate::driver) typecheck_warnings: Vec<Diagnostic>,
    /// 本单元 typecheck 是否产出错误（死代码门控的 `!has_errors` 半边）
    pub(in crate::driver) typecheck_failed: bool,
    /// IrGeneration（+ Monomorphization 改写）产物。Check 形态也在此暂存
    /// 单元 IR（供 Linking 纯合并与 mono 检查形态消费），但不外发（3.4.8 ③）
    pub(in crate::driver) ir: Option<ModuleIR>,
    /// RoleClassification 产物（RFC-029f 角色；DeadCodeAnalysis 的消费端，4.2.2）
    pub(in crate::driver) role: Option<FileRole>,
    /// 逐文件诊断收集（Check 通道；RoleClassification / Typecheck /
    /// DeadCodeAnalysis / ProofExecution 四臂按拓扑序追加——文件内顺序
    /// 即阶段序，2026-10-09 用户裁决的顺序归一）
    pub(in crate::driver) check_diagnostics: Vec<Diagnostic>,
    /// 交付标记台账（4.3.1）：本单元的哪些义务已在**唯一交付点**交给消费者
    /// （`Stage::ProofExecution` / `Stage::IrGeneration` /
    /// `Stage::Monomorphization` 三臂各一处）
    pub(in crate::driver) delivered: DeliveryLedger,
}

impl State {
    pub(in crate::driver) fn new(mut program: Program) -> Self {
        // 占位入口单元（多文件形态）或唯一单元（单文件形态）——Discovery
        // 臂会重建 units，入口信息先行捕获（run() 已拒绝空 units）
        let entry_path = program.units[0].path.clone();
        let entry_key = program.units[0].key.clone();
        let n = program.units.len();
        // Embedded 形态（4.2.4）：注册表来自调用方注入（阶段表无
        // Registry 阶段）；其余形态由 Registry 臂产出
        let shared_registry = program.shared_registry.take();
        Self {
            program,
            units: (0..n).map(|_| UnitState::default()).collect(),
            asts: (0..n).map(|_| None).collect(),
            errors: Vec::new(),
            warnings: Vec::new(),
            skipped: Vec::new(),
            failed_stages: Vec::new(),
            entry_path,
            entry_key,
            failure: None,
            used_by: HashSet::new(),
            shadow_events: Vec::new(),
            vendor_root: None,
            registry: shared_registry,
            method_bindings: None,
            method_call_site_slots: None,
            global_layout: None,
            slot_bases: Vec::new(),
            merged_ir: None,
            semantic_db: crate::frontend::core::sema::semantic_db::SemanticDB::new(),
            aggregated_requests: Vec::new(),
            type_level_namespace: None,
            obligations: ObligationSettlement::default(),
        }
    }

    /// 记录一次跳过（拓扑判定，非阶段返回值——02 §4）。
    pub(in crate::driver) fn record_skipped(
        &mut self,
        stage: Stage,
        reason: SkipReason,
    ) {
        self.skipped.push(SkippedStage { stage, reason });
    }

    /// 结果通道选择：SingleFile/WasmPlayground 走 PipelineError 通道
    /// （pipeline 外部契约）；其余形态走 OrchestratorError 故障通道
    /// （orchestrator 外部契约，4.2.1）。Check 的诊断主体不走这两条——
    /// 逐文件收集进 `check_diagnostics`（4.2.2）：vendor/发现/解析三类
    /// 硬中止之外，3.4.8 ③ 起 mono 的失败也进收集通道（检查形态），
    /// 故障通道只多一类无结构化诊断可归属的结构错误（Linking 合并冲突）。
    pub(in crate::driver) fn uses_pipeline_channel(&self) -> bool {
        matches!(
            self.program.kind,
            ProgramKind::SingleFile | ProgramKind::WasmPlayground
        )
    }

    /// 记录一次多文件故障（OrchestratorError 通道）并标记阶段失败。
    pub(in crate::driver) fn fail_with(
        &mut self,
        stage: Stage,
        error: OrchestratorError,
    ) {
        self.failure = Some(error);
        self.failed_stages.push(stage);
    }

    /// 聚合模式门控：FailFast 下首个失败阶段即中止（02 §3 草图 break）；
    /// 多文件故障一律中止（compile_project 现状：`?` 传播）。
    pub(in crate::driver) fn should_abort(&self) -> bool {
        if self.failure.is_some() {
            return true;
        }
        matches!(self.program.aggregation, Aggregation::FailFast) && !self.errors.is_empty()
    }

    /// 拓扑判定：本阶段声明的数据依赖中，落在本程序阶段表内且已失败的
    /// 首个上游阶段。
    pub(in crate::driver) fn first_failed_upstream(
        &self,
        stage: Stage,
    ) -> Option<Stage> {
        data_dependencies(stage)
            .iter()
            .find(|dep| self.program.stages().contains(dep) && self.failed_stages.contains(dep))
            .copied()
    }

    /// 收尾：按通道产出。多文件故障直接进 `failure`（OrchestratorError
    /// 契约）；单文件失败时警告按 pipeline 现状一并丢弃
    /// （`CompilationResult::failed` 语义）；`total_duration_ms` 由
    /// 调用方（`Pipeline::run`）覆写。
    pub(in crate::driver) fn into_outcome(mut self) -> DriverOutcome {
        // Check/Lsp 的逐文件收集**先取后判**：硬故障（vendor/发现/解析/
        // 合并冲突）也不清空已收集的诊断——`check_diagnostics` 在故障
        // 路径上同样带出（3.4.8 ③：mono/Linking 进 CHECK 后故障通道与
        // 收集通道并存，收集物不因故障被丢弃）。
        let check_diagnostics = self.take_check_diagnostics();
        if let Some(error) = self.failure.take() {
            return DriverOutcome {
                result: CompilationResult::default(),
                module: None,
                failure: Some(error),
                check_diagnostics,
                // 故障路径同样带出已收集的语义数据面（同 check_diagnostics
                // 的「故障不清空收集」原则——打字中间态 vendor/发现失败时
                // 染色与跳转不消失）
                semantic_db: self.semantic_db,
                skipped: self.skipped,
                obligations: self.obligations,
            };
        }
        // Embedded 产物（4.2.4）：唯一单元的 IR 即最终产物（阶段表无
        // Linking）；MultiFile 的 module 仍由 Linking 臂写入 merged_ir。
        // Check 的 merged IR 是**运行期内部产物**（3.4.8 ③：Linking 纯
        // 合并 + mono 检查形态消费），随本函数丢弃——check 的产物契约
        // 仍只有 check_diagnostics，不因加阶段而多出 IR 面。
        let module = match self.program.kind {
            ProgramKind::Embedded => self.units.first_mut().and_then(|u| u.ir.take()),
            ProgramKind::Check => None,
            _ => self.merged_ir.take(),
        };
        let single_file = self.uses_pipeline_channel();
        let result = if self.errors.is_empty() {
            // SingleFile：unit 0 的 IR 即最终产物
            let ir = if single_file {
                self.units.iter_mut().find_map(|u| u.ir.take())
            } else {
                None
            };
            CompilationResult {
                ir,
                error_count: 0,
                warning_count: self.warnings.len(),
                total_duration_ms: 0,
                errors: Vec::new(),
                warnings: self.warnings,
            }
        } else {
            CompilationResult::failed(self.errors, 0)
        };
        DriverOutcome {
            result,
            module,
            failure: None,
            check_diagnostics,
            semantic_db: self.semantic_db,
            skipped: self.skipped,
            obligations: self.obligations,
        }
    }

    /// 取走逐文件收集条目——每个发现文件一条（干净文件为空 Vec，
    /// check_project 契约；Lsp 由调用方过滤到目标文件）。成功路径与故障
    /// 路径共用本实现。
    ///
    /// 3.4.6：MultiFile 也在册（只装 W 码警告——错误走 `failure` 契约），
    /// 使 compile 与 check 的警告面同源同形；单文件形态（pipeline 通道）
    /// 仍恒空——那里的警告面是 `CompilationResult.warnings`。
    fn take_check_diagnostics(&mut self) -> Vec<(PathBuf, Vec<Diagnostic>)> {
        if self.uses_pipeline_channel() || matches!(self.program.kind, ProgramKind::Embedded) {
            return Vec::new();
        }
        // 字段级分借：program.units（元信息）与 units（阶段产物）互不重叠
        let units_meta = &self.program.units;
        self.units
            .iter_mut()
            .enumerate()
            .map(|(i, us)| {
                (
                    units_meta[i].path.clone(),
                    std::mem::take(&mut us.check_diagnostics),
                )
            })
            .collect()
    }
}

/// 阶段的数据依赖边（02 §1 拓扑序的依据；与 tests/stage.rs 的规范侧
/// 清单对账——两边独立罗列，防单方漂移）。
fn data_dependencies(stage: Stage) -> &'static [Stage] {
    match stage {
        Stage::Parsing => &[Stage::Discovery],
        Stage::Registry => &[Stage::Parsing],
        // 4.2.2 补边：消费 Discovery 的 used_by 边集（Lib 信号）
        Stage::RoleClassification => &[Stage::Discovery, Stage::Parsing],
        Stage::Typecheck => &[Stage::Parsing, Stage::Registry],
        // 4.2.2 补边：消费 Discovery 的 W1006 遮蔽事件
        Stage::DeadCodeAnalysis => &[Stage::Discovery, Stage::Parsing, Stage::RoleClassification],
        Stage::ProofExecution => &[Stage::Typecheck],
        Stage::GlobalSlotAlloc => &[Stage::Parsing],
        Stage::IrGeneration => &[Stage::Parsing, Stage::Registry, Stage::GlobalSlotAlloc],
        Stage::Linking => &[Stage::IrGeneration],
        // 3.4.8 ②（2026-10-10）：mono 消费 Linking 产物——多文件形态下
        // 跨单元泛型定义只在 merged IR 里齐备；单文件阶段表无 Linking，
        // 该边对它不生效（拓扑判定只在阶段表内找上游）
        Stage::Monomorphization => &[Stage::Linking],
        _ => &[],
    }
}
