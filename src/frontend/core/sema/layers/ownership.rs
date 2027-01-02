//! 所有权证明层（Layer 1）
//!
//! RFC-009a: 令牌生命期分析——基于霍尔证明管道。
//!
//! 品牌树追踪令牌派生关系。冲突判断依赖两条规则：
//! 同源 + 至少一方为写。前缀关系仅用于级联释放和错误信息。
//!
//! § 品牌树: 令牌派生关系与冲突检测
//! § 系统谓词清单: 5 种命题（borrow_conflict / use_after_move / use_after_drop / double_drop / mut_violation）
//! § 快速通道: 反向 BFS 活性分析
//! § 慢速通道: SMT 逻辑切断

use super::super::proof::context::ProofContext;
use super::super::proof::verdict::{ProofFailure, ProofResult, ProofResultExt};
use super::borrow_provenance::{
    adapt_external_binding_summary, resolve_field, resolved_fields, summarize_method_declaration,
    AccessPath, FunctionBorrowSummary,
};
use crate::frontend::core::types::const_data::{BinOp, ConstExpr, UnOp};
use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::trait_data::{TraitImplementation, TraitTable};
use crate::frontend::core::types::MonoType;
use crate::util::consumption::ConsumptionLedger;
use crate::util::plan_id::PlanId;
use crate::util::span::Span;
use std::collections::{HashMap, HashSet};

use crate::frontend::core::sema::proof::smt::ast::SMTResult;
use crate::frontend::core::sema::proof::smt::backend::{with_shared_solver, SolverConsumer};
use crate::frontend::core::sema::proof::smt::translate::{infer_var_sorts, translate_constraint};

// ── ReleasePlan ───────────────────────────────────────────

/// 本地表与定义模块导出面共享的 TraitImplementation 查询。
pub fn find_trait_implementation<'a>(
    local: &'a TraitTable,
    registry: &'a crate::frontend::module::registry::ModuleRegistry,
    trait_name: &str,
    ty: &MonoType,
) -> Option<&'a TraitImplementation> {
    let qualified = match ty {
        MonoType::TypeRef(name) => !name.module().is_empty(),
        MonoType::Struct(ty) => !ty.identity.module().is_empty(),
        MonoType::Enum(ty) => !ty.name.module().is_empty(),
        MonoType::Generic { name, .. } => !name.module().is_empty(),
        _ => false,
    };
    if qualified {
        registry
            .trait_implementation_for(trait_name, ty)
            .or_else(|| {
                local
                    .implementation_for(trait_name, ty)
                    .filter(|implementation| {
                        lifecycle_type_identity(ty).as_deref()
                            == Some(implementation.for_type_name.as_str())
                    })
            })
    } else {
        local
            .implementation_for(trait_name, ty)
            .or_else(|| registry.trait_implementation_for(trait_name, ty))
    }
}

/// RFC-011 §2.4：顺序为运行时布局。借用不拥有被借值，证明字段没有运行时槽位。
pub fn lifecycle_fields(ty: &MonoType) -> Vec<MonoType> {
    match ty {
        MonoType::Generic { name, args } if name.module().is_empty() && ty.is_tuple() => {
            args.clone()
        }
        MonoType::Struct(st) => st
            .instantiated_fields()
            .into_iter()
            .filter(|field| !field.is_witness())
            .map(|field| field.ty)
            .collect(),
        _ => Vec::new(),
    }
}

/// 类型在生命周期检查中的解析结果：用于 trait 查表的类型与实际字段表。
pub struct LifecycleTypeView {
    pub ty: MonoType,
    pub fields: Vec<MonoType>,
}

/// 显式实现接管整个值，否则仅在字段确实有资源操作时产生调用义务。
pub fn requires_lifecycle_call<F>(
    table: &TraitTable,
    registry: &crate::frontend::module::registry::ModuleRegistry,
    operation: &str,
    ty: &MonoType,
    resolve: &F,
) -> bool
where
    F: Fn(&MonoType) -> Option<LifecycleTypeView>,
{
    let mut pending = vec![ty.clone()];
    let mut visited = HashSet::new();
    while let Some(item) = pending.pop() {
        let view = resolve(&item).unwrap_or_else(|| LifecycleTypeView {
            ty: item.clone(),
            fields: lifecycle_fields(&item),
        });
        if !visited.insert(view.ty.clone()) {
            continue;
        }
        if let Some(implementation) =
            find_trait_implementation(table, registry, operation, &view.ty)
        {
            if !implementation.methods.is_empty() {
                return true;
            }
            continue;
        }
        pending.extend(view.fields);
    }
    false
}

/// 只展开类型表里已登记的身份：别名与具名 Struct 字段递归参与生命周期检查。
fn lifecycle_type_view(
    env: &crate::frontend::core::sema::environment::TypeEnvironment,
    ty: &MonoType,
) -> Option<LifecycleTypeView> {
    match ty {
        MonoType::TypeRef(name) => {
            let poly = env.types.get_by_identity(name)?;
            let resolved = poly.body.clone();
            let fields = lifecycle_fields(&resolved);
            Some(LifecycleTypeView {
                ty: resolved,
                fields,
            })
        }
        MonoType::Generic { name, args } if !ty.is_tuple() => {
            let poly = env.types.get_by_identity(name)?;
            let resolved = match &poly.body {
                MonoType::Struct(structure) => MonoType::Struct(
                    crate::frontend::core::types::mono::instantiate_struct(structure, args),
                ),
                other => other.clone(),
            };
            let fields = lifecycle_fields(&resolved);
            Some(LifecycleTypeView {
                ty: resolved,
                fields,
            })
        }
        _ => None,
    }
}

fn lifecycle_contract_error(
    trait_name: &str,
    type_name: &str,
    reason: &str,
    span: Span,
) -> ProofResult {
    Err(ProofFailure::Unproven {
        reason: super::super::proof::verdict::UnprovenReason::BeyondKernel(format!(
            "{trait_name}({type_name}) {reason}"
        )),
        proof_calls: Vec::new(),
        budget: super::super::proof::verdict::BudgetReport {
            steps_used: 0,
            steps_limit: 0,
        },
        subject: None,
        span: Some(span),
    })
}

/// 导出面只携带已证明实现；缺证明、目标或签名都必须走既有 Unproven 入口。
fn validate_lifecycle_contracts(
    module: &Module,
    env: &crate::frontend::core::sema::environment::TypeEnvironment,
) -> Vec<ProofResult> {
    let mut results = Vec::new();
    for trait_name in ["Dup", "Drop"] {
        let Some(entries) = env.interface_impl_registry.get(trait_name) else {
            continue;
        };
        for entry in entries {
            let ty = lifecycle_self_type(&entry.args, &entry.impl_type);
            let Some(ty) = ty else {
                results.push(lifecycle_contract_error(
                    trait_name,
                    &entry.impl_type,
                    "缺少 Self 类型身份",
                    module.span,
                ));
                continue;
            };
            let expected_identity = lifecycle_type_identity(ty);
            let implementation =
                find_trait_implementation(&env.trait_table, &env.module_registry, trait_name, ty);
            let Some(implementation) = implementation else {
                results.push(lifecycle_contract_error(
                    trait_name,
                    &entry.impl_type,
                    "缺少实现证明",
                    module.span,
                ));
                continue;
            };
            let method_name = if trait_name == "Dup" { "dup" } else { "drop" };
            let Some(method) = implementation.methods.get(method_name) else {
                results.push(lifecycle_contract_error(
                    trait_name,
                    &entry.impl_type,
                    "缺少方法目标与签名",
                    module.span,
                ));
                continue;
            };
            let valid_signature = match &method.signature {
                MonoType::Fn {
                    params,
                    return_type,
                } if params.len() == 1 => {
                    if trait_name == "Dup" {
                        matches!(
                            &params[0],
                            MonoType::Ref { inner, mutable: false }
                                if inner.as_ref() == return_type.as_ref()
                                    && lifecycle_type_identity(inner) == expected_identity
                        )
                    } else {
                        !matches!(params[0], MonoType::Ref { .. })
                            && lifecycle_type_identity(&params[0]) == expected_identity
                            && matches!(**return_type, MonoType::Void)
                    }
                }
                _ => false,
            };
            if !method.proves_lifecycle(trait_name) || !valid_signature {
                results.push(lifecycle_contract_error(
                    trait_name,
                    &entry.impl_type,
                    "缺少匹配的调用目标、签名或效果、失败与终止性证据",
                    module.span,
                ));
            }
        }
    }
    results
}

fn lifecycle_type_identity(ty: &MonoType) -> Option<String> {
    match ty {
        MonoType::TypeRef(name) => Some(name.project()),
        MonoType::Struct(ty) => Some(ty.identity.project()),
        MonoType::Enum(ty) => Some(ty.name.project()),
        MonoType::Generic { name, .. } => Some(name.project()),
        MonoType::Ref { inner, .. } => lifecycle_type_identity(inner),
        _ => None,
    }
}

/// 生命周期查询只消费已登记的类型身份；导入值携带的裸写名经
/// TypeEnvironment 的唯一写名解析点恢复，不按同名模块猜测。
fn resolve_lifecycle_type(
    env: &crate::frontend::core::sema::environment::TypeEnvironment,
    ty: &MonoType,
) -> MonoType {
    let resolve_name = |name: &str| {
        env.type_identity(name)
            .or_else(|| env.resolve_written(name))
    };
    match ty {
        MonoType::TypeRef(name) if name.module().is_empty() => resolve_name(name.bare())
            .map(MonoType::TypeRef)
            .unwrap_or_else(|| ty.clone()),
        MonoType::Struct(structure) if structure.identity.module().is_empty() => {
            let mut resolved = structure.clone();
            if let Some(identity) = resolve_name(structure.identity.bare()) {
                resolved.identity = identity;
            }
            MonoType::Struct(resolved)
        }
        MonoType::Enum(enumeration) if enumeration.name.module().is_empty() => {
            let mut resolved = enumeration.clone();
            if let Some(identity) = resolve_name(enumeration.name.bare()) {
                resolved.name = identity;
            }
            MonoType::Enum(resolved)
        }
        MonoType::Generic { name, args } if name.module().is_empty() => MonoType::Generic {
            name: resolve_name(name.bare()).unwrap_or_else(|| name.clone()),
            args: args.clone(),
        },
        _ => ty.clone(),
    }
}

fn lifecycle_self_type<'a>(
    args: &'a [MonoType],
    impl_type: &str,
) -> Option<&'a MonoType> {
    args.iter().find(|arg| {
        let bare = match arg {
            MonoType::TypeRef(name) => Some(name.bare()),
            MonoType::Struct(ty) => Some(ty.identity.bare()),
            MonoType::Enum(ty) => Some(ty.name.bare()),
            MonoType::Generic { name, .. } => Some(name.bare()),
            _ => None,
        };
        bare == Some(impl_type)
    })
}

/// 局部释放计划（PlanId 键控；#614）
///
/// key = **释放边界所在语句的 [`PlanId`]**——解析期分配、随 AST 节点走的
/// 结构身份，不再是「最后使用位置的 Span」这种跨层各自持有的位置量：
/// 产出侧（本模块）与消费侧（IR 生成）读的是同一个节点上的同一个值。
/// value = 在该语句边界需要 Drop 的变量名列表（LIFO 顺序，子先父后）。
///
/// **一个局部槽只有一条释放事实**：释放边界 = 变量声明作用域的出口
/// （RFC-009 §RAII「作用域结束自动释放」）。for 迭代变量逐迭代销毁
/// （SPEC syntax §3.9.1），边界记在循环体最后一条语句上；空循环体退回
/// For 语句自身的边界。
///
/// 借用令牌的**消费者节点不是释放边界**：令牌是借用，最后消费者之后变量
/// 本身通常仍活着；按它发 Drop 会让「每传一次 `&T` 实参」都成一个释放点。
/// 修前语料实测：同一槽被发 ≥2 条 `Drop(Local)` 的槽 199 个（最多 15 条）、
/// 释放后同槽读 215 处（复现命令见 `middle/ir/tests/local_release.rs` 模块头）。
/// 令牌活性只服务借用冲突判定（E2018/E2014），不参与所有权释放。
///
/// 消费侧在语句边界经 [`ReleasePlan::consume`] 取条目——取即记账；结算侧读
/// [`ReleasePlan::unconsumed`]，非空即响亮（义务账本 W1090，消费判据）。
#[derive(Debug, Clone)]
pub struct TypedDrop {
    pub var: String,
    pub ty: MonoType,
    pub scope_depth: usize,
    pub conditional: bool,
}

#[derive(Debug, Clone)]
struct DropCandidates {
    node: usize,
    op_index: usize,
    drops: Vec<TypedDrop>,
}

#[derive(Debug, Clone, Default)]
pub struct ReleasePlan {
    /// 产出：语句身份 → 该边界释放的变量名（LIFO 顺序）
    pub drops: HashMap<PlanId, Vec<String>>,
    /// 需要真实 Dup 调用的源变量 occurrence：源 span → 已收敛类型。
    pub dups: HashMap<Span, MonoType>,
    /// 有已证明 Drop 契约的局部释放；其余条目继续走通用 Drop。
    pub typed_drops: HashMap<PlanId, Vec<TypedDrop>>,
    /// `?` 提前返回点 → 在该 CFG 节点仍为 Alive 的契约持有者。
    pub early_drops: HashMap<Span, Vec<TypedDrop>>,
    pub return_drops: HashMap<PlanId, Vec<TypedDrop>>,
    pub overwrite_drops: HashMap<PlanId, Vec<TypedDrop>>,
    pub moves: HashMap<Span, TypedDrop>,
    /// Move Consume 实参 Load 的 occurrence；其调用后临时值拥有真实 Drop。
    pub consume_value_moves: HashSet<Span>,
    /// 调用实参所有权转移：Call span → 其所有权随返回值转交的形参位。
    pub returned_param_args: HashMap<Span, HashSet<usize>>,
    /// 借用返回的根记录实参：实参位置 → 应当物化的非拥有引用类型。
    pub addressed_args: HashMap<Span, MonoType>,
    /// 消费台账（与计划同体；4.5.2 的重载决议表共用同一实现）
    consumption: ConsumptionLedger<PlanId>,
    dup_consumption: ConsumptionLedger<Span>,
    early_drop_consumption: ConsumptionLedger<Span>,
    return_drop_consumption: ConsumptionLedger<PlanId>,
    overwrite_consumption: ConsumptionLedger<PlanId>,
    move_consumption: ConsumptionLedger<Span>,
}

impl ReleasePlan {
    /// **唯一的消费入口**：取某条语句边界的释放条目，命中即记账。
    ///
    /// 记账与读取是同一次调用——消费台账不可能与真实消费漂移。这是
    /// 「产出 ⊆ 消费」可结算的前提（登记-消费型机制的消费侧直证）。
    pub fn consume(
        &self,
        statement: PlanId,
    ) -> Option<&[String]> {
        if self.consumption.contains(statement) {
            return None;
        }
        let vars = self.drops.get(&statement)?;
        self.consumption.mark(statement);
        Some(vars.as_slice())
    }

    /// 读取一个精确源位置上的 Dup 事实；只有发射成功后才标记消费。
    pub fn dup_type(
        &self,
        source: Span,
    ) -> Option<&MonoType> {
        self.dups.get(&source)
    }

    pub fn typed_drops_at(
        &self,
        statement: PlanId,
    ) -> Option<&[TypedDrop]> {
        self.typed_drops.get(&statement).map(Vec::as_slice)
    }

    pub fn typed_drop(
        &self,
        statement: PlanId,
        var: &str,
    ) -> Option<&TypedDrop> {
        self.typed_drops_at(statement)?
            .iter()
            .find(|drop| drop.var == var)
    }

    pub fn mark_dup_consumed(
        &self,
        source: Span,
    ) -> bool {
        self.dup_consumption.mark_new(source)
    }

    pub fn consume_early_drops(
        &self,
        span: Span,
    ) -> Result<Option<&[TypedDrop]>, Span> {
        let Some(drops) = self.early_drops.get(&span) else {
            return Ok(None);
        };
        if !self.early_drop_consumption.mark_new(span) {
            return Err(span);
        }
        Ok(Some(drops))
    }

    pub fn first_unconsumed_early_drop(&self) -> Option<Span> {
        self.early_drops
            .keys()
            .copied()
            .filter(|span| !self.early_drop_consumption.contains(*span))
            .min_by_key(|span| (span.start.offset, span.end.offset))
    }

    pub fn consume_return_drops(
        &self,
        point: PlanId,
    ) -> Result<Option<&[TypedDrop]>, PlanId> {
        let Some(drops) = self.return_drops.get(&point) else {
            return Ok(None);
        };
        if !self.return_drop_consumption.mark_new(point) {
            return Err(point);
        }
        Ok(Some(drops))
    }

    pub fn consume_overwrite_drops(
        &self,
        point: PlanId,
    ) -> Result<Option<&[TypedDrop]>, PlanId> {
        let Some(drops) = self.overwrite_drops.get(&point) else {
            return Ok(None);
        };
        if !self.overwrite_consumption.mark_new(point) {
            return Err(point);
        }
        Ok(Some(drops))
    }

    pub fn move_type(
        &self,
        point: Span,
    ) -> Option<&TypedDrop> {
        self.moves.get(&point)
    }

    pub fn mark_move_consumed(
        &self,
        point: Span,
    ) -> bool {
        self.move_consumption.mark_new(point)
    }

    pub fn first_unconsumed_return(&self) -> Option<PlanId> {
        self.return_drops
            .keys()
            .copied()
            .filter(|point| !self.return_drop_consumption.contains(*point))
            .min()
    }

    pub fn first_unconsumed_overwrite(&self) -> Option<PlanId> {
        self.overwrite_drops
            .keys()
            .copied()
            .filter(|point| !self.overwrite_consumption.contains(*point))
            .min()
    }

    pub fn first_unconsumed_move(&self) -> Option<Span> {
        self.moves
            .keys()
            .copied()
            .filter(|point| !self.move_consumption.contains(*point))
            .min_by_key(|span| (span.start.offset, span.end.offset))
    }

    /// lowering 成功前的本地结算：任何计划点未变成普通 Call 都带其位置返回。
    pub fn first_unconsumed_dup(&self) -> Option<Span> {
        self.dups
            .keys()
            .copied()
            .filter(|span| !self.dup_consumption.contains(*span))
            .min_by_key(|span| (span.start.offset, span.end.offset))
    }

    /// 未被消费的产出键（**结算判据：必须为空**；消费判据）。
    ///
    /// 升序返回——诊断与跨运行比对稳定。
    pub fn unconsumed(&self) -> Vec<PlanId> {
        let mut ids: Vec<PlanId> = self
            .drops
            .keys()
            .copied()
            .filter(|id| !self.consumption.contains(*id))
            .collect();
        ids.sort_unstable();
        ids
    }

    /// 消费台账（**标记与结算的唯一入口**：`mark_completed` 标记、
    /// `is_completed` 读取「消费者真的跑过」判据——失败 / 未运行时不标，
    /// 此时未消费键不判，见 [`ConsumptionLedger`] 文档）。
    ///
    /// #460：此前 `mark_consumption_completed` / `consumption_completed` 两个
    /// 转发在本类型与 `OverloadResolutions` 各抄一份（禁令三 A），现收敛到
    /// [`ConsumptionLedger`] 单一入口。
    pub fn consumption(&self) -> &ConsumptionLedger<PlanId> {
        &self.consumption
    }
}

/// 参数的所有权语义（从函数签名推导）
#[derive(Clone, Copy)]
#[allow(dead_code)]
enum ParamOwnership {
    /// T → 所有权转移
    Move,
    /// &T → 创建 ReadToken
    ReadBorrow,
    /// &mut T → 创建 WriteToken + 待定冲突检查
    WriteBorrow,
}

// ── BrandId ───────────────────────────────────────────────

/// 编译期唯一的令牌品牌标识。
///
/// `#0`、`#1` 为独立根令牌。`#0.x` 从 `#0` 派生（字段访问）。
/// 前缀比较用于级联释放和错误信息，不用于冲突判断。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BrandId(String);

impl BrandId {
    pub fn root(n: u64) -> Self {
        Self(format!("#{}", n))
    }

    pub fn derive_field(
        &self,
        field: &str,
    ) -> Self {
        Self(format!("{}.{}", self.0, field))
    }

    /// `self` 是否是 `other` 的前缀（`other` 从 `self` 派生）。
    pub fn is_prefix_of(
        &self,
        other: &BrandId,
    ) -> bool {
        other.0.starts_with(&self.0)
            && (other.0.len() == self.0.len() || other.0.as_bytes()[self.0.len()] == b'.')
    }

    /// 返回数字根 ID（`#0.x` → `#0`）。
    pub fn root_id(&self) -> &str {
        self.0.split('.').next().unwrap_or(&self.0)
    }
}

impl std::fmt::Display for BrandId {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

// ── TokenKind ─────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    ReadToken,
    WriteToken,
}

impl TokenKind {
    pub fn is_read(self) -> bool {
        matches!(self, Self::ReadToken)
    }
    pub fn is_write(self) -> bool {
        matches!(self, Self::WriteToken)
    }
}

// ── BrandNode ─────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct BrandNode {
    pub id: BrandId,
    pub kind: TokenKind,
    /// 同一借用结果的候选所有者与字段路径。普通借用只有一个来源。
    origins: Vec<(String, AccessPath)>,
    pub parent: Option<BrandId>,
    pub children: HashSet<BrandId>,
    /// 消费该令牌的 CFG 节点索引。
    pub consumers: HashSet<usize>,
    /// ReadToken 冻结期间的活跃副本数。
    pub ref_count: usize,
    /// 活性区间 [created_at, last_use] 的 created_at 端点（RFC-009a）：
    /// 令牌出生的 CFG 节点。fast_path_check 反向 BFS 以此为屏障——出生之前
    /// 令牌不存在，活性不得向更早蔓延（#290 F1：此前缺失，读令牌活性向过去
    /// 无限延伸 → 后文取读令牌误伤前文已释放的 &mut，E2018 回溯误报）。
    pub birth_node: usize,
    /// #315：瞬态令牌——调用实参/方法接收者自动借用产生（§12.4"令牌随调用
    /// 结束释放"）。瞬态令牌的消费者集只含其调用节点，不被后文同名变量的
    /// 使用延长（add_consumer_for_var / 写类竞争声明均跳过）——否则后置读
    /// 会把它区间拉长穿越中间的写点，伪造 E2018（§12.4 链 q.sum→q.shift→q.sum）。
    /// var 绑定借用（v = &p）为 false，活到作用域结束（D5 裁决）。
    pub transient: bool,
    /// 函数调用返回的持久借用，只由结果别名消费。
    returned_borrow: bool,
    /// 当前运行期切片只物化具名的根记录借用。
    addressed_record: bool,
}

impl BrandNode {
    fn new(
        id: BrandId,
        kind: TokenKind,
        source_var: String,
        birth_node: usize,
        transient: bool,
    ) -> Self {
        Self {
            id,
            kind,
            origins: vec![(source_var, AccessPath::root())],
            parent: None,
            children: HashSet::new(),
            consumers: HashSet::new(),
            ref_count: 1,
            birth_node,
            transient,
            returned_borrow: false,
            addressed_record: false,
        }
    }

    fn has_owner(
        &self,
        owner: &str,
    ) -> bool {
        self.origins.iter().any(|(var, _)| var == owner)
    }

    fn overlaps(
        &self,
        owner: &str,
        path: &AccessPath,
    ) -> bool {
        self.origins
            .iter()
            .any(|(var, candidate)| var == owner && candidate.overlaps(path))
    }
}

// ── BrandTree ─────────────────────────────────────────────

#[derive(Debug, Default)]
pub struct BrandTree {
    nodes: HashMap<BrandId, BrandNode>,
    /// 合流值被使用后，才在每个来源的出口登记消费；输入边只展开一次。
    pending_inputs: HashMap<BrandId, Vec<(BrandId, usize)>>,
    next_id: u64,
}

impl BrandTree {
    pub fn new() -> Self {
        Self::default()
    }

    // ── 创建 ──────────────────────────────────────────

    pub fn create_read_token(
        &mut self,
        source: String,
        birth_node: usize,
        transient: bool,
    ) -> BrandId {
        let id = BrandId::root(self.next_id);
        self.next_id += 1;
        self.nodes.insert(
            id.clone(),
            BrandNode::new(
                id.clone(),
                TokenKind::ReadToken,
                source,
                birth_node,
                transient,
            ),
        );
        id
    }

    pub fn create_write_token(
        &mut self,
        source: String,
        birth_node: usize,
        transient: bool,
    ) -> BrandId {
        let id = BrandId::root(self.next_id);
        self.next_id += 1;
        self.nodes.insert(
            id.clone(),
            BrandNode::new(
                id.clone(),
                TokenKind::WriteToken,
                source,
                birth_node,
                transient,
            ),
        );
        id
    }

    fn set_path(
        &mut self,
        id: &BrandId,
        path: AccessPath,
    ) {
        if let Some(token) = self.nodes.get_mut(id) {
            if let [(_, current)] = token.origins.as_mut_slice() {
                *current = path;
            }
        }
    }

    fn create_returned_token(
        &mut self,
        origins: Vec<(String, AccessPath)>,
        birth_node: usize,
        kind: TokenKind,
        addressed_record: bool,
    ) -> BrandId {
        let id = BrandId::root(self.next_id);
        self.next_id += 1;
        let node = BrandNode {
            origins,
            returned_borrow: true,
            addressed_record,
            ..BrandNode::new(id.clone(), kind, String::new(), birth_node, false)
        };
        self.nodes.insert(id.clone(), node);
        id
    }

    // ── 派生 ──────────────────────────────────────────

    /// 从父令牌派生字段访问令牌。返回子令牌 ID。
    pub fn derive_field(
        &mut self,
        parent_id: &BrandId,
        field: &str,
        birth_node: usize,
    ) -> Option<BrandId> {
        let parent = self.nodes.get(parent_id)?;
        let child_id = parent_id.derive_field(field);
        // 没有类型信息的调用者沿用父令牌覆盖范围，不能用字段文本猜索引。
        let child = BrandNode {
            origins: parent.origins.clone(),
            parent: Some(parent_id.clone()),
            returned_borrow: parent.returned_borrow,
            addressed_record: parent.addressed_record,
            ..BrandNode::new(
                child_id.clone(),
                parent.kind,
                String::new(),
                birth_node,
                parent.transient,
            )
        };

        self.nodes.insert(child_id.clone(), child);
        self.nodes
            .get_mut(parent_id)
            .unwrap()
            .children
            .insert(child_id.clone());

        Some(child_id)
    }

    // ── 消费者 ────────────────────────────────────────

    pub fn add_consumer(
        &mut self,
        id: &BrandId,
        node_idx: usize,
    ) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.consumers.insert(node_idx);
            if let Some(inputs) = self.pending_inputs.remove(id) {
                for (input, exit) in inputs {
                    self.add_consumer(&input, exit);
                }
            }
        }
    }

    /// #315：切换令牌的瞬态标记。`v = &p` 绑定到引用变量时由瞬态（借用表达式
    /// 默认）转为 var 绑定（活到作用域结束，D5 裁决）。
    pub fn set_transient(
        &mut self,
        id: &BrandId,
        transient: bool,
    ) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.transient = transient;
        }
    }

    pub fn consumers(
        &self,
        id: &BrandId,
    ) -> HashSet<usize> {
        self.nodes
            .get(id)
            .map(|n| n.consumers.clone())
            .unwrap_or_default()
    }

    // ── 引用计数 ──────────────────────────────────────

    pub fn inc_ref(
        &mut self,
        id: &BrandId,
    ) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.ref_count += 1;
        }
    }

    pub fn dec_ref(
        &mut self,
        id: &BrandId,
    ) {
        if let Some(node) = self.nodes.get_mut(id) {
            if node.ref_count > 0 {
                node.ref_count -= 1;
            }
        }
    }

    // ── 查询 ──────────────────────────────────────────

    pub fn get(
        &self,
        id: &BrandId,
    ) -> Option<&BrandNode> {
        self.nodes.get(id)
    }

    pub fn root_tokens(&self) -> Vec<&BrandId> {
        self.nodes
            .values()
            .filter(|n| n.parent.is_none())
            .map(|n| &n.id)
            .collect()
    }

    // ── 冲突判断 ──────────────────────────────────────

    /// 判断两个令牌是否冲突。
    ///
    /// 两条规则（RFC-009a 修正）：
    /// 1. 至少一对候选来源及其路径重叠
    /// 2. 至少一方为 WriteToken
    pub fn conflicts(
        &self,
        a: &BrandId,
        b: &BrandId,
    ) -> bool {
        let node_a = match self.nodes.get(a) {
            Some(n) => n,
            None => return false,
        };
        let node_b = match self.nodes.get(b) {
            Some(n) => n,
            None => return false,
        };

        (node_a.kind.is_write() || node_b.kind.is_write())
            && node_a
                .origins
                .iter()
                .any(|(owner, path)| node_b.overlaps(owner, path))
    }

    /// 获取所有与给定令牌冲突的活跃令牌。
    pub fn conflicting_with(
        &self,
        id: &BrandId,
    ) -> Vec<&BrandId> {
        self.nodes
            .keys()
            .filter(|other| *other != id && self.conflicts(id, other))
            .collect()
    }

    fn returned_borrow_conflicts(
        &self,
        owner: &str,
        path: &AccessPath,
        access: TokenKind,
    ) -> Vec<&BrandId> {
        self.nodes
            .iter()
            .filter(|(_, node)| {
                node.returned_borrow
                    && node.overlaps(owner, path)
                    && (access.is_write() || node.kind.is_write())
            })
            .map(|(id, _)| id)
            .collect()
    }

    /// 移除令牌及其所有派生子令牌（级联删除）。
    pub fn remove(
        &mut self,
        id: &BrandId,
    ) {
        if let Some(node) = self.nodes.remove(id) {
            self.pending_inputs.remove(id);
            for child in node.children.clone() {
                self.remove(&child);
            }
            if let Some(parent_id) = &node.parent {
                if let Some(parent) = self.nodes.get_mut(parent_id) {
                    parent.children.remove(id);
                }
            }
        }
    }
}

// ── 控制流图（CFG）—— RFC-009a §快速通道 ──────────────

/// CFG 边类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// 普通前向边
    Normal,
    /// break 边（结构切断——反向 BFS 不穿越）
    Break,
    /// 回边（循环——需要路径条件或 SMT 逻辑切断）
    BackEdge,
}

/// 控制流图中的节点
#[derive(Debug, Clone)]
pub struct CfgNode {
    pub id: usize,
    /// 后继节点及边类型
    pub successors: Vec<(usize, EdgeKind)>,
    /// 前驱节点（用于反向 BFS）
    pub predecessors: Vec<usize>,
    /// 返回后仍有词法作用域结算义务，但该节点不能到达后续借用消费者。
    returns: bool,
    /// 该节点的路径条件（if guard / while cond / match pattern）。
    /// #312：存真实 ConstExpr（SMT 可消费）——此前存 AST Debug 文本，
    /// 只能人读不能进 Z3，回边切断查询被迫用占位符恒切断。
    pub path_condition: Option<ConstExpr>,
    /// 本节点的变量操作序列（#264：walk 阶段记录，数据流分析阶段消费）
    pub ops: Vec<VarOp>,
}

/// 变量操作（#264 数据流分析的最小指令集）
///
/// walk 阶段把变量状态的变更/读取记录到 CFG 节点，walk 结束后
/// `analyze_var_flow` 在 CFG 上做前向数据流（汇合 meet + 循环不动点），
/// 对每个 Read 判定 Move/Drop 违例。
#[derive(Debug, Clone)]
pub enum VarOp {
    /// 声明/重绑定 → Alive（覆盖旧状态，Python 风格重声明）
    Declare { var: String, scope_depth: usize },
    /// move 转移 → Moved
    Move { var: String, scope_depth: usize },
    /// 读取检查点（分析时判定 E2014/E2018）
    Read {
        var: String,
        span: Span,
        scope_depth: usize,
    },
    /// 作用域退出：Alive → Dropped（#264：Dropped 语义 = 作用域外不可见）。
    ///
    /// `plan_id` = 释放边界所在语句的身份（PlanId 键控）：数据流分析据此把
    /// 「哪条语句负责释放」带进释放计划，取代原先的位置量。
    Drop {
        var: String,
        plan_id: PlanId,
        scope_depth: usize,
    },
}

/// 变量状态格：Dropped(2) > Moved(1) > Alive(0)，汇合取 max（保守）
/// 保守序：越不可用越保守；单方存在的变量保留原值（分支内新变量已被 Drop）
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VarState {
    Alive,
    Moved,
    Dropped,
}

/// 函数体的控制流图
///
/// 线性代码：节点 0→1→2→...→N
/// if/else：split 到各分支，分支末尾汇合
/// loop：回边从循环尾回到循环头
#[derive(Debug, Default)]
pub struct ControlFlowGraph {
    pub nodes: Vec<CfgNode>,
    /// 入口节点索引
    pub entry: usize,
    /// 出口节点索引
    pub exit: usize,
}

impl ControlFlowGraph {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            entry: 0,
            exit: 0,
        }
    }

    /// 添加节点，返回节点索引
    pub fn add_node(
        &mut self,
        path_condition: Option<ConstExpr>,
    ) -> usize {
        let id = self.nodes.len();
        self.nodes.push(CfgNode {
            id,
            successors: Vec::new(),
            predecessors: Vec::new(),
            returns: false,
            path_condition,
            ops: Vec::new(),
        });
        id
    }

    /// 添加边 from → to
    pub fn add_edge(
        &mut self,
        from: usize,
        to: usize,
        kind: EdgeKind,
    ) {
        self.nodes[from].successors.push((to, kind));
        if kind != EdgeKind::Break {
            // break 边不作为反向 BFS 的前驱（结构切断）
            self.nodes[to].predecessors.push(from);
        }
    }
}

// ── 快速通道：反向 BFS（RFC-009a §快速通道） ─────────────

/// 快速通道结果
#[derive(Debug)]
pub enum FastPathResult {
    Safe,
    Unsafe { live_tokens: Vec<BrandId> },
}

/// 反向 BFS 活性分析（覆盖 95%+ 场景）。
///
/// 算法（RFC-009a §反向 BFS 活性分析）：
/// 1. 收集所有与 write_token 冲突的令牌
/// 2. 从每个冲突令牌的消费者出发，反向 BFS
/// 3. break 边切断（不穿越——add_edge 时已排除出 predecessors）
/// 4. 回边 → SMT 逻辑切断
/// 5. write_node ∈ unsafe → Unsafe
pub fn fast_path_check(
    tree: &BrandTree,
    cfg: &ControlFlowGraph,
    write_token: &BrandId,
    write_node: usize,
) -> FastPathResult {
    fast_path_check_impl(tree, cfg, write_token, write_node, true)
}

fn fast_path_check_impl(
    tree: &BrandTree,
    cfg: &ControlFlowGraph,
    write_token: &BrandId,
    write_node: usize,
    allow_smt: bool,
) -> FastPathResult {
    let conflicting = tree.conflicting_with(write_token);
    fast_path_check_for_conflicts(tree, cfg, conflicting, write_node, allow_smt)
}

fn fast_path_check_for_conflicts(
    tree: &BrandTree,
    cfg: &ControlFlowGraph,
    conflicting: Vec<&BrandId>,
    write_node: usize,
    allow_smt: bool,
) -> FastPathResult {
    if conflicting.is_empty() {
        return FastPathResult::Safe;
    }

    let mut unsafe_nodes: HashSet<usize> = HashSet::new();

    // #290 F1：逐冲突令牌独立反向 BFS。活性区间 [created_at, last_use] 的
    // created_at 端点 = birth_node 屏障——标记出生节点但不再向其前驱蔓延
    //（出生之前令牌不存在）。此前无屏障，读令牌活性向过去无限延伸：
    // 后文取读令牌会误伤前文已释放的 &mut（回溯误报 E2018）。
    // 早期退出用局部 visited——跨令牌共享会因另一令牌先标记过某节点而
    // 截断本令牌的蔓延，可能漏掉写点的真实冲突（假阴性）。
    for conflict_id in &conflicting {
        let token = tree.get(conflict_id);
        let birth = token.map_or(usize::MAX, |node| node.birth_node);
        // RFC-027：返回借用只接受结构切断，裸求解结果并不证明守卫直到回边仍成立。
        let returned = token.is_some_and(|node| node.returned_borrow);
        let legacy_cut = allow_smt && !returned;
        let mut visited: HashSet<usize> = HashSet::new();
        let mut queue: Vec<usize> = tree
            .consumers(conflict_id)
            .into_iter()
            .filter(|c| *c < cfg.nodes.len())
            .collect();

        while let Some(cur) = queue.pop() {
            if visited.contains(&cur) {
                continue;
            }
            visited.insert(cur);
            if cur >= cfg.nodes.len() {
                continue;
            }

            // 出生屏障：该节点之后（更早方向）令牌尚未出生
            if cur == birth {
                continue;
            }

            for &pred in &cfg.nodes[cur].predecessors {
                // 结构切断：break 边不会出现在 predecessors 中（add_edge 已过滤）
                if returned && cfg.nodes[pred].returns {
                    continue;
                }
                let is_back_edge = cfg.nodes[pred]
                    .successors
                    .iter()
                    .any(|(succ, kind)| *succ == cur && *kind == EdgeKind::BackEdge);

                if is_back_edge && legacy_cut {
                    // #312：路径条件取**写节点自身**条件（RFC-009a §反向 BFS：
                    // 判定目标是写节点的路径条件），与循环头条件做蕴含判定。
                    // 任一缺失（无守卫的循环体 / for 循环 / loop）或 SMT 无法证明
                    // 蕴含 → 回边穿越 → 保守拒绝（SMT 是精度层，不是 soundness 依赖）
                    let write_cond = cfg.nodes[write_node].path_condition.as_ref();
                    let loop_cond = cfg.nodes[cur].path_condition.as_ref();
                    if let (Some(pc), Some(lc)) = (write_cond, loop_cond) {
                        if smt_cut(pc, lc) {
                            continue; // 逻辑切断
                        }
                    }
                }

                if !visited.contains(&pred) {
                    queue.push(pred);
                }
            }
        }
        unsafe_nodes.extend(visited);
    }

    if unsafe_nodes.contains(&write_node) {
        let live_tokens: Vec<BrandId> = conflicting
            .into_iter()
            .filter(|id| tree.consumers(id).iter().any(|c| unsafe_nodes.contains(c)))
            .cloned()
            .collect();
        FastPathResult::Unsafe { live_tokens }
    } else {
        FastPathResult::Safe
    }
}

fn fast_path_check_owner_invalidation(
    tree: &BrandTree,
    cfg: &ControlFlowGraph,
    owner: &str,
    path: &AccessPath,
    access: TokenKind,
    write_node: usize,
    allow_smt: bool,
) -> FastPathResult {
    let conflicting = tree.returned_borrow_conflicts(owner, path, access);
    fast_path_check_for_conflicts(tree, cfg, conflicting, write_node, allow_smt)
}

// ── 慢速通道：SMT 逻辑切断（RFC-009a §慢速通道） ─────────

/// SMT 逻辑切断：判定 `write_path_cond ⇒ !loop_cond`
///
/// 仅在回边 + 双侧路径条件（写节点自身条件 + 循环头条件）齐备时调用。
/// RFC-009a §证明策略：SMT 是精度层而非 soundness 依赖——
/// 蕴含无法证明（Sat/Unknown/Z3 不可用）一律返回 false = 回边穿越 = 保守拒绝。
///
/// 构造：目标 `!(path ∧ loop)`，Unsat = 蕴含成立 → 切断。
/// #312：此前用 `NamedVar("path_cond")` 占位符并假设其为真 → 恒 Unsat →
/// 恒切断 → 回边永不穿越 → 循环内借用写静默放行。现用真实 ConstExpr
/// 条件构造查询，assumptions 为空。
pub(crate) fn smt_cut(
    path_cond: &ConstExpr,
    loop_cond: &ConstExpr,
) -> bool {
    {
        let conj = ConstExpr::BinOp {
            op: BinOp::And,
            left: Box::new(path_cond.clone()),
            right: Box::new(loop_cond.clone()),
        };
        // 目标：!(path ∧ loop)。Unsat = 在空假设下该蕴含恒成立 → 切断；
        // Sat = 存在「写路径与循环重入共存」的模型 → 不切断。
        let constraint = ConstExpr::UnOp {
            op: UnOp::Not,
            expr: Box::new(conj.clone()),
        };

        // 排序推断复用 `proof/smt/translate.rs` 的唯一单源（Phase 3 Slice 3.4），
        // 避免所有权层另写一套与翻译器存在细微偏差的排序规则。
        let var_sorts = infer_var_sorts(&conj, &HashMap::new());

        // 不可翻译（F10）：判不了就不切断（保守方向 = 回边穿越），不送空表给求解器
        let Some(commands) = translate_constraint(&constraint, &[], &var_sorts) else {
            return false;
        };

        // 共享口（求解器单例）：此前每次回边判定新建 Z3 实例，缓存计数与
        // CACHE_CAP 空转；改走进程级共享单例后，同形回边的查询可命中缓存。
        with_shared_solver(SolverConsumer::Ownership, |solver| {
            let Some(solver) = solver else {
                return false; // 求解器不可用 → 保守不切断（回边穿越）
            };
            matches!(solver.solve(&commands, 100), SMTResult::Unsat)
        })
    }
}

// ── 系统谓词生成器（RFC-009a §系统谓词清单） ────────────

/// 借用冲突谓词：`forall t ∈ conflicting(v): dead_at(t, node)`
pub fn emit_borrow_predicate(
    tree: &BrandTree,
    cfg: &ControlFlowGraph,
    token: &BrandId,
    node_idx: usize,
    span: Span,
) -> ProofResult {
    emit_borrow_predicate_with_smt(tree, cfg, token, node_idx, span, true)
}

fn emit_borrow_predicate_with_smt(
    tree: &BrandTree,
    cfg: &ControlFlowGraph,
    token: &BrandId,
    node_idx: usize,
    span: Span,
    allow_smt: bool,
) -> ProofResult {
    match fast_path_check_impl(tree, cfg, token, node_idx, allow_smt) {
        FastPathResult::Safe => Ok(()),
        FastPathResult::Unsafe { live_tokens } => Err(ProofFailure::Disproved(
            super::super::proof::verdict::DisproofModel {
                kind: super::super::proof::verdict::DisproofKind::BorrowConflict,
                assignments: vec![
                    ("token".into(), format!("{}", token)),
                    (
                        "live_tokens".into(),
                        live_tokens
                            .iter()
                            .map(|t| format!("{}", t))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                ],
                constraint: format!("{} 的冲突令牌仍存活", token),
                span: Some(span),
                predicate_span: None,
            },
        )),
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_owner_invalidation_predicate(
    tree: &BrandTree,
    cfg: &ControlFlowGraph,
    owner: &str,
    path: &AccessPath,
    access: TokenKind,
    node_idx: usize,
    span: Span,
    allow_smt: bool,
) -> ProofResult {
    match fast_path_check_owner_invalidation(tree, cfg, owner, path, access, node_idx, allow_smt) {
        FastPathResult::Safe => Ok(()),
        FastPathResult::Unsafe { live_tokens } => Err(ProofFailure::Disproved(
            super::super::proof::verdict::DisproofModel {
                kind: super::super::proof::verdict::DisproofKind::BorrowConflict,
                assignments: vec![
                    ("token".into(), owner.to_string()),
                    (
                        "live_tokens".into(),
                        live_tokens
                            .iter()
                            .map(|token| format!("{token}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                ],
                constraint: format!("返回借用仍通过所有者 `{owner}` 指向 {path:?}"),
                span: Some(span),
                predicate_span: None,
            },
        )),
    }
}

/// 方法声明与调用点共用的规范方法键与签名查询。
fn method_binding<'a>(
    env: &'a crate::frontend::core::sema::environment::TypeEnvironment,
    type_name: &str,
    method_name: &str,
) -> Option<(String, &'a MonoType)> {
    let key = env.resolve_method_key(type_name, method_name)?;
    let signature = env.method_bindings.get(&key)?;
    Some((key.project(), signature))
}

/// 非 Void/Never 的函数签名才在函数体尾位置消费返回值。
fn signature_returns_value(signature: Option<&MonoType>) -> bool {
    matches!(
        signature,
        Some(MonoType::Fn { return_type, .. })
            if !matches!(return_type.as_ref(), MonoType::Void | MonoType::Never)
    )
}

/// 返回表达式中所有权随结果转交的形参位：只接受直接形参、元组与构造器实参。
fn returned_move_params_in_expr(
    expr: &Expr,
    params: &HashMap<&str, usize>,
    constructors: &HashSet<String>,
) -> Vec<usize> {
    match expr {
        Expr::Return(Some(inner), _) => returned_move_params_in_expr(inner, params, constructors),
        Expr::Var(name, _) => params.get(name.as_str()).copied().into_iter().collect(),
        Expr::Tuple(items, _) => items
            .iter()
            .flat_map(|item| returned_move_params_in_expr(item, params, constructors))
            .collect(),
        Expr::Call {
            func,
            args,
            named_args,
            ..
        } if named_args.is_empty() => {
            let Expr::Var(callee, _) = func.as_ref() else {
                return Vec::new();
            };
            if !constructors.contains(callee) {
                return Vec::new();
            }
            args.iter()
                .flat_map(|arg| returned_move_params_in_expr(arg, params, constructors))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// 单返回路径函数把哪些 Move 形参转交给返回值（只收直线体，控制流保守跳过）。
fn collect_returned_move_params(
    module: &Module,
    env: &crate::frontend::core::sema::environment::TypeEnvironment,
    is_move_drop: &impl Fn(&MonoType) -> bool,
) -> HashMap<String, (usize, Vec<usize>)> {
    let constructors: HashSet<String> = module
        .items
        .iter()
        .filter_map(|stmt| match &stmt.kind {
            StmtKind::TypeDefinition { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    let mut out: HashMap<String, Option<(usize, Vec<usize>)>> = HashMap::new();
    for stmt in &module.items {
        let StmtKind::Assign {
            target,
            value: Some(value),
            type_annotation,
            ..
        } = &stmt.kind
        else {
            continue;
        };
        let Expr::Var(name, _) = target.as_ref() else {
            continue;
        };
        let Some(poly) = env.get_var(name) else {
            continue;
        };
        let MonoType::Fn {
            params: param_types,
            ..
        } = &poly.body
        else {
            continue;
        };
        let (param_names, body) = match value.as_ref() {
            Expr::Lambda { params, body, .. } => (
                params.iter().map(|param| param.name.clone()).collect(),
                body.as_ref(),
            ),
            Expr::Block(body) => {
                let names = match type_annotation {
                    Some(crate::ast::Type::Fn { params, .. }) => {
                        params.iter().map(|param| param.name.clone()).collect()
                    }
                    _ => Vec::new(),
                };
                (names, body)
            }
            _ => continue,
        };
        let param_names: Vec<String> = param_names;
        if param_names.is_empty() || param_names.len() != param_types.len() {
            continue;
        }
        let [only] = body.stmts.as_slice() else {
            continue;
        };
        let return_expr = match &only.kind {
            StmtKind::Return(Some(expr)) => expr.as_ref(),
            StmtKind::Expr(expr) => expr.as_ref(),
            _ => continue,
        };
        let param_index: HashMap<&str, usize> = param_names
            .iter()
            .enumerate()
            .map(|(index, name)| (name.as_str(), index))
            .collect();
        let mut returned = returned_move_params_in_expr(return_expr, &param_index, &constructors);
        returned.sort_unstable();
        returned.dedup();
        returned.retain(|index| is_move_drop(&param_types[*index]));
        if returned.is_empty() {
            continue;
        }
        let entry = Some((param_names.len(), returned));
        if out.contains_key(name) {
            out.insert(name.clone(), None);
        } else {
            out.insert(name.clone(), entry);
        }
    }
    out.into_iter()
        .filter_map(|(name, entry)| entry.map(|entry| (name, entry)))
        .collect()
}

fn unproven_provenance(
    reason: &str,
    span: Span,
) -> ProofResult {
    Err(ProofFailure::Unproven {
        reason: super::super::proof::verdict::UnprovenReason::BeyondKernel(format!(
            "return borrow provenance: {reason}"
        )),
        proof_calls: Vec::new(),
        budget: super::super::proof::verdict::BudgetReport {
            steps_used: 0,
            steps_limit: 0,
        },
        subject: None,
        span: Some(span),
    })
}

fn local_return_borrow_disproof(
    owner: &str,
    span: Span,
) -> ProofResult {
    Err(ProofFailure::Disproved(
        super::super::proof::verdict::DisproofModel {
            kind: super::super::proof::verdict::DisproofKind::BorrowConflict,
            assignments: vec![("token".into(), owner.to_string())],
            constraint: format!("返回借用来自局部所有者 `{owner}`，离开函数后失去所有者"),
            span: Some(span),
            predicate_span: None,
        },
    ))
}

/// Move 后使用谓词：`¬moved(v)`
pub fn emit_move_predicate(
    var_name: &str,
    is_moved: bool,
    span: Span,
) -> ProofResult {
    if is_moved {
        Err(ProofFailure::Disproved(
            super::super::proof::verdict::DisproofModel {
                kind: super::super::proof::verdict::DisproofKind::UseAfterMove,
                assignments: vec![("variable".into(), var_name.into())],
                constraint: format!("{} 已被移动，不可再使用", var_name),
                span: Some(span),
                predicate_span: None,
            },
        ))
    } else {
        Ok(())
    }
}

/// Drop 后使用谓词：`¬dropped(v)`
pub fn emit_drop_predicate(
    var_name: &str,
    is_dropped: bool,
    span: Span,
) -> ProofResult {
    if is_dropped {
        Err(ProofFailure::Disproved(
            super::super::proof::verdict::DisproofModel {
                kind: super::super::proof::verdict::DisproofKind::UseAfterDrop,
                assignments: vec![("variable".into(), var_name.into())],
                constraint: format!("{} 已被释放，不可再使用", var_name),
                span: Some(span),
                predicate_span: None,
            },
        ))
    } else {
        Ok(())
    }
}

/// 双重 Drop 谓词
pub fn emit_double_drop_predicate(
    var_name: &str,
    is_dropped: bool,
    span: Span,
) -> ProofResult {
    if is_dropped {
        Err(ProofFailure::Disproved(
            super::super::proof::verdict::DisproofModel {
                kind: super::super::proof::verdict::DisproofKind::DoubleDrop,
                assignments: vec![("variable".into(), var_name.into())],
                constraint: format!("{} 已被释放，不可重复释放", var_name),
                span: Some(span),
                predicate_span: None,
            },
        ))
    } else {
        Ok(())
    }
}

/// 可变性违规谓词：`is_mut(v)`
pub fn emit_mut_predicate(
    var_name: &str,
    is_mutable: bool,
    span: Span,
) -> ProofResult {
    if !is_mutable {
        Err(ProofFailure::Disproved(
            super::super::proof::verdict::DisproofModel {
                kind: super::super::proof::verdict::DisproofKind::MutViolation,
                assignments: vec![("variable".into(), var_name.into())],
                constraint: format!("{} 不可变，不能赋值", var_name),
                span: Some(span),
                predicate_span: None,
            },
        ))
    } else {
        Ok(())
    }
}

// ── 入口：ProofContext → ProofResult ──────────────────────

/// 检查所有权无冲突（Layer 1 证明管线入口，RFC-009a）
///
/// #265：从无条件 Proved 的桩变为真入口——构造 OwnershipChecker 遍历函数体，
/// 分支守卫在 walk_if/walk_while 中注入 `ctx.assumptions`（FlowSensitiveGamma
/// 的首个消费者），后续系统谓词可携带路径条件送入验证。
///
/// 由 checker/orchestration.rs 在遍历函数体时调用。
pub fn check_ownership(
    ctx: &mut ProofContext<'_>,
    module: &Module,
    env: &crate::frontend::core::sema::environment::TypeEnvironment,
    type_ledger: &HashMap<(usize, String), crate::frontend::core::types::PolyType>,
    global_var_types: &HashMap<String, crate::frontend::core::types::PolyType>,
    call_ownership: &CallOwnershipTable,
) -> (Vec<ProofResult>, ReleasePlan, HashSet<String>) {
    check_ownership_with_smt(
        ctx,
        module,
        env,
        type_ledger,
        global_var_types,
        call_ownership,
        true,
    )
}

pub fn check_ownership_with_smt(
    ctx: &mut ProofContext<'_>,
    module: &Module,
    env: &crate::frontend::core::sema::environment::TypeEnvironment,
    type_ledger: &HashMap<(usize, String), crate::frontend::core::types::PolyType>,
    global_var_types: &HashMap<String, crate::frontend::core::types::PolyType>,
    call_ownership: &CallOwnershipTable,
    allow_smt: bool,
) -> (Vec<ProofResult>, ReleasePlan, HashSet<String>) {
    let mut checker = OwnershipChecker::new();
    checker.allow_smt = allow_smt;
    // #265：共享假设栈——walk_if/walk_while 的分支守卫注入 ctx.assumptions
    std::mem::swap(&mut checker.gamma, &mut ctx.assumptions);
    let result = checker.check_module(module, env, type_ledger, global_var_types, call_ownership);
    std::mem::swap(&mut checker.gamma, &mut ctx.assumptions);
    result
}

// ── OwnershipChecker：AST 遍历 ───────────────────────────

use crate::ast::{Expr, Module, Stmt, StmtKind};
use crate::frontend::core::sema::inference::call_ownership::CallOwnershipTable;

/// 赋值/传参/返回的复制语义（SPEC §11.2，#256）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CopySemantics {
    /// Dup：&T / ref T——复制令牌，源存活
    Dup,
    /// Linear：&mut T——独占，复制被拒绝（#257）
    Linear,
    /// 原语值类型（Int/Float/Bool/Char）：编译器内置值复制
    ValueCopy,
    /// 默认：所有权转移
    Move,
}

/// 待验证的写操作（遍历完成后排空）
struct PendingWrite {
    token: BrandId,
    node_idx: usize,
    span: Span,
}

struct PendingOwnerInvalidation {
    owner: String,
    path: AccessPath,
    access: TokenKind,
    node_idx: usize,
    span: Span,
}

/// 方法调用点解析出的借用摘要定位信息：规范方法键、接收者表达式与返回是否为借用。
struct MethodCallTarget {
    summary_key: String,
    receiver: Expr,
    returns_ref: bool,
    returns_mut: bool,
}

/// RFC-009a：只合并实际能到达后续代码的出口。保留各输入的出生点，
/// 否则一个分支中的借用会逆向穿过另一个分支内发生在借用之前的写入。
struct BorrowExit {
    node: usize,
    bindings: HashMap<String, BrandId>,
    tail: Option<BrandId>,
}

struct BorrowJoin {
    entry: HashMap<String, BrandId>,
    exits: Vec<BorrowExit>,
    merge: Option<usize>,
    span: Span,
}

impl BorrowJoin {
    fn new(
        checker: &OwnershipChecker,
        merge: Option<usize>,
    ) -> Self {
        Self {
            entry: checker.ref_bindings.clone(),
            exits: Vec::new(),
            merge,
            span: checker.current_span,
        }
    }

    fn branch(
        &mut self,
        checker: &mut OwnershipChecker,
        body: &[Stmt],
        take_value: bool,
    ) -> Vec<ProofResult> {
        checker.last_returned_borrow_token = None;
        let results = checker.walk_stmts(body, take_value);
        let tail = checker
            .last_returned_borrow_token
            .take()
            .filter(|_| take_value);
        let bindings = std::mem::replace(&mut checker.ref_bindings, self.entry.clone());
        let node = checker.current_node;
        if let Some(merge) = self.merge {
            // 释放计划按词法边界结算，不能因分支已返回而丢掉作用域出口。
            checker.cfg.add_edge(node, merge, EdgeKind::Normal);
        }
        if !crate::ast::block_diverges(body) {
            self.exits.push(BorrowExit {
                node,
                bindings,
                tail,
            });
        }
        results
    }

    fn token(
        &self,
        tree: &mut BrandTree,
        select: impl Fn(&BorrowExit) -> Option<&BrandId>,
    ) -> Result<Option<BrandId>, ProofFailure> {
        let first = self.exits.first().and_then(&select);
        if self.exits.iter().all(|exit| select(exit) == first) {
            return Ok(first.cloned());
        }
        let Some(origin) = self
            .exits
            .iter()
            .filter_map(&select)
            .filter_map(|id| tree.get(id))
            .find(|t| t.returned_borrow)
        else {
            return Ok(first.cloned());
        };
        let mut inputs = Vec::new();
        for exit in &self.exits {
            let Some(token) = select(exit).and_then(|id| tree.get(id)).filter(|t| {
                t.returned_borrow
                    && t.origins == origin.origins
                    && t.kind == origin.kind
                    && t.addressed_record == origin.addressed_record
            }) else {
                return unproven_provenance(
                    "borrow origins disagree at control-flow join",
                    self.span,
                )
                .map(|()| None);
            };
            inputs.push((token.id.clone(), exit.node));
        }
        // 循环的零轮出口必须保留入口令牌，不能让新出生点截断回边。
        let Some(merge) = self.merge else {
            return Ok(first.cloned());
        };
        let joined = tree.create_returned_token(
            origin.origins.clone(),
            merge,
            origin.kind,
            origin.addressed_record,
        );
        tree.pending_inputs.insert(joined.clone(), inputs);
        Ok(Some(joined))
    }

    fn finish(
        self,
        checker: &mut OwnershipChecker,
    ) -> ProofResult {
        if self.exits.is_empty() {
            return Ok(());
        }
        for name in self.entry.keys() {
            if let Some(token) =
                self.token(&mut checker.brand_tree, |exit| exit.bindings.get(name))?
            {
                checker.ref_bindings.insert(name.clone(), token);
            }
        }
        checker.last_returned_borrow_token =
            self.token(&mut checker.brand_tree, |exit| exit.tail.as_ref())?;
        Ok(())
    }
}

/// 所有权检查器——遍历 AST 构建 BrandTree + CFG，执行所有权验证
pub struct OwnershipChecker {
    brand_tree: BrandTree,
    cfg: ControlFlowGraph,
    /// 变量是否声明为 mut（用于可变性违规检测）
    var_mutability: HashMap<String, bool>,
    pending_writes: Vec<PendingWrite>,
    pending_owner_invalidations: Vec<PendingOwnerInvalidation>,
    /// 当前 CFG 节点索引（walk 过程中推进）
    current_node: usize,
    /// 当前继承的路径条件（#290 F1b：逐语句节点继承分支/循环守卫，
    /// 守卫写（if 内字段写）的 SMT 切断依赖写节点携带条件）
    current_condition: Option<ConstExpr>,
    /// 当前 AST 片段的源码位置（walk 过程中更新）
    current_span: Span,
    /// 当前 walk 到的语句的释放计划身份（释放边界的归属；嵌套语句走完恢复外层）
    current_plan_id: PlanId,
    /// 作用域栈：每个元素是当前作用域内声明的变量名列表
    /// walk_stmts 进入时 push，退出时 pop 并标记 Alive→Dropped
    scope_vars: Vec<Vec<String>>,
    /// 作用域退出时收集的 Drop 记录（释放边界所在语句的身份, 变量名）
    /// build_release_plan 会将这些与 BrandTree 消费者分析合并
    scope_drops: Vec<(PlanId, usize, String, bool)>,
    /// 作用域弹出前解析的释放绑定类型；(语句身份, 变量名) 防止同名串型。
    drop_type_facts: HashMap<(PlanId, usize, String), MonoType>,
    early_drop_candidates: HashMap<Span, DropCandidates>,
    return_drop_candidates: HashMap<PlanId, DropCandidates>,
    return_drops: HashMap<PlanId, Vec<TypedDrop>>,
    overwrite_drops: HashMap<PlanId, Vec<TypedDrop>>,
    move_sites: HashMap<Span, TypedDrop>,
    consume_value_moves: HashSet<Span>,
    loop_vars: Vec<TypedDrop>,
    loop_depths: Vec<usize>,
    early_drops: HashMap<Span, Vec<TypedDrop>>,
    /// 模块级 Dup 生产面；每个函数收尾时移入该函数的 ReleasePlan。
    dup_sites: HashMap<Span, MonoType>,
    /// 类型环境引用（用裸指针避免生命周期重写；env 生命周期 > checker）
    env: Option<*const crate::frontend::core::sema::environment::TypeEnvironment>,
    /// ref 创建的变量（Expr::Ref 的赋值目标）
    ref_vars: HashSet<String>,
    /// 变量类型账本（推断层移交）：(定义语句 span offset, 变量名) → 类型（#256）
    type_ledger: HashMap<(usize, String), crate::frontend::core::types::PolyType>,
    /// 模块级值绑定类型（StatementChecker global 链移交；不随函数 reset）
    global_var_types: HashMap<String, crate::frontend::core::types::PolyType>,
    /// 调用点所有权解析表（#335 G3 类型信息流接口；check_module 注入，
    /// 模块级数据不随函数 reset）
    call_ownership: CallOwnershipTable,
    /// 模块级函数返回值中的 Move 形参位（check_module 注入，不随函数 reset）。
    returned_move_params: HashMap<String, (usize, Vec<usize>)>,
    /// 当前函数内已确认把实参所有权转交返回值的调用点。
    returned_param_args: HashMap<Span, HashSet<usize>>,
    addressed_args: HashMap<Span, MonoType>,
    /// 变量名 → 定义语句键（镜像 scope_vars，随作用域 push/pop）
    scope_keys: Vec<HashMap<String, usize>>,
    /// 最近见过的绑定深度（含已弹出作用域），供越界 Read 报 UseAfterDrop。
    binding_depths: HashMap<String, usize>,
    /// 当前 walk 的语句键（span 起始 offset）
    cur_stmt_key: usize,
    /// spawn 体内使用的 ref 变量（逃逸 → 选 Arc）
    escaped_refs: HashSet<String>,
    /// 当前是否在 spawn 体内
    inside_spawn: bool,
    /// 当前是否在 unsafe 块内
    inside_unsafe: bool,
    /// spawn 块内 ref 变量的依赖图（ref_a → ref_b 表示 a 持有 b 的引用）
    spawn_ref_graph: HashMap<String, HashSet<String>>,
    /// 当前 spawn 块内使用的 ref 变量集合
    current_spawn_refs: HashSet<String>,
    /// 字段赋值记录：(变量名, 字段名, 被赋值的变量名)
    field_assignments: Vec<(String, String, String)>,
    /// #265：流敏感假设栈 Γ——分支守卫在 walk_if/walk_while 中 inject/exit_scope
    gamma: crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma,
    /// #312：WriteBorrow 实参遍历深度——>0 时 add_consumer_for_var 压制。
    /// &mut 实参是对变量的独占写请求而非读取消费，把写节点注册成现有读令牌的
    /// 消费者会让反向 BFS 以写节点为种子自我标记恒 unsafe，路径条件切断全部失效。
    write_borrow_arg_depth: usize,
    /// #312：引用变量 → 其持有的令牌（`view = &p` 把 view 绑到 p 的读令牌）。
    /// 此前透过引用的使用（view.x）按 source_var 匹配不到令牌，消费者从未注册，
    /// 借用活性对「通过引用使用」完全失明——反向 BFS 缺少最关键的种子。
    ref_bindings: HashMap<String, BrandId>,
    /// #312：最近一次 Borrow 表达式创建的令牌（Assign 臂捕获后绑到目标变量）
    last_created_token: Option<BrandId>,
    last_returned_borrow_token: Option<BrandId>,
    /// 当前直接绑定初值及字段基址的语法位置。
    record_borrow_initializer: Option<Span>,
    record_borrow_field_base: Option<Span>,
    inside_nested_lambda: bool,
    fn_borrow_summaries: HashMap<String, (FunctionBorrowSummary, Vec<String>)>,
    /// 是否允许回边 SMT 逻辑切断（L0 免 Z3 模式为 false）
    allow_smt: bool,
}

impl Default for OwnershipChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl OwnershipChecker {
    pub fn new() -> Self {
        Self {
            brand_tree: BrandTree::new(),
            cfg: ControlFlowGraph::new(),
            var_mutability: HashMap::new(),
            pending_writes: Vec::new(),
            pending_owner_invalidations: Vec::new(),
            current_node: 0,
            current_condition: None,
            current_span: Span::dummy(),
            current_plan_id: PlanId::UNPLANNED,
            write_borrow_arg_depth: 0,
            ref_bindings: HashMap::new(),
            last_created_token: None,
            last_returned_borrow_token: None,
            record_borrow_initializer: None,
            record_borrow_field_base: None,
            inside_nested_lambda: false,
            fn_borrow_summaries: HashMap::new(),
            scope_vars: Vec::new(),
            scope_drops: Vec::new(),
            drop_type_facts: HashMap::new(),
            early_drop_candidates: HashMap::new(),
            return_drop_candidates: HashMap::new(),
            return_drops: HashMap::new(),
            overwrite_drops: HashMap::new(),
            move_sites: HashMap::new(),
            consume_value_moves: HashSet::new(),
            loop_vars: Vec::new(),
            loop_depths: Vec::new(),
            early_drops: HashMap::new(),
            dup_sites: HashMap::new(),
            env: None,
            ref_vars: HashSet::new(),
            type_ledger: HashMap::new(),
            global_var_types: HashMap::new(),
            call_ownership: CallOwnershipTable::new(),
            returned_move_params: HashMap::new(),
            returned_param_args: HashMap::new(),
            addressed_args: HashMap::new(),
            scope_keys: vec![HashMap::new()],
            binding_depths: HashMap::new(),
            cur_stmt_key: 0,
            escaped_refs: HashSet::new(),
            inside_spawn: false,
            inside_unsafe: false,
            spawn_ref_graph: HashMap::new(),
            current_spawn_refs: HashSet::new(),
            field_assignments: Vec::new(),
            gamma: crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma::new(),
            allow_smt: true,
        }
    }

    /// #265：假设栈只读访问器（测试观测分支守卫进出）
    pub fn gamma(&self) -> &crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma {
        &self.gamma
    }

    /// 重置函数级状态
    fn reset(&mut self) {
        self.brand_tree = BrandTree::new();
        self.cfg = ControlFlowGraph::new();
        self.var_mutability.clear();
        self.pending_writes.clear();
        self.pending_owner_invalidations.clear();
        self.scope_vars.clear();
        self.scope_drops.clear();
        self.drop_type_facts.clear();
        self.early_drop_candidates.clear();
        self.return_drop_candidates.clear();
        self.return_drops.clear();
        self.overwrite_drops.clear();
        self.move_sites.clear();
        self.consume_value_moves.clear();
        self.returned_param_args.clear();
        self.addressed_args.clear();
        self.loop_vars.clear();
        self.loop_depths.clear();
        self.early_drops.clear();
        self.ref_vars.clear();
        // 注：type_ledger 是模块级数据（check_module 注入），不随函数重置
        self.scope_keys.clear();
        self.binding_depths.clear();
        self.scope_keys.push(HashMap::new());
        self.cur_stmt_key = 0;
        self.escaped_refs.clear();
        self.inside_spawn = false;
        self.inside_unsafe = false;
        self.spawn_ref_graph.clear();
        self.current_spawn_refs.clear();
        self.field_assignments.clear();
        self.write_borrow_arg_depth = 0;
        self.ref_bindings.clear();
        self.last_created_token = None;
        self.last_returned_borrow_token = None;
        self.current_node = self.cfg.add_node(None); // 入口节点
        self.current_span = Span::dummy();
        self.current_plan_id = PlanId::UNPLANNED;
        // #265：假设栈随函数重置（路径条件不跨函数）
        self.gamma = crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma::new();
    }

    /// #265：把分支/循环守卫表达式转为 ConstExpr（注入假设栈用）
    ///
    /// 复用 const_eval 的转换器；非常量表达式返回 None——守卫只是增强信息，
    /// 无法转换时跳过 inject 而非中断检查（ponytail：不为此中断所有权检查）。
    fn condition_as_const(
        expr: &Expr
    ) -> Option<crate::frontend::core::types::const_data::ConstExpr> {
        crate::frontend::core::types::eval::const_eval::convert_expr_to_const_expr(expr)
    }

    /// #265：ConstExpr 取反（else 分支路径条件 = !condition）
    fn negate_const(
        expr: crate::frontend::core::types::const_data::ConstExpr
    ) -> crate::frontend::core::types::const_data::ConstExpr {
        crate::frontend::core::types::const_data::ConstExpr::UnOp {
            op: crate::frontend::core::types::const_data::UnOp::Not,
            expr: Box::new(expr),
        }
    }

    /// 从表达式提取变量名（用于 Borrow/FieldAccess/Move 识别）
    fn extract_var_name(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Var(name, _) => Some(name.clone()),
            Expr::FieldAccess { expr: inner, .. } => Self::extract_var_name(inner),
            // #257 审计：`&mut arr[i]` / `&*ptr` 的借用目标此前返回 None，
            // 导致整个借用令牌块（可变性/冲突检测）被跳过——粗粒度归属到
            // 底层变量，保守但 sound（宁可误报冲突，不可漏检别名）
            Expr::Index { expr: inner, .. } => Self::extract_var_name(inner),
            Expr::UnOp {
                op: crate::ast::UnOp::Deref,
                expr: inner,
                ..
            } => Self::extract_var_name(inner),
            _ => None,
        }
    }

    /// 提取完整调用路径（`list.len` / `len`），用于查调用目标签名。
    /// 与 extract_var_name（最内层变量名）不同——后者用于借用令牌归属。
    fn extract_call_path(expr: &Expr) -> Option<String> {
        match expr {
            Expr::Var(name, _) => Some(name.clone()),
            Expr::FieldAccess {
                expr: inner, field, ..
            } => Self::extract_call_path(inner).map(|p| format!("{p}.{field}")),
            _ => None,
        }
    }

    /// 实参是否为**类型实参**（而非值）。
    ///
    /// 泛型类型构造的参数位（`T: Type`）在语法上接受 `Var` 形态的实参
    /// （`M(Int, Int)` 的 `Int`），但语义上它们是**类型**，不参与变量的
    /// Move/借用分析。若当值处理，同一类型名出现两次即被线性类型账本判为
    /// 「'Int' has been moved」（E2014）。
    ///
    /// 判定：以 `Expr::Var` 形态出现，且名字命中内建类型名、已注册的泛型类型
    /// 定义、或已注册的类型定义（两者都只在类型位置立名，不会同时是值变量）。
    /// 类型参数名（`T`/`R` 等）同样命中：它们由泛型声明引入，不在值作用域。
    fn is_type_argument(
        &self,
        expr: &Expr,
    ) -> bool {
        let Expr::Var(name, _) = expr else {
            return false;
        };
        // 内建类型名（Int/Float/Bool/String/...）
        if crate::frontend::core::types::MonoType::from_builtin_name(name).is_some() {
            return true;
        }
        // 已注册的类型定义 / 泛型类型定义（含泛型类型参数名经类型位置引入的情形）
        let Some(env_ptr) = self.env else {
            return false;
        };
        let env = unsafe { &*env_ptr };
        env.types.contains_written(name) || env.has_generic_def(name) || env.has_sum_type(name)
    }

    /// 从 TypeEnvironment 查询函数参数的所有权语义
    fn lookup_param_types(
        &self,
        func_name: &str,
        arg_count: usize,
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
    ) -> Vec<ParamOwnership> {
        // ponytail: std 限定名回退（list.len → std.list.len）+ 短名兜底；
        // 用户模块经 use 绑定为 Struct 时仍退化 Move，需 Resolver 才精确（罕见，暂不处理）
        let fn_ty = env
            .get_var(func_name)
            .map(|p| p.body.clone())
            .or_else(|| {
                if func_name.contains('.') && !func_name.starts_with("std.") {
                    env.native_signatures
                        .get(&DefPath::item("std", func_name).project())
                        .cloned()
                } else {
                    None
                }
            })
            .or_else(|| env.native_signatures.get(func_name).cloned());
        match fn_ty {
            Some(crate::frontend::core::types::MonoType::Fn { params, .. }) => params
                .iter()
                .take(arg_count)
                .map(|p| match p {
                    crate::frontend::core::types::MonoType::Ref { mutable: true, .. } => {
                        ParamOwnership::WriteBorrow
                    }
                    crate::frontend::core::types::MonoType::Ref { mutable: false, .. } => {
                        ParamOwnership::ReadBorrow
                    }
                    _ => ParamOwnership::Move,
                })
                .collect(),
            _ => vec![ParamOwnership::Move; arg_count],
        }
    }

    /// 值位置共享同一份分类；按值实参的临时持有者另由调用边界接管。
    fn take_binding_value(
        &mut self,
        name: &str,
        span: Span,
        argument: bool,
    ) {
        match self.classify_var(name) {
            CopySemantics::Dup => self.record_dup_site(name, span),
            CopySemantics::ValueCopy => {}
            CopySemantics::Move | CopySemantics::Linear => {
                self.record_move_site(name, span);
                if argument {
                    self.consume_value_moves.insert(span);
                }
                self.push_var_op(VarOp::Move {
                    var: name.to_owned(),
                    scope_depth: 0,
                });
            }
        }
    }

    /// 对单个变量参数执行所有权操作（按 ParamOwnership 语义）
    fn apply_param_ownership(
        &mut self,
        var_name: &str,
        ownership: &ParamOwnership,
        span: Span,
    ) {
        if !matches!(ownership, ParamOwnership::Move) {
            if let Some(token) = self.ref_bindings.get(var_name) {
                self.brand_tree.add_consumer(token, self.current_node);
            }
        }
        match ownership {
            ParamOwnership::Move => self.take_binding_value(var_name, span, true),
            ParamOwnership::ReadBorrow => {
                // transient=true：调用实参/方法接收者的读令牌随调用结束释放（§12.4），
                // 不被后文同名变量使用延长（#315）
                let token = self.brand_tree.create_read_token(
                    var_name.to_string(),
                    self.current_node,
                    true,
                );
                self.brand_tree.add_consumer(&token, self.current_node);
                if !self.brand_tree.conflicting_with(&token).is_empty() {
                    self.pending_writes.push(PendingWrite {
                        token: token.clone(),
                        node_idx: self.current_node,
                        span: self.current_span,
                    });
                }
            }
            ParamOwnership::WriteBorrow => {
                // transient=true：同 ReadBorrow——写令牌也只活在其调用节点（§12.5
                // 顺序复用的合法性正来自此：下一次 &mut 与已释放的上一次不冲突）
                let token = self.brand_tree.create_write_token(
                    var_name.to_string(),
                    self.current_node,
                    true,
                );
                self.brand_tree.add_consumer(&token, self.current_node);
                // WriteBorrow 总是进 pending_writes 检查冲突
                self.pending_writes.push(PendingWrite {
                    token: token.clone(),
                    node_idx: self.current_node,
                    span: self.current_span,
                });
            }
        }
    }

    /// 从表达式提取源码 span
    fn expr_span(expr: &Expr) -> Span {
        match expr {
            Expr::Lit(_, s)
            | Expr::Var(_, s)
            | Expr::Return(_, s)
            | Expr::Break(s)
            | Expr::Continue(s) => *s,
            Expr::BinOp { span, .. }
            | Expr::UnOp { span, .. }
            | Expr::Call { span, .. }
            | Expr::If { span, .. }
            | Expr::Match { span, .. }
            | Expr::While { span, .. }
            | Expr::For { span, .. }
            | Expr::SpawnFor { span, .. }
            | Expr::Borrow { span, .. }
            | Expr::FieldAccess { span, .. }
            | Expr::Index { span, .. }
            | Expr::Tuple(_, span)
            | Expr::List(_, span)
            | Expr::Cast { span, .. }
            | Expr::Try { span, .. } => *span,
            Expr::Block(block) => block.span,
            _ => Span::dummy(),
        }
    }

    /// 为变量名对应的所有活跃令牌添加消费者
    fn add_consumer_for_var(
        &mut self,
        var_name: &str,
    ) {
        // #312：WriteBorrow 实参遍历期间压制消费者注册（见字段文档）
        if self.write_borrow_arg_depth > 0 {
            return;
        }
        let token_ids: Vec<BrandId> = self
            .brand_tree
            .root_tokens()
            .into_iter()
            .filter(|id| {
                self.brand_tree.get(id).is_some_and(|n| {
                    // #290 F1：普通读不消费 WriteToken——写令牌的活性区间只覆盖
                    // 其写操作本身（[birth, 写点]），读不延长它；把读节点挂上去
                    // 会让反向 BFS 把写点之后的节点标成写令牌活跃区（回溯误报）。
                    // 经 ref_bindings 的使用（w.x 透过 &mut）不受此限——那是
                    // 引用本身的用法，属写令牌活性。
                    // #315：瞬态令牌（调用实参/接收者自动借用）已随调用释放，
                    // 后文同名变量的使用不得延长其区间（§12.4 链 q.sum→q.shift→q.sum）
                    n.has_owner(var_name) && n.kind.is_read() && !n.transient && !n.returned_borrow
                })
            })
            .cloned()
            .collect();
        for id in &token_ids {
            self.brand_tree.add_consumer(id, self.current_node);
        }
        // #312：引用变量的使用 = 其持有令牌的消费（view.x 消费 view 绑定的读令牌）。
        // 令牌 source_var 是被借变量名，按名匹配不到引用变量——此前透过引用的
        // 使用从未注册消费者，借用活性失明。
        if let Some(tok) = self.ref_bindings.get(var_name) {
            self.brand_tree.add_consumer(tok, self.current_node);
        }
    }

    /// #257：Linear 令牌（&mut T）赋值复制的拒绝诊断（E2003）
    fn linear_copy_error(
        src_name: &str,
        span: Span,
    ) -> ProofResult {
        Err(ProofFailure::Disproved(super::super::proof::verdict::DisproofModel {
            kind: super::super::proof::verdict::DisproofKind::LinearTokenCopy,
            assignments: vec![("variable".into(), src_name.into())],
            constraint: format!(
                "`{}` 持有 `&mut` 写入令牌：SPEC §11.2 规定 &mut T 是 Linear（独占、非 Dup），不能复制。请在需要的地方重新创建 `&mut` 借用",
                src_name
            ),
            span: Some(span),
            predicate_span: None,
        }))
    }

    /// 记录绑定：变量名 → 当前语句键（镜像作用域栈，#256）
    fn record_binding(
        &mut self,
        name: &str,
    ) {
        if self.scope_keys.iter().any(|scope| scope.contains_key(name)) {
            return;
        }
        if let Some(scope) = self.scope_keys.last_mut() {
            scope.insert(name.to_string(), self.cur_stmt_key);
        }
        self.binding_depths
            .insert(name.to_string(), self.scope_keys.len().saturating_sub(2));
    }

    /// #264：把变量操作记录到当前 CFG 节点（数据流分析阶段消费）
    fn push_var_op(
        &mut self,
        mut op: VarOp,
    ) {
        let depth = match &op {
            VarOp::Read { var, .. } | VarOp::Move { var, .. } => self.binding_scope_depth(var),
            _ => self.scope_vars.len().saturating_sub(1),
        };
        match &mut op {
            VarOp::Declare { scope_depth, .. }
            | VarOp::Move { scope_depth, .. }
            | VarOp::Read { scope_depth, .. }
            | VarOp::Drop { scope_depth, .. } => *scope_depth = depth,
        }
        self.cfg.nodes[self.current_node].ops.push(op);
    }

    fn set_last_var_op_depth(
        &mut self,
        depth: usize,
    ) {
        let Some(op) = self.cfg.nodes[self.current_node].ops.last_mut() else {
            return;
        };
        match op {
            VarOp::Declare { scope_depth, .. }
            | VarOp::Move { scope_depth, .. }
            | VarOp::Read { scope_depth, .. }
            | VarOp::Drop { scope_depth, .. } => *scope_depth = depth,
        }
    }

    /// #264：检查点改记录 Read op——真正的 Move/Drop 判定延迟到
    /// `analyze_var_flow`（per-node 状态 + 汇合 meet + 循环不动点）。
    /// 返回 Proved 占位：walk 期不再即时判定。
    fn check_var_read(
        &mut self,
        name: &str,
        span: Span,
    ) -> ProofResult {
        if self.has_addressed_record(name)
            && (self.record_borrow_field_base != Some(span)
                || self.inside_spawn
                || self.inside_nested_lambda)
        {
            return unproven_provenance(
                "materialized record borrow is only tracked as a direct field base",
                span,
            );
        }
        self.push_var_op(VarOp::Read {
            var: name.to_string(),
            span,
            scope_depth: 0,
        });
        // 根记录的独占返回借用也禁止直接读其任一候选所有者。
        // 字段投影沿用原有路径分析，不能把兄弟字段误判成重叠。
        if self.brand_tree.nodes.values().any(|node| {
            node.addressed_record
                && node.kind.is_write()
                && node
                    .origins
                    .iter()
                    .any(|(owner, path)| owner == name && path.0.is_empty())
        }) {
            self.record_owner_access(name, AccessPath::root(), TokenKind::ReadToken, span);
        }
        Ok(())
    }

    fn has_addressed_record(
        &self,
        name: &str,
    ) -> bool {
        self.ref_bindings
            .get(name)
            .and_then(|id| self.brand_tree.get(id))
            .is_some_and(|token| token.addressed_record)
    }

    /// #256：类型驱动的复制语义分类（SPEC §11.2）
    fn classify_mono(
        &self,
        ty: &crate::frontend::core::types::MonoType,
    ) -> CopySemantics {
        use crate::frontend::core::types::MonoType;
        if self.has_explicit_dup(ty) {
            return CopySemantics::Dup;
        }
        match ty {
            MonoType::Ref { mutable: false, .. } => CopySemantics::Dup,
            MonoType::Ref { mutable: true, .. } => CopySemantics::Linear,
            MonoType::Int(_) | MonoType::Float(_) | MonoType::Bool | MonoType::Char => {
                CopySemantics::ValueCopy
            }
            // #302：Range 是不可变三标量记录（运行时内联值），值语义
            m if m.is_range() => CopySemantics::ValueCopy,
            // #352：函数是不可变**代码**，不是运行时资源——物化成闭包值后
            // 使用它只是在拷贝一个代码指针，不消耗任何所有权。
            //
            // 此前落 `_ => Move`，于是 `h = double` 消耗了 `double`，
            // 之后 `double(6)` 报 E2014——把函数当成 Linear（一次性）类型，
            // 与「函数可任意次调用」的直觉和高阶编程直接冲突。
            MonoType::Fn { .. } => CopySemantics::Dup,
            // #469 处 3：绑定失败毒化登记（以底部类型 `Never` 占位）的变量没有
            // 运行时值，一切所有权操作 vacuous——按值语义放行，不参与 move/drop
            // 判定。否则毒化修掉 E1001 级联后，E2014 又会从所有权层冒出来。
            MonoType::Void | MonoType::Never => CopySemantics::ValueCopy,
            // #398：struct / tuple 的组合派生在 classify_mono_deep 里处理
            //（需要 env 展开具名类型，本函数只认叶子）。
            _ => CopySemantics::Move,
        }
    }

    /// #398：struct 派生递归展开的深度上限（循环别名保护）。
    ///
    /// 字段类型可以是具名类型（`A = { b: B }` / `B = { a: A }`），展开没有
    /// 结构上的终止保证；深度耗尽即保守落 Move——宁可多报一次 move，
    /// 也不能让分类器无限展开。
    const MAX_COPY_DERIVE_DEPTH: usize = 32;

    /// #398：RFC-009 Dup 表 struct 派生行——「所有字段可复制时自动派生」的
    /// 可执行形式。
    ///
    /// 与 [`Self::classify_mono`] 的分工：叶子类型（原语 / String / Bytes /
    /// `&T` / `&mut T` / Fn）的判定完全沿用后者，本函数只额外处理**组合
    /// 类型**：
    ///
    /// - **struct**：所有字段可复制（ValueCopy ∪ Dup）→ Dup；任一字段
    ///   Linear（`&mut T`）或 Move（嵌套 Move struct / 容器 / 资源）→ 整体
    ///   保持 Move（不引入「部分可复制」的中间态）；
    /// - **tuple**：与 struct 同规则，逐元素判定（#398 定案）；
    /// - **TypeRef**：字段类型位置的字面量名（`target: Point` 在 AST 转换时
    ///   落到 `TypeRef("Point")`），经 `env.types` 展开定义体后递归——派生
    ///   是**递归**的，不是一层。
    ///
    /// 容器（Vec / Dict / Set / Option / Result / Array）与枚举不在本行范围内，
    /// 仍落 Move（RFC-009 表未列，另案）。
    fn has_explicit_drop(
        &self,
        ty: &MonoType,
    ) -> bool {
        let Some(env_ptr) = self.env else {
            return false;
        };
        let env = unsafe { &*env_ptr };
        let ty = resolve_lifecycle_type(env, ty);
        find_trait_implementation(&env.trait_table, &env.module_registry, "Drop", &ty).is_some()
    }
    fn requires_drop(
        &self,
        ty: &MonoType,
    ) -> bool {
        let Some(env) = self.env else { return false };
        let env = unsafe { &*env };
        requires_lifecycle_call(
            &env.trait_table,
            &env.module_registry,
            "Drop",
            &resolve_lifecycle_type(env, ty),
            &|ty| lifecycle_type_view(env, ty),
        )
    }

    fn classify_mono_deep(
        &self,
        ty: &crate::frontend::core::types::MonoType,
        depth: usize,
    ) -> CopySemantics {
        use crate::frontend::core::types::MonoType;
        if depth == 0 {
            return CopySemantics::Move;
        }
        if self.has_explicit_dup(ty) {
            return CopySemantics::Dup;
        }
        match ty {
            MonoType::Struct(st) => {
                if self.has_explicit_drop(ty) {
                    return CopySemantics::Move;
                }
                if st
                    .instantiated_fields()
                    .iter()
                    .all(|field| self.is_copyable_field(&field.ty, depth - 1))
                {
                    CopySemantics::Dup
                } else {
                    CopySemantics::Move
                }
            }
            // 元组与 struct 同规则（#398 定案）：全元素可复制才派生。
            // 空元组（单位）在 AST 转换时就是 Void，不会走到这里。
            MonoType::Generic { name, args } if name == "Tuple" && !args.is_empty() => {
                if args
                    .iter()
                    .all(|elem_ty| self.is_copyable_field(elem_ty, depth - 1))
                {
                    CopySemantics::Dup
                } else {
                    CopySemantics::Move
                }
            }
            MonoType::TypeRef(name) => {
                if self.has_explicit_drop(ty) {
                    return CopySemantics::Move;
                }
                match self.resolve_type_def(name.bare()) {
                    Some(body) => self.classify_mono_deep(&body, depth - 1),
                    None => CopySemantics::Move,
                }
            }
            leaf => self.classify_mono(leaf),
        }
    }

    /// 新类型只能凭已登记的 Dup 实现进入复制语义；结构派生仍走字段递归。
    fn has_explicit_dup(
        &self,
        ty: &MonoType,
    ) -> bool {
        let Some(env_ptr) = self.env else {
            return false;
        };
        let env = unsafe { &*env_ptr };
        let ty = resolve_lifecycle_type(env, ty);
        find_trait_implementation(&env.trait_table, &env.module_registry, "Dup", &ty).is_some()
    }

    fn record_dup_site(
        &mut self,
        var_name: &str,
        span: Span,
    ) {
        let Some(ty) = self.lookup_var_type(var_name) else {
            return;
        };
        self.record_dup_site_type(ty, span);
    }

    fn record_dup_site_type(
        &mut self,
        ty: MonoType,
        span: Span,
    ) {
        let Some(env_ptr) = self.env else {
            return;
        };
        let env = unsafe { &*env_ptr };
        let ty = resolve_lifecycle_type(env, &ty);
        if requires_lifecycle_call(&env.trait_table, &env.module_registry, "Dup", &ty, &|ty| {
            lifecycle_type_view(env, ty)
        }) {
            self.dup_sites.insert(span, ty);
        }
    }

    /// 字段读取的 Dup 登记：沿根绑定、调用结果或字段链解析值类型，
    /// 仅当该类型需要显式/派生 Dup 调用时登记；其余回退模块命名空间路径。
    fn record_field_access_dup_site(
        &mut self,
        expr: &Expr,
        span: Span,
    ) {
        if matches!(expr, Expr::FieldAccess { .. }) {
            if let Some(ty) = self.lookup_expr_value_type(expr) {
                self.record_dup_site_type(ty, span);
                return;
            }
        }
        self.record_namespace_dup_site(expr, span);
    }

    /// 命名空间值绑定与普通字段访问共用路径形状，但只有模块别名根会
    /// 进入 global-slot lowering；其它 Struct 字段不得凭空留下 Dup 计划。
    fn record_namespace_dup_site(
        &mut self,
        expr: &Expr,
        span: Span,
    ) {
        let Some(ty) = self.lookup_namespace_value_type(expr) else {
            return;
        };
        self.record_dup_site_type(ty, span);
    }

    /// 元组下标读取的 Dup 登记：根绑定（可带字段路径）解析为 Tuple 后，
    /// 按下标取元素类型；其它容器与动态下标保持原读取语义。
    fn record_index_dup_site(
        &mut self,
        base: &Expr,
        index: &Expr,
        span: Span,
    ) {
        let Expr::Lit(crate::frontend::core::lexer::tokens::Literal::Int(i), _) = index else {
            return;
        };
        let Ok(i) = usize::try_from(*i) else {
            return;
        };
        let Some(mut ty) = self.lookup_expr_value_type(base) else {
            return;
        };
        while let MonoType::Ref { inner, .. } = &ty {
            ty = inner.as_ref().clone();
        }
        if let MonoType::Generic { name, args } = &ty {
            if name == "Tuple" {
                if let Some(element) = args.get(i) {
                    self.record_dup_site_type(element.clone(), span);
                }
            }
        }
    }

    fn lookup_namespace_value_type(
        &self,
        expr: &Expr,
    ) -> Option<MonoType> {
        let (root, path) = Self::receiver_root_and_path(expr)?;
        let env_ptr = self.env?;
        let env = unsafe { &*env_ptr };
        if !env.module_aliases.contains(&root) {
            return None;
        }
        self.lookup_var_path_type(&root, &path)
    }

    fn record_early_drop_candidates(
        &mut self,
        span: Span,
    ) {
        let candidates = DropCandidates {
            node: self.current_node,
            op_index: self.cfg.nodes[self.current_node].ops.len(),
            drops: self.active_drop_candidates(),
        };
        if !candidates.drops.is_empty() {
            self.early_drop_candidates.insert(span, candidates);
        }
    }

    fn record_return_drop_candidates(&mut self) {
        self.cfg.nodes[self.current_node].returns = true;
        let candidates = DropCandidates {
            node: self.current_node,
            op_index: self.cfg.nodes[self.current_node].ops.len(),
            drops: self.active_drop_candidates(),
        };
        if !candidates.drops.is_empty() {
            self.return_drop_candidates
                .insert(self.current_plan_id, candidates);
        }
    }

    fn record_loop_exit_drop_candidates(
        &mut self,
        span: Span,
    ) {
        let Some(depth) = self.loop_depths.last().copied() else {
            return;
        };
        let drops = self
            .active_drop_candidates()
            .into_iter()
            .filter(|drop| drop.scope_depth >= depth)
            .collect::<Vec<_>>();
        if !drops.is_empty() {
            self.early_drop_candidates.insert(
                span,
                DropCandidates {
                    node: self.current_node,
                    op_index: self.cfg.nodes[self.current_node].ops.len(),
                    drops,
                },
            );
        }
    }

    fn record_move_site(
        &mut self,
        var: &str,
        span: Span,
    ) {
        self.record_owner_invalidation(var, AccessPath::root(), span);
        let Some(ty) = self.lookup_var_type(var) else {
            return;
        };
        if self.requires_drop(&ty) {
            self.move_sites.insert(
                span,
                TypedDrop {
                    var: var.to_string(),
                    ty,
                    scope_depth: self.binding_scope_depth(var),
                    conditional: false,
                },
            );
        }
    }

    fn record_owner_invalidation(
        &mut self,
        owner: &str,
        path: AccessPath,
        span: Span,
    ) {
        self.record_owner_access(owner, path, TokenKind::WriteToken, span);
    }

    fn record_owner_access(
        &mut self,
        owner: &str,
        path: AccessPath,
        access: TokenKind,
        span: Span,
    ) {
        if owner.is_empty() {
            return;
        }
        self.pending_owner_invalidations
            .push(PendingOwnerInvalidation {
                owner: owner.to_string(),
                path,
                access,
                node_idx: self.current_node,
                span,
            });
    }

    /// 调用、令牌和写入使用同一条具名字段解析链；失败时不能假定字段互斥。
    fn owner_projection(
        &self,
        expr: &Expr,
    ) -> Option<(String, AccessPath)> {
        let mut origins = self.owner_projections(expr)?;
        (origins.len() == 1).then(|| origins.remove(0))
    }

    fn owner_projections(
        &self,
        expr: &Expr,
    ) -> Option<Vec<(String, AccessPath)>> {
        let target = match expr {
            Expr::Borrow { expr, .. } => expr.as_ref(),
            _ => expr,
        };
        let (root, fields) = Self::receiver_root_and_path(target)?;
        let mut path = AccessPath::root();
        if !fields.is_empty() {
            let env = unsafe { &*self.env? };
            let mut ty = self.lookup_var_type(&root)?;
            for field in fields {
                let (index, next) = resolve_field(&ty, &env.types, &field)?;
                path.push_field(index);
                ty = next;
            }
        }
        if let Some(parent) = self
            .ref_bindings
            .get(&root)
            .and_then(|id| self.brand_tree.get(id))
        {
            return Some(
                parent
                    .origins
                    .iter()
                    .map(|(owner, base)| (owner.clone(), base.append(&path)))
                    .collect(),
            );
        }
        Some(vec![(root, path)])
    }

    fn bind_call_returned_borrow(
        &mut self,
        callee: Option<&str>,
        args: &[Expr],
        named_args: &[(String, Expr)],
        call_span: Span,
        method_call: Option<&MethodCallTarget>,
    ) -> Option<ProofResult> {
        let returns_ref = method_call.is_some_and(|method| method.returns_ref)
            || self
                .call_ownership
                .get(&call_span)
                .is_some_and(|call| call.returns_ref);
        let returns_mut = method_call.is_some_and(|method| method.returns_mut)
            || self
                .call_ownership
                .get(&call_span)
                .and_then(|call| call.result_type.as_ref())
                .is_some_and(|ty| matches!(ty, MonoType::Ref { mutable: true, .. }));
        let Some(name) = callee else {
            return returns_ref
                .then(|| unproven_provenance("borrowed result has no exported origin", call_span));
        };
        let env = unsafe { &*self.env? };
        let qualified = name.split_once('.').and_then(|(prefix, item)| {
            env.import_face
                .namespace_module(prefix)
                .map(|module| DefPath::item(module, item).project())
        });
        let key = method_call
            .map(|method| method.summary_key.as_str())
            .or(qualified.as_deref())
            .unwrap_or(name);
        let Some((summary, formals)) = self.fn_borrow_summaries.get(key) else {
            // 非借用返回不创建义务；推断层已给出调用返回 Ref 或只剩 Fn 返回 Ref
            // 签名时，缺摘要必须失败关闭，不能因接收者不可解析而静默。
            let signature = self.lookup_var_type(name);
            let signature_returns_ref = matches!(signature, Some(MonoType::Fn { return_type, .. }) if matches!(*return_type, MonoType::Ref { .. }));
            return (returns_ref || signature_returns_ref)
                .then(|| unproven_provenance("borrowed result has no exported origin", call_span));
        };
        let origin_slots = match summary {
            FunctionBorrowSummary::Parameters(origins) => origins,
            FunctionBorrowSummary::LocalEscape { owner, .. } => {
                return Some(local_return_borrow_disproof(owner, call_span))
            }
            FunctionBorrowSummary::Unproven { reason, .. } => {
                return Some(unproven_provenance(reason, call_span))
            }
        };
        let receiver = method_call.map(|method| &method.receiver);
        let first_explicit = usize::from(receiver.is_some());
        let explicit = args.iter().chain(named_args.iter().map(|(_, value)| value));
        let slots = if named_args.is_empty() {
            (0..args.len()).collect::<Vec<_>>()
        } else {
            crate::frontend::core::sema::inference::arg_binding::bind_args_to_params(
                name,
                formals,
                args,
                named_args,
                0,
                &vec![false; formals.len()],
                call_span,
            )
            .unwrap_or_default()
        };
        let mut origins = Vec::new();
        let result_type = self
            .call_ownership
            .get(&call_span)
            .and_then(|call| call.result_type.as_ref());
        let record_ref = result_type.filter(|ty| matches!(ty, MonoType::Ref { inner, .. } if resolved_fields(inner, &env.types).is_some()));
        if origin_slots.len() > 1 && record_ref.is_none() {
            return Some(unproven_provenance(
                "multiple borrow origins require a resolved record reference result",
                call_span,
            ));
        }
        let mut addresses = Vec::new();
        for origin in origin_slots {
            let arg = if origin.param < first_explicit {
                receiver
            } else {
                let slot = origin.param - first_explicit;
                slots
                    .iter()
                    .position(|&bound| bound == slot)
                    .and_then(|index| explicit.clone().nth(index))
            };
            let Some(arg) = arg else {
                return Some(unproven_provenance(
                    "callee borrow origin has no matching actual argument",
                    call_span,
                ));
            };
            let Some(actual_origins) = self.owner_projections(arg) else {
                return Some(unproven_provenance(
                    "actual argument of returned borrow is not a stable owner projection",
                    call_span,
                ));
            };
            if let Some(ty) = record_ref.filter(|_| origin.path.0.is_empty()) {
                let base = match arg {
                    Expr::Borrow { expr, .. } => expr.as_ref(),
                    _ => arg,
                };
                if !matches!(base, Expr::Var(local, _) if self.scope_keys.iter().any(|scope| scope.contains_key(local)))
                {
                    return Some(unproven_provenance(
                        "materialized record borrow requires a named frame slot",
                        call_span,
                    ));
                }
                addresses.push((arg.span(), ty.clone()));
            }
            origins.extend(
                actual_origins
                    .into_iter()
                    .map(|(owner, path)| (owner, path.append(&origin.path))),
            );
        }
        let addressed_record = !addresses.is_empty();
        if addressed_record
            && (self.record_borrow_initializer != Some(call_span)
                || self.inside_spawn
                || self.inside_nested_lambda)
        {
            return Some(unproven_provenance("materialized record borrow requires a direct local binding in an ordinary function", call_span));
        }
        self.addressed_args.extend(addresses);
        origins.sort_unstable();
        origins.dedup();
        let kind = if returns_mut {
            TokenKind::WriteToken
        } else {
            TokenKind::ReadToken
        };
        // The transient argument loans cover the call. The returned loan starts
        // at the continuation, not at the same event as its argument loans.
        self.advance_walk_node();
        let token = self.brand_tree.create_returned_token(
            origins,
            self.current_node,
            kind,
            addressed_record,
        );
        self.last_returned_borrow_token = Some(token);
        None
    }

    fn record_overwrite_candidate(
        &mut self,
        var: &str,
    ) {
        let Some(ty) = self.lookup_var_type(var) else {
            return;
        };
        if self.requires_drop(&ty) {
            self.overwrite_drops.insert(
                self.current_plan_id,
                vec![TypedDrop {
                    var: var.to_string(),
                    ty,
                    scope_depth: self.binding_scope_depth(var),
                    conditional: true,
                }],
            );
        }
    }

    fn binding_scope_depth(
        &self,
        var: &str,
    ) -> usize {
        if let Some(depth) = self.binding_depths.get(var) {
            return *depth;
        }
        self.scope_keys
            .iter()
            .enumerate()
            .rev()
            .find(|(_, scope)| scope.contains_key(var))
            .map(|(index, _)| index.saturating_sub(1))
            .unwrap_or_else(|| self.scope_vars.len().saturating_sub(1))
    }

    fn lookup_var_type_at_depth(
        &self,
        var: &str,
        depth: usize,
    ) -> Option<MonoType> {
        let key = self.scope_keys.get(depth + 1)?.get(var)?;
        self.type_ledger
            .get(&(*key, var.to_string()))
            .map(|poly| poly.body.clone())
    }

    fn active_drop_candidates(&self) -> Vec<TypedDrop> {
        let mut candidates = Vec::new();
        for (scope_depth, scope) in self.scope_vars.iter().enumerate().rev() {
            for var in scope {
                let Some(ty) = self.lookup_var_type_at_depth(var, scope_depth) else {
                    continue;
                };
                if self.requires_drop(&ty) {
                    candidates.push(TypedDrop {
                        var: var.clone(),
                        ty,
                        scope_depth,
                        conditional: false,
                    });
                }
            }
        }
        candidates.extend(self.loop_vars.iter().cloned());
        candidates
    }

    /// #398：字段 / 元素是否属于「可复制集合」（ValueCopy ∪ Dup）。
    ///
    /// 原语字段（Int 等）本身不属于 Dup 类型属性，但赋值即完整值复制——
    /// 对 struct 派生而言与 Dup 字段同样安全，故并入判定集（RFC-009 表
    /// 「所有字段均为 Dup」的字面执行会漏掉 `{ x: Int }`，见 #398 定案）。
    fn is_copyable_field(
        &self,
        ty: &crate::frontend::core::types::MonoType,
        depth: usize,
    ) -> bool {
        matches!(
            self.classify_mono_deep(ty, depth),
            CopySemantics::ValueCopy | CopySemantics::Dup
        )
    }

    /// #398：具名类型定义展开——`T: Type = ...` 注册在 env.types 的定义体。
    fn resolve_type_def(
        &self,
        name: &str,
    ) -> Option<crate::frontend::core::types::MonoType> {
        let env_ptr = self.env?;
        let env = unsafe { &*env_ptr };
        env.types.get(name).map(|poly| poly.body.clone())
    }

    /// #256：变量语义分类——先查账本（作用域内层优先），再查 env（顶层/函数绑定），
    /// 都查不到保守按 Move
    fn classify_var(
        &self,
        name: &str,
    ) -> CopySemantics {
        for scope in self.scope_keys.iter().rev() {
            if let Some(key) = scope.get(name) {
                if let Some(poly) = self.type_ledger.get(&(*key, name.to_string())) {
                    return self.classify_mono_deep(&poly.body, Self::MAX_COPY_DERIVE_DEPTH);
                }
            }
        }
        if let Some(env_ptr) = self.env {
            let env = unsafe { &*env_ptr };
            if let Some(poly) = env.get_var(name) {
                return self.classify_mono_deep(&poly.body, Self::MAX_COPY_DERIVE_DEPTH);
            }
        }
        if let Some(poly) = self.global_var_types.get(name) {
            return self.classify_mono_deep(&poly.body, Self::MAX_COPY_DERIVE_DEPTH);
        }
        // ref T（Arc/Rc）语法回退：账本/env 都查不到时保留 #251 的追踪结果
        if self.ref_vars.contains(name) {
            return CopySemantics::Dup;
        }
        CopySemantics::Move
    }

    /// #315：查变量的推断类型——账本（作用域内层优先）优先，再查 env；
    /// 供方法接收者签名解析定位 "Type.method" 的 Type 名
    fn lookup_var_type(
        &self,
        name: &str,
    ) -> Option<crate::frontend::core::types::MonoType> {
        for scope in self.scope_keys.iter().rev() {
            if let Some(key) = scope.get(name) {
                if let Some(poly) = self.type_ledger.get(&(*key, name.to_string())) {
                    return Some(poly.body.clone());
                }
            }
        }
        let env_ptr = self.env?;
        let env = unsafe { &*env_ptr };
        env.get_var(name)
            .or_else(|| self.global_var_types.get(name))
            .map(|p| p.body.clone())
    }

    /// 沿既有根绑定与字段路径解析值类型；模块命名空间与普通 Struct 共用。
    fn lookup_var_path_type(
        &self,
        root: &str,
        path: &[String],
    ) -> Option<MonoType> {
        let env_ptr = self.env?;
        let env = unsafe { &*env_ptr };
        let mut cur = self.lookup_var_type(root)?;
        for fname in path {
            while let MonoType::Ref { inner, .. } = &cur {
                cur = inner.as_ref().clone();
            }
            cur = match &cur {
                MonoType::Generic { name, args } if name == "Tuple" => {
                    args.get(fname.parse::<usize>().ok()?).cloned()?
                }
                _ => resolve_field(&cur, &env.types, fname)?.1,
            };
        }
        Some(cur)
    }

    /// 表达式值类型：变量/字段/解引用链沿既有根路径解析，调用结果取调用点
    /// 单态化返回类型；字段与常量元组下标可继续在这两类结果上解析。
    fn lookup_expr_value_type(
        &self,
        expr: &Expr,
    ) -> Option<MonoType> {
        if let Some((root, path)) = Self::receiver_root_and_path(expr) {
            return self.lookup_var_path_type(&root, &path);
        }
        match expr {
            Expr::Call { span, .. } => self
                .call_ownership
                .get(span)
                .and_then(|call| call.result_type.clone()),
            Expr::FieldAccess {
                expr: base, field, ..
            } => {
                let mut cur = self.lookup_expr_value_type(base)?;
                let env_ptr = self.env?;
                let env = unsafe { &*env_ptr };
                while let MonoType::Ref { inner, .. } = &cur {
                    cur = inner.as_ref().clone();
                }
                match &cur {
                    MonoType::Generic { name, args } if name == "Tuple" => {
                        Some(args.get(field.parse::<usize>().ok()?)?.clone())
                    }
                    MonoType::Generic { name, args } => {
                        let poly = env.types.get_by_identity(name)?;
                        let MonoType::Struct(structure) = &poly.body else {
                            return None;
                        };
                        let resolved = MonoType::Struct(
                            crate::frontend::core::types::mono::instantiate_struct(structure, args),
                        );
                        resolve_field(&resolved, &env.types, field).map(|(_, ty)| ty)
                    }
                    _ => resolve_field(&cur, &env.types, field).map(|(_, ty)| ty),
                }
            }
            Expr::UnOp {
                op: crate::ast::UnOp::Deref,
                expr: inner,
                ..
            } => {
                let mut ty = self.lookup_expr_value_type(inner)?;
                while let MonoType::Ref { inner, .. } = &ty {
                    ty = inner.as_ref().clone();
                }
                Some(ty)
            }
            Expr::Index {
                expr: base, index, ..
            } => {
                let Expr::Lit(crate::frontend::core::lexer::tokens::Literal::Int(i), _) =
                    index.as_ref()
                else {
                    return None;
                };
                let i = usize::try_from(*i).ok()?;
                let mut ty = self.lookup_expr_value_type(base)?;
                while let MonoType::Ref { inner, .. } = &ty {
                    ty = inner.as_ref().clone();
                }
                match &ty {
                    MonoType::Generic { name, args } if name == "Tuple" => args.get(i).cloned(),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// #315：方法调用接收者签名解析（#290 F4 路线 A 最小管道）
    ///
    /// `p.shift(...)` 的接收者藏在 func（FieldAccess）里，lookup_param_types 按
    /// "p.shift" 查 env 落空 → 全 Move 回退，&mut self 从不产生写令牌（漏报）。
    /// 这里借账本把接收者变量解析到类型名，拼 "Type.method" 查 method_bindings，
    /// 返回（接收者变量名，接收者所有权，显式实参所有权——对齐 params[1..]）。
    /// 仅处理接收者为裸变量、类型可解析为具名 Struct/TypeRef 的形态；
    /// 链式/泛型接收者/std native 方法回退原路径（#315 非目标）。
    fn method_receiver_ownership(
        &self,
        func: &Expr,
        arg_count: usize,
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
    ) -> Option<(String, Vec<String>, ParamOwnership, Vec<ParamOwnership>)> {
        let crate::ast::Expr::FieldAccess {
            expr: obj, field, ..
        } = func
        else {
            return None;
        };
        // 根变量 + 字段路径（a.b → ("a", ["b"])；裸 p → ("p", [])）。
        // 修复：此前 extract_var_name 穿透到根变量后按根类型查方法键——
        // `a.b.foo()` 会错查 "A.foo" 并把令牌打到 a（错绑定）。
        let (root, path) = Self::receiver_root_and_path(obj)?;
        let cur = self.lookup_var_path_type(&root, &path)?;
        let type_name = match &cur {
            crate::frontend::core::types::MonoType::Struct(st) => st.identity.clone(),
            crate::frontend::core::types::MonoType::TypeRef(n) => n.clone(),
            _ => return None,
        };
        let method = env.get_method_binding(type_name.bare(), field)?;
        let crate::frontend::core::types::MonoType::Fn { params, .. } = method else {
            return None;
        };
        // 接收者占 params[0]（RFC-004：Type.method 首参即接收者）。
        // 所有权语义完全跟随签名（RFC-009 默认，与自由函数实参一致）：
        // &T→ReadBorrow，&mut T→WriteBorrow，按值→Move。
        // 接口的借用接收者由接口作者显式声明 &Self（RFC-011a §3：impl 签名
        // = 接口签名经 Self↦具体类型替换，拼写与语义在接口侧定死）。
        let own_of = |ty: &crate::frontend::core::types::MonoType| match ty {
            crate::frontend::core::types::MonoType::Ref { mutable: true, .. } => {
                ParamOwnership::WriteBorrow
            }
            crate::frontend::core::types::MonoType::Ref { mutable: false, .. } => {
                ParamOwnership::ReadBorrow
            }
            _ => ParamOwnership::Move,
        };
        let recv_own = own_of(&params[0]);
        let arg_owns = params.iter().skip(1).take(arg_count).map(own_of).collect();
        Some((root.to_string(), path, recv_own, arg_owns))
    }

    /// 解析方法调用的规范方法键、接收者与返回是否为借用。
    /// 无法由接收者类型身份命中的调用返回 None，调用点据此走保守失败关闭。
    fn method_call_target(
        &self,
        func: &Expr,
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
    ) -> Option<MethodCallTarget> {
        let Expr::FieldAccess {
            expr: receiver,
            field,
            ..
        } = func
        else {
            return None;
        };
        let (root, path) = Self::receiver_root_and_path(receiver)?;
        let receiver_type = self.lookup_var_path_type(&root, &path)?;
        let base = match &receiver_type {
            MonoType::Ref { inner, .. } => inner.as_ref(),
            other => other,
        };
        let nominal = match base {
            MonoType::Struct(structure) => structure.identity.clone(),
            MonoType::TypeRef(name) => name.clone(),
            MonoType::Enum(enumeration) => enumeration.name.clone(),
            MonoType::Generic { name, .. } => name.clone(),
            _ => return None,
        };
        let key = env.import_face.method_key_for_nominal(&nominal, field)?;
        let signature = env.method_bindings.get(&key)?;
        let MonoType::Fn { return_type, .. } = signature else {
            return None;
        };
        Some(MethodCallTarget {
            summary_key: key.project(),
            receiver: receiver.as_ref().clone(),
            returns_ref: matches!(return_type.as_ref(), MonoType::Ref { .. }),
            returns_mut: matches!(return_type.as_ref(), MonoType::Ref { mutable: true, .. }),
        })
    }

    /// 接收者表达式的 (根变量, 字段路径)：`a.b` → ("a", ["b"])；
    /// 裸变量 → (name, [])；解引用透明；Index/Call 接收者回退 None
    fn receiver_root_and_path(expr: &Expr) -> Option<(String, Vec<String>)> {
        let mut path = Vec::new();
        let mut cur = expr;
        loop {
            match cur {
                Expr::Var(name, _) => {
                    let root = name.clone();
                    path.reverse();
                    return Some((root, path));
                }
                Expr::FieldAccess {
                    expr: inner,
                    field: f,
                    ..
                } => {
                    path.push(f.clone());
                    cur = inner;
                }
                Expr::UnOp {
                    op: crate::ast::UnOp::Deref,
                    expr: inner,
                    ..
                } => {
                    cur = inner;
                }
                _ => return None,
            }
        }
    }

    // ── 控制流方法（walk_expr 和 walk_stmt 共用） ──────────

    /// 循环入口也是零轮出口，回边不能用新来源替换它。
    fn walk_loop_borrows(
        &mut self,
        body: &[Stmt],
        take_value: bool,
    ) -> Vec<ProofResult> {
        let mut join = BorrowJoin::new(self, None);
        join.exits.push(BorrowExit {
            node: self.current_node,
            bindings: join.entry.clone(),
            tail: None,
        });
        let mut results = join.branch(self, body, take_value);
        if let Err(failure) = join.finish(self) {
            results.push(Err(failure));
        }
        results
    }

    /// walk_if：If 表达式/语句的控制流构建
    ///
    /// 负责 CFG 分叉（split → then/elif/else → merge）、
    /// 路径条件收集、各分支子图遍历。
    fn walk_if(
        &mut self,
        condition: &Expr,
        then_body: &[Stmt],
        else_ifs: &[(&Expr, &[Stmt])],
        else_body: Option<&[Stmt]>,
        take_value: bool,
    ) -> Vec<ProofResult> {
        let split_node = self.current_node;
        let mut results = self.walk_expr(condition);
        // #290 F1b：整个 if 结构结束后恢复进入前的路径条件
        let saved_condition = self.current_condition.clone();
        // #264：字面量常量条件 → 不可达分支不建边不遍历（消除 move 泄漏误报）。
        // 仅认字面量 Bool：不做 const_eval 传播（#262/#263 路径条件 soundness 未解决，
        // 保守起见只裁剪编译期显然不可达的分支）。
        let cond_value = Self::literal_bool(condition);

        let merge_node = self.cfg.add_node(None);
        let mut join = BorrowJoin::new(self, Some(merge_node));

        // then 分支 —— 路径条件 = condition（#265：守卫注入假设栈）
        // #312：CFG 节点存真实 ConstExpr（与 gamma 注入同一转换），供回边 SMT 查询消费
        let then_reachable = cond_value != Some(false);
        let then_start = self.cfg.add_node(Self::condition_as_const(condition));
        if then_reachable {
            self.cfg.add_edge(split_node, then_start, EdgeKind::Normal);
        }
        self.current_node = then_start;
        // #290 F1b：分支内逐语句节点继承分支守卫
        self.current_condition = Self::condition_as_const(condition);
        self.gamma.enter_scope();
        if let Some(cond) = Self::condition_as_const(condition) {
            self.gamma.inject(cond);
        }
        if then_reachable {
            results.extend(join.branch(self, then_body, take_value));
        }
        self.gamma.exit_scope();

        // elif 分支 —— 路径条件 = else_if_cond
        let mut remaining_reachable = cond_value != Some(true);
        for (else_if_cond, else_if_body) in else_ifs {
            results.extend(self.walk_expr(else_if_cond));
            let else_if_start = self.cfg.add_node(Self::condition_as_const(else_if_cond));
            let elif_reachable =
                remaining_reachable && Self::literal_bool(else_if_cond) != Some(false);
            if elif_reachable {
                self.cfg
                    .add_edge(split_node, else_if_start, EdgeKind::Normal);
            }
            self.current_node = else_if_start;
            // #290 F1b：分支内逐语句节点继承分支守卫
            self.current_condition = Self::condition_as_const(else_if_cond);
            self.gamma.enter_scope();
            if let Some(cond) = Self::condition_as_const(else_if_cond) {
                self.gamma.inject(cond);
            }
            if elif_reachable {
                results.extend(join.branch(self, else_if_body, take_value));
            }
            self.gamma.exit_scope();
            remaining_reachable =
                remaining_reachable && Self::literal_bool(else_if_cond) != Some(true);
        }

        // else 分支 —— 路径条件 = !condition
        let else_reachable = remaining_reachable;
        if let Some(else_body) = else_body {
            let else_start = self
                .cfg
                .add_node(Self::condition_as_const(condition).map(Self::negate_const));
            if else_reachable {
                self.cfg.add_edge(split_node, else_start, EdgeKind::Normal);
            }
            self.current_node = else_start;
            // #290 F1b：分支内逐语句节点继承分支守卫
            self.current_condition = Self::condition_as_const(condition).map(Self::negate_const);
            self.gamma.enter_scope();
            if let Some(cond) = Self::condition_as_const(condition) {
                self.gamma.inject(Self::negate_const(cond));
            }
            if else_reachable {
                results.extend(join.branch(self, else_body, take_value));
            }
            self.gamma.exit_scope();
        } else if remaining_reachable {
            self.current_node = split_node;
            results.extend(join.branch(self, &[], false));
        }

        if let Err(failure) = join.finish(self) {
            results.push(Err(failure));
        }
        self.current_node = merge_node;
        // #290 F1b：恢复 if 之前的路径条件
        self.current_condition = saved_condition;
        results
    }

    /// #264：字面量 Bool 条件提取（仅认 `true`/`false` 字面量，
    /// 不做 const_eval——路径条件 soundness 未解决前的保守裁剪）
    fn literal_bool(expr: &Expr) -> Option<bool> {
        match expr {
            Expr::Lit(crate::ast::Literal::Bool(b), _) => Some(*b),
            _ => None,
        }
    }

    /// walk_while：While 循环的控制流构建
    ///
    /// 负责 CFG 循环结构（head → body → back_edge → after_loop）、
    /// 路径条件收集。
    fn walk_while(
        &mut self,
        condition: &Expr,
        body: &[Stmt],
        take_value: bool,
    ) -> Vec<ProofResult> {
        // #312：循环头路径条件存真实 ConstExpr（loop_cond，回边 SMT 查询的右元）
        let head_node = self.cfg.add_node(Self::condition_as_const(condition));
        self.cfg
            .add_edge(self.current_node, head_node, EdgeKind::Normal);

        let mut results = self.walk_expr(condition);

        let body_start = self.cfg.add_node(None);
        self.cfg.add_edge(head_node, body_start, EdgeKind::Normal);
        self.current_node = body_start;
        // #290 F1b：循环体语句不继承入边条件（与 body_start 无条件一致）；
        // 守卫条件由体内 if 分支自行设置
        let saved_condition = self.current_condition.take();
        // #265：循环守卫注入假设栈（循环体路径条件 = condition）
        self.gamma.enter_scope();
        if let Some(cond) = Self::condition_as_const(condition) {
            self.gamma.inject(cond);
        }
        self.loop_depths.push(self.scope_vars.len());
        results.extend(self.walk_loop_borrows(body, take_value));
        self.loop_depths.pop();
        self.gamma.exit_scope();
        self.current_condition = saved_condition;

        // 回边：body_end → head
        self.cfg
            .add_edge(self.current_node, head_node, EdgeKind::BackEdge);

        let after_loop = self.cfg.add_node(None);
        self.cfg.add_edge(head_node, after_loop, EdgeKind::Normal);
        self.current_node = after_loop;
        results
    }

    /// walk_for：For 循环的控制流构建
    ///
    /// 迭代变量每次迭代新绑定（SPEC syntax §3.9.1「每次迭代结束后，当次迭代
    /// 创建的绑定会被销毁」），故迭代变量的 **Declare 与 Drop 都在回边之内**：
    /// Declare 落在循环体入口节点（第 2 轮起先重置状态），Drop 落在循环体最后
    /// 一条语句的边界上（每个槽仍只有一条释放事实，见 `ReleasePlan` 文档）。
    /// 逐迭代 `break` / `continue` / 提前 `return` 绕过 Drop 只泄漏、不误释放。
    ///
    /// CFG 循环结构（head → body → back_edge → after_loop）。
    fn walk_for(
        &mut self,
        var: &str,
        var_mut: bool,
        iterable: &Expr,
        body: &[Stmt],
    ) -> Vec<ProofResult> {
        let mut results = self.walk_expr(iterable);
        self.var_mutability.insert(var.to_string(), var_mut);
        self.record_binding(var);
        self.binding_depths
            .insert(var.to_string(), self.scope_vars.len());

        let head_node = self.cfg.add_node(None);
        self.cfg
            .add_edge(self.current_node, head_node, EdgeKind::Normal);

        let body_start = self.cfg.add_node(None);
        self.cfg.add_edge(head_node, body_start, EdgeKind::Normal);
        self.current_node = body_start;
        // 每次迭代是新绑定：Declare 必须逐迭代执行，否则第 2 轮起数据流把
        // 迭代变量当成已 Moved/Dropped（体内重新绑定后的读会误报 E2014/E2020）。
        self.push_var_op(VarOp::Declare {
            var: var.to_string(),
            scope_depth: 0,
        });
        let loop_depth = self.scope_vars.len();
        self.set_last_var_op_depth(loop_depth);
        let has_loop_var = self
            .lookup_var_type(var)
            .filter(|ty| self.requires_drop(ty))
            .map(|ty| {
                self.loop_vars.push(TypedDrop {
                    var: var.to_string(),
                    ty,
                    scope_depth: loop_depth,
                    conditional: true,
                });
            })
            .is_some();
        self.loop_depths.push(loop_depth);
        // #290 F1b：循环体语句不继承入边条件（与 body_start 无条件一致）
        let saved_condition = self.current_condition.take();
        results.extend(self.walk_loop_borrows(body, false));
        self.loop_depths.pop();
        if has_loop_var {
            self.loop_vars.pop();
        }
        self.current_condition = saved_condition;

        // 迭代变量的释放边界 = 当次迭代的末尾（§3.9.1）。空循环体没有语句
        // 边界可挂，退回 For 语句自身的边界（IR 在循环出口发射，释放最后
        // 一次绑定；此前各轮的旧值本就无人释放——槽覆写不释放是另一条事实）。
        self.push_var_op(VarOp::Drop {
            var: var.to_string(),
            scope_depth: 0,
            plan_id: body
                .last()
                .map_or(self.current_plan_id, |stmt| stmt.plan_id),
        });
        self.set_last_var_op_depth(loop_depth);
        if let Some(ty) = self.lookup_var_type(var) {
            self.drop_type_facts.insert(
                (
                    body.last()
                        .map_or(self.current_plan_id, |stmt| stmt.plan_id),
                    loop_depth,
                    var.to_string(),
                ),
                ty,
            );
        }

        self.cfg
            .add_edge(self.current_node, head_node, EdgeKind::BackEdge);

        let after_loop = self.cfg.add_node(None);
        self.cfg.add_edge(head_node, after_loop, EdgeKind::Normal);
        self.current_node = after_loop;
        results
    }

    fn walk_expr(
        &mut self,
        expr: &Expr,
    ) -> Vec<ProofResult> {
        self.walk_expr_in(expr, false)
    }

    /// 只有值位置才接管尾值。沿现有 CFG 走查传递该事实，不重复扫描分支。
    fn walk_expr_in(
        &mut self,
        expr: &Expr,
        take_value: bool,
    ) -> Vec<ProofResult> {
        self.last_returned_borrow_token = None;
        self.current_span = Self::expr_span(expr);
        let result = match expr {
            Expr::Var(name, _) => {
                let mut results = Vec::new();
                let check = self.check_var_read(name, self.current_span);
                if !check.is_proved() {
                    results.push(check);
                }
                // spawn 体内使用 ref 变量 → 标记逃逸
                if self.inside_spawn && self.ref_vars.contains(name) {
                    self.escaped_refs.insert(name.clone());
                    self.current_spawn_refs.insert(name.clone());
                }
                self.add_consumer_for_var(name);
                if take_value {
                    self.take_binding_value(name, Self::expr_span(expr), false);
                    self.last_returned_borrow_token = self
                        .ref_bindings
                        .get(name)
                        .filter(|id| {
                            self.brand_tree
                                .get(id)
                                .is_some_and(|node| node.returned_borrow)
                        })
                        .cloned();
                }
                results
            }

            Expr::Borrow { mutable, expr, .. } => {
                // #290 F2：&mut 的取址走遍不注册消费者——写节点被挂到既有读令牌
                // 的消费者集会让反向 BFS 自我播种（读令牌"消费"于写点 → 恒 unsafe，
                // R5c 形态）。与 Call 臂 WriteBorrow 实参的压制同机制。
                if *mutable {
                    self.write_borrow_arg_depth += 1;
                }
                let mut results = self.walk_expr(expr);
                if *mutable {
                    self.write_borrow_arg_depth -= 1;
                }
                if let Some(var_name) = Self::extract_var_name(expr) {
                    // 变量本身被"使用"——检查 Move/Drop 状态
                    let check = self.check_var_read(&var_name, self.current_span);
                    if !check.is_proved() {
                        results.push(check);
                    }
                    // #290 F2：可变借用点不在既有令牌上登记消费者——读令牌的活性
                    // 由自身区间判定（后置使用经反向 BFS 抵达写点才冲突），此处
                    // 登记等于把写点伪造成读令牌的使用点，回溯误报复活。
                    if !*mutable {
                        self.add_consumer_for_var(&var_name);
                    }

                    // 可变性检查：&mut 要求变量声明为 mut
                    if *mutable {
                        let is_mut = self.var_mutability.get(&var_name).copied().unwrap_or(true)
                            || matches!(
                                self.lookup_var_type(&var_name),
                                Some(MonoType::Ref { mutable: true, .. })
                            );
                        if !is_mut {
                            results.push(emit_mut_predicate(&var_name, false, self.current_span));
                            return results; // 不创建 WriteToken，避免级联误报
                        }
                    }

                    // #315：借用表达式默认瞬态（调用实参等未绑定形态随语句释放，
                    // §12.4）；Assign 绑定到引用变量时经 set_transient(false)
                    // 转 var 绑定（活到作用域结束，D5 裁决）
                    let token = if *mutable {
                        self.brand_tree.create_write_token(
                            var_name.clone(),
                            self.current_node,
                            true,
                        )
                    } else {
                        self.brand_tree
                            .create_read_token(var_name.clone(), self.current_node, true)
                    };
                    if let Some((_, path)) = self.owner_projection(expr) {
                        self.brand_tree.set_path(&token, path);
                    }
                    self.brand_tree.add_consumer(&token, self.current_node);
                    // #290 F1：可变借用的创建是对同源**写类**既有令牌的竞争声明
                    //（var 绑定的写令牌活到作用域结束），把创建节点登记进它们的
                    // 消费者，写-写冲突才有活性可判。读类令牌不登记——读不延长
                    // 写令牌活性，也不被新写反向延长（读靠自身区间判定，R2 修复点）。
                    if *mutable {
                        let write_conflicts: Vec<BrandId> = self
                            .brand_tree
                            .conflicting_with(&token)
                            .into_iter()
                            .filter(|id| {
                                self.brand_tree.get(id).is_some_and(|n| {
                                    // #315：瞬态写令牌（调用实参）已随调用释放，
                                    // 不参与竞争声明，登记只会伪造其活性
                                    n.kind.is_write() && !n.transient
                                })
                            })
                            .cloned()
                            .collect();
                        for c in &write_conflicts {
                            self.brand_tree.add_consumer(c, self.current_node);
                        }
                    }
                    // #312：记录本 Borrow 创建的令牌，Assign 臂将其绑到目标变量
                    //（view = &p → ref_bindings[view] = token），供 add_consumer_for_var 解析
                    self.last_created_token = Some(token.clone());

                    // 检查品牌树中是否已有冲突令牌，有则送入反向 BFS 验证
                    if !self.brand_tree.conflicting_with(&token).is_empty() {
                        self.pending_writes.push(PendingWrite {
                            token: token.clone(),
                            node_idx: self.current_node,
                            span: self.current_span,
                        });
                    }
                }
                results
            }

            Expr::FieldAccess {
                expr: inner, field, ..
            } => {
                let previous_field_base = self.record_borrow_field_base.replace(inner.span());
                let results = self.walk_expr(inner);
                self.record_borrow_field_base = previous_field_base;
                if take_value {
                    self.record_field_access_dup_site(expr, Self::expr_span(expr));
                }
                if let Some(var_name) = Self::extract_var_name(inner) {
                    self.add_consumer_for_var(&var_name);
                    let parent_ids: Vec<BrandId> = self
                        .brand_tree
                        .root_tokens()
                        .iter()
                        .filter(|id| {
                            self.brand_tree
                                .get(id)
                                .is_some_and(|n| n.has_owner(&var_name))
                        })
                        .map(|id| (*id).clone())
                        .collect();
                    let path = self.owner_projection(expr).map(|(_, path)| path);
                    for parent_id in &parent_ids {
                        if let Some(id) =
                            self.brand_tree
                                .derive_field(parent_id, field, self.current_node)
                        {
                            if let Some(path) = &path {
                                self.brand_tree.set_path(&id, path.clone());
                            }
                        }
                    }
                }
                results
            }

            // Assign 需检查目标变量可变性（仅对已声明变量的重赋值）
            // 注：保持 walk left→right 顺序以兼容现有 var_state 时序
            Expr::BinOp {
                op, left, right, ..
            } => {
                if *op == crate::ast::BinOp::Assign {
                    // #257：表达式层赋值同样拒绝 Linear（&mut）令牌复制
                    if let Expr::Var(src_name, source_span) = right.as_ref() {
                        let semantics = self.classify_var(src_name);
                        if semantics == CopySemantics::Linear {
                            let mut r = vec![Self::linear_copy_error(src_name, self.current_span)];
                            r.extend(self.walk_expr(right));
                            return r;
                        }
                        if semantics == CopySemantics::Dup {
                            self.record_dup_site(src_name, *source_span);
                        }
                    } else if matches!(right.as_ref(), Expr::FieldAccess { .. }) {
                        self.record_field_access_dup_site(right, Self::expr_span(right));
                    } else if let Expr::Index {
                        expr: base,
                        index,
                        span,
                    } = right.as_ref()
                    {
                        self.record_index_dup_site(base, index, *span);
                    }
                    if let Expr::Var(name, _) = left.as_ref() {
                        // 仅在变量已存在且已记录可变性时检查（重赋值场景）
                        if let Some(&is_mut) = self.var_mutability.get(name) {
                            let mut r = self.walk_expr(left);
                            self.last_created_token = None;
                            r.extend(self.walk_expr(right));
                            // #312：x = &y 重赋值 → 重新绑定引用令牌（&x 解析为 Borrow）
                            if matches!(right.as_ref(), Expr::Borrow { .. }) {
                                if let Some(tok) = self.last_created_token.take() {
                                    // var 绑定：令牌活到作用域结束，撤销瞬态
                                    self.brand_tree.set_transient(&tok, false);
                                    self.ref_bindings.insert(name.clone(), tok);
                                }
                            }
                            if !is_mut {
                                r.push(emit_mut_predicate(name, false, self.current_span));
                            }
                            self.add_consumer_for_var(name);
                            // ref 属性传播：x = ref_var → x 也是 ref 变量（spawn/Arc 机制）
                            if let Expr::Var(src_name, _) = right.as_ref() {
                                if self.ref_vars.contains(src_name) {
                                    self.ref_vars.insert(name.clone());
                                }
                            }
                            r
                        } else {
                            // 变量未在 var_mutability 中 → 首次声明（非 StmtKind::Var 路径）
                            let mut r = self.walk_expr(right);
                            // #312：view = &p 形式（Expr 赋值首声明）——捕获新建令牌
                            // 绑定到目标变量，使透过引用的使用（view.x）能注册消费者
                            //（&x 解析为 Expr::Borrow；Expr::Ref 是 `ref` 关键字，不建令牌）
                            if matches!(right.as_ref(), Expr::Borrow { .. }) {
                                if let Some(tok) = self.last_created_token.take() {
                                    // var 绑定：令牌活到作用域结束，撤销瞬态
                                    self.brand_tree.set_transient(&tok, false);
                                    self.ref_bindings.insert(name.clone(), tok);
                                }
                            }
                            r.extend(self.walk_expr(left));
                            self.push_var_op(VarOp::Declare {
                                var: name.clone(),
                                scope_depth: 0,
                            });
                            self.var_mutability.insert(name.clone(), false);
                            if let Some(scope) = self.scope_vars.last_mut() {
                                scope.push(name.clone());
                            }
                            // ref 属性传播（spawn/Arc 机制）
                            if let Expr::Var(src_name, _) = right.as_ref() {
                                if self.ref_vars.contains(src_name) {
                                    self.ref_vars.insert(name.clone());
                                }
                            }
                            r
                        }
                    } else {
                        let mut r = self.walk_expr(left);
                        r.extend(self.walk_expr(right));
                        r
                    }
                } else {
                    let mut r = self.walk_expr(left);
                    r.extend(self.walk_expr(right));
                    r
                }
            }
            Expr::UnOp {
                op: crate::ast::UnOp::Deref,
                expr,
                span,
            } => {
                let mut results = Vec::new();
                if !self.inside_unsafe {
                    results.push(Err(ProofFailure::Disproved(
                        super::super::proof::verdict::DisproofModel {
                            kind: super::super::proof::verdict::DisproofKind::UnsafeViolation,
                            assignments: vec![],
                            constraint: "deref outside unsafe block".to_string(),
                            span: Some(*span),
                            predicate_span: None,
                        },
                    )));
                }
                results.extend(self.walk_expr(expr));
                results
            }
            Expr::UnOp { expr: inner, .. } => self.walk_expr(inner),
            Expr::Cast { expr: inner, .. } => self.walk_expr(inner),
            Expr::Index {
                expr: base,
                index,
                span,
            } => {
                let mut r = self.walk_expr(base);
                r.extend(self.walk_expr(index));
                if take_value {
                    self.record_index_dup_site(base, index, *span);
                }
                r
            }
            Expr::Tuple(elements, _) => elements
                .iter()
                .flat_map(|item| self.walk_expr_in(item, true))
                .collect(),
            Expr::List(elements, _) => elements
                .iter()
                .flat_map(|item| self.walk_expr(item))
                .collect(),
            Expr::Try { expr: inner, span } => {
                let results = self.walk_expr(inner);
                self.record_early_drop_candidates(*span);
                results
            }
            Expr::Call {
                func,
                args,
                named_args,
                span: call_span,
                ..
            } => {
                let mut results = Vec::new();
                // 确定调用目标名（用于查签名和捕获）
                let func_name = Self::extract_call_path(func);
                // #335 G3 类型信息流接口：优先消费推断层的调用点所有权解析表
                //（按单态化结果解析，覆盖一等函数/未知目标的 TypeVar 失明问题）
                let table_entry = self.call_ownership.get(call_span).map(|co| {
                    use crate::frontend::core::sema::inference::call_ownership::ParamOwnership as TableOwnership;
                    co.args
                        .iter()
                        .map(|o| match o {
                            TableOwnership::Move => ParamOwnership::Move,
                            TableOwnership::ReadBorrow => ParamOwnership::ReadBorrow,
                            TableOwnership::WriteBorrow => ParamOwnership::WriteBorrow,
                        })
                        .collect::<Vec<ParamOwnership>>()
                });
                // 查询函数的参数签名（未知函数回退为全 Move）
                let env: &crate::frontend::core::sema::environment::TypeEnvironment =
                    unsafe { &*self.env.unwrap() };
                // #315：方法调用（func = FieldAccess）接收者签名解析。命中时接收者
                // 走与自由函数 &mut 实参同款管线（活性检查 + 借用令牌 + 冲突登记），
                // 显式实参对齐方法签名 params[1..]；未命中（链式/泛型/std native）
                // 回退原路径。无条件计算——裸变量接收者的写令牌由本路径应用，
                // 不受调用点所有权表命中与否影响。
                let receiver_span = match func.as_ref() {
                    Expr::FieldAccess { expr, .. } => Self::expr_span(expr),
                    _ => Self::expr_span(func),
                };
                let method_sig = self.method_receiver_ownership(func, args.len(), env);
                if let Some((root, field_path, recv_own, _arg_owns)) = &method_sig {
                    let is_write = matches!(recv_own, ParamOwnership::WriteBorrow);
                    // 同 #312：&mut 接收者遍历期间压制消费者注册，避免写节点
                    // 被挂成既有读令牌的消费者后反向 BFS 自我标记恒 unsafe
                    if is_write {
                        self.write_borrow_arg_depth += 1;
                    }
                    results.extend(self.walk_expr(func));
                    if is_write {
                        self.write_borrow_arg_depth -= 1;
                    }
                    if field_path.is_empty() {
                        // 裸变量接收者：既有路径（读检查 + 消费者 + 所有权应用）
                        let check = self.check_var_read(root, self.current_span);
                        if !check.is_proved() {
                            results.push(check);
                        }
                        if !is_write {
                            self.add_consumer_for_var(root);
                        }
                        self.apply_param_ownership(root, recv_own, receiver_span);
                    } else {
                        // 链式接收者（a.b.foo()）：镜像字段写令牌语义——
                        // ref 绑定则登记消费者延长既有令牌；否则建瞬态根令牌
                        // + 冲突登记（顺序链式调用不互斥；写令牌只与活跃借用冲突）。
                        // 读借用链由 walk_expr 的 derive_field 读子令牌覆盖
                        if let Some(bound) = self.ref_bindings.get(root).cloned() {
                            self.brand_tree.add_consumer(&bound, self.current_node);
                        } else if is_write {
                            let token = self.brand_tree.create_write_token(
                                root.clone(),
                                self.current_node,
                                true,
                            );
                            self.brand_tree.add_consumer(&token, self.current_node);
                            if !self.brand_tree.conflicting_with(&token).is_empty() {
                                self.pending_writes.push(PendingWrite {
                                    token,
                                    node_idx: self.current_node,
                                    span: self.current_span,
                                });
                            }
                        }
                    }
                } else {
                    results.extend(self.walk_expr(func));
                }
                let param_types = match table_entry {
                    Some(owns) => owns,
                    None => match &method_sig {
                        Some((_, _, _, arg_owns)) => arg_owns.clone(),
                        None => func_name
                            .as_ref()
                            .map(|n| self.lookup_param_types(n, args.len(), env))
                            .unwrap_or_else(|| vec![ParamOwnership::Move; args.len()]),
                    },
                };
                if named_args.is_empty() {
                    if let Expr::Var(callee, _) = func.as_ref() {
                        let is_local_binding = self
                            .scope_keys
                            .iter()
                            .rev()
                            .any(|scope| scope.contains_key(callee));
                        if !is_local_binding {
                            if let Some((param_count, returned)) =
                                self.returned_move_params.get(callee).cloned()
                            {
                                if args.len() == param_count && !returned.is_empty() {
                                    self.returned_param_args
                                        .insert(*call_span, returned.into_iter().collect());
                                }
                            }
                        }
                    }
                }
                // 和类型应用（`Result(Json, Error)`）：实参整体是类型实参，
                // 同 #361 理由不参与 Move 分析——Error 类型族与 sum_types 里
                // 的用户和类型不在 env.types/generic_type_defs，逐实参判定漏网
                let sum_type_application = match func.as_ref() {
                    Expr::Var(n, _) => env.has_sum_type(n),
                    _ => false,
                };
                // 处理显式参数
                for (i, arg) in args.iter().enumerate() {
                    if sum_type_application {
                        continue;
                    }
                    // 类型实参不是值：`M(Int, Int)` 里的 `Int` 是类型名而非变量引用，
                    // 不参与 Move/借用分析。若当值走，同一类型名出现两次即报
                    // E2014「'Int' has been moved」（#361）——泛型构造实参位
                    // （`T: Type`）接受的实参在语法上是 Var 形态，但语义上是类型。
                    if self.is_type_argument(arg) {
                        continue;
                    }
                    let ownership = param_types.get(i).unwrap_or(&ParamOwnership::Move);
                    let is_write_borrow = matches!(ownership, ParamOwnership::WriteBorrow);
                    // #312：WriteBorrow 实参遍历期间压制消费者注册——Var 臂的
                    // add_consumer_for_var 会把写节点注册成现有读令牌的消费者，
                    // 反向 BFS 以写节点为种子自我标记恒 unsafe，路径条件切断全部失效
                    if is_write_borrow {
                        self.write_borrow_arg_depth += 1;
                    }
                    let takes_tail =
                        matches!(ownership, ParamOwnership::Move) && !matches!(arg, Expr::Var(..));
                    results.extend(self.walk_expr_in(arg, takes_tail));
                    if is_write_borrow {
                        self.write_borrow_arg_depth -= 1;
                    }
                    if let Expr::Var(name, _) = arg {
                        let check = self.check_var_read(name, self.current_span);
                        if !check.is_proved() {
                            results.push(check);
                        }
                        if !is_write_borrow {
                            self.add_consumer_for_var(name);
                        }
                        self.apply_param_ownership(name, ownership, Self::expr_span(arg));
                    }
                }
                // 实参的借用来源不等于被调函数的返回来源。
                self.last_returned_borrow_token = None;
                let method_call = self.method_call_target(func, env);
                if let Some(failure) = self.bind_call_returned_borrow(
                    func_name.as_deref(),
                    args,
                    named_args,
                    *call_span,
                    method_call.as_ref(),
                ) {
                    results.push(failure);
                }
                results
            }
            Expr::Return(Some(inner), _) => {
                let results = self.walk_expr_in(inner, true);
                self.record_return_drop_candidates();
                results
            }
            Expr::Return(None, _) => {
                self.record_return_drop_candidates();
                vec![]
            }

            Expr::Break(span) | Expr::Continue(span) => {
                self.record_loop_exit_drop_candidates(*span);
                vec![]
            }

            // Block：直接遍历内部语句
            Expr::Block(block) => self.walk_stmts(&block.stmts, take_value),

            Expr::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                let else_ifs: Vec<(&Expr, &[Stmt])> = else_if_branches
                    .iter()
                    .map(|(cond, body)| (cond.as_ref(), body.stmts.as_slice()))
                    .collect();
                let else_body = else_branch.as_ref().map(|b| b.stmts.as_slice());
                self.walk_if(
                    condition,
                    &then_branch.stmts,
                    &else_ifs,
                    else_body,
                    take_value,
                )
            }

            Expr::While {
                condition, body, ..
            } => self.walk_while(condition, &body.stmts, take_value),

            Expr::For {
                var,
                var_mut,
                iterable,
                body,
                ..
            } => self.walk_for(var, *var_mut, iterable, &body.stmts),

            Expr::Spawn { body, .. } => {
                let was_spawn = self.inside_spawn;
                self.inside_spawn = true;

                let prev_spawn_refs = std::mem::take(&mut self.current_spawn_refs);

                let results = self.walk_stmts(&body.stmts, false);

                // 构建 ref 依赖图
                let spawn_refs = std::mem::take(&mut self.current_spawn_refs);
                for ref_a in &spawn_refs {
                    for ref_b in &spawn_refs {
                        if ref_a != ref_b && self.ref_holds_ref(ref_a, ref_b) {
                            self.spawn_ref_graph
                                .entry(ref_a.clone())
                                .or_default()
                                .insert(ref_b.clone());
                        }
                    }
                }

                self.current_spawn_refs = prev_spawn_refs;
                self.inside_spawn = was_spawn;
                results
            }

            Expr::SpawnFor { body, .. } => {
                let was_spawn = self.inside_spawn;
                self.inside_spawn = true;
                let results = self.walk_stmts(&body.stmts, false);
                self.inside_spawn = was_spawn;
                results
            }

            Expr::Unsafe { body, .. } => {
                let was_unsafe = self.inside_unsafe;
                self.inside_unsafe = true;
                let results = self.walk_stmts(&body.stmts, take_value);
                self.inside_unsafe = was_unsafe;
                results
            }

            Expr::Ref { expr, .. } => {
                if self.inside_spawn {
                    if let Some(name) = Self::extract_var_name(expr) {
                        self.current_spawn_refs.insert(name);
                    }
                }
                // 继续处理子表达式
                self.walk_expr(expr)
            }

            // These expression forms do not yet have precise frame-loan tracking.
            Expr::Lambda { .. }
            | Expr::Match { .. }
            | Expr::ListComp { .. }
            | Expr::FString { .. }
            | Expr::Dict(..)
            | Expr::In { .. }
                if self
                    .ref_bindings
                    .keys()
                    .any(|name| self.has_addressed_record(name)) =>
            {
                vec![unproven_provenance(
                    "cannot verify the materialized record borrow in this expression",
                    expr.span(),
                )]
            }
            _ => vec![],
        };
        if !matches!(
            expr,
            Expr::Call { .. }
                | Expr::Var(..)
                | Expr::If { .. }
                | Expr::Block(..)
                | Expr::While { .. }
                | Expr::Unsafe { .. }
        ) {
            self.last_returned_borrow_token = None;
        }
        result
    }

    fn walk_stmt(
        &mut self,
        stmt: &Stmt,
        take_value: bool,
    ) -> Vec<ProofResult> {
        self.current_span = stmt.span;
        // 账本键与推断层对齐：当前语句的 span offset（#256）
        let outer_key = std::mem::replace(&mut self.cur_stmt_key, stmt.span.start.offset);
        // PlanId 键控：本语句的释放计划身份——嵌套语句走完后恢复外层身份，
        // 使「释放边界归属最近一层语句」与「子结构走完回到父语句」两件事一致
        let saved_plan_id = self.current_plan_id;
        self.current_plan_id = stmt.plan_id;
        self.last_returned_borrow_token = None;
        let result = self.walk_stmt_inner(stmt, take_value);
        self.current_plan_id = saved_plan_id;
        self.cur_stmt_key = outer_key;
        result
    }

    fn walk_stmt_inner(
        &mut self,
        stmt: &Stmt,
        take_value: bool,
    ) -> Vec<ProofResult> {
        match &stmt.kind {
            StmtKind::Expr(expr) => self.walk_expr_in(expr, take_value),

            StmtKind::Assign {
                target,
                value,
                is_mut,
                ..
            } => {
                use crate::ast::Expr;
                let name = match target.as_ref() {
                    Expr::Var(n, _) => n.clone(),
                    // 非变量目标（字段写入 `m.x = v`、解构等）：仍须遍历 target 与
                    // value，让内部变量的 Move/Drop 状态被检查（#257：此前直接
                    // 返回导致已 move 的 `&mut` 令牌可经字段写入继续使用）。
                    _ => {
                        let mut results = self.walk_expr(target);
                        if let Some(v) = value.as_deref() {
                            results.extend(self.walk_expr(v));
                        }
                        // #290 F3：字段写创建 WriteToken（RFC-009 §2.7 同源
                        // WriteToken 与派生 ReadToken 不能同时活跃）。此前字段写
                        // 从不建令牌，派生读-写冲突静默放行（R1）。
                        // 经 ref 绑定的目标（w.x = v，w = &mut p）不建新令牌——
                        // 写经由 w 绑定的既有令牌，登记消费者延长其活性。
                        if let Expr::FieldAccess { expr: inner, .. } = target.as_ref() {
                            if let Some(root) = Self::extract_var_name(inner) {
                                if let Some(bound) = self.ref_bindings.get(&root).cloned() {
                                    self.brand_tree.add_consumer(&bound, self.current_node);
                                } else {
                                    let token = self.brand_tree.create_write_token(
                                        root.clone(),
                                        self.current_node,
                                        true,
                                    );
                                    if let Some((_, path)) = self.owner_projection(target) {
                                        self.brand_tree.set_path(&token, path);
                                    }
                                    self.brand_tree.add_consumer(&token, self.current_node);
                                    // 字段写令牌是瞬态的（不绑定变量，活在本节点）：
                                    // 不做写类竞争声明（那是 var 绑定令牌的语义），
                                    // 顺序字段写 q.x = 5; q.y = 7 不构成冲突。
                                    if !self.brand_tree.conflicting_with(&token).is_empty() {
                                        self.pending_writes.push(PendingWrite {
                                            token,
                                            node_idx: self.current_node,
                                            span: Self::expr_span(target),
                                        });
                                    }
                                }
                            }
                        }
                        return results;
                    }
                };
                // #264：is_new 判断用作用域账本——必须在 record_binding 之前查
                //（record_binding 会把 name 插入当前作用域，先查才能区分首声明/重绑定）
                let is_new = !self.scope_keys.iter().any(|m| m.contains_key(&name));
                if !is_new {
                    self.record_owner_invalidation(&name, AccessPath::root(), stmt.span);
                    self.record_overwrite_candidate(&name);
                }
                self.record_binding(&name);
                let initializer = value.as_deref();
                if is_new && matches!(initializer, Some(Expr::While { .. })) {
                    self.record_overwrite_candidate(&name);
                }
                let mut results = Vec::new();
                self.push_var_op(VarOp::Declare {
                    var: name.clone(),
                    scope_depth: 0,
                });
                if !is_new {
                    let depth = self.binding_scope_depth(&name);
                    self.set_last_var_op_depth(depth);
                }
                self.var_mutability.insert(name.clone(), *is_mut);
                if is_new {
                    if let Some(scope) = self.scope_vars.last_mut() {
                        scope.push(name.clone());
                    }
                }
                if let Some(Expr::BinOp {
                    op: crate::ast::BinOp::Assign,
                    left,
                    right,
                    ..
                }) = initializer
                {
                    if let Expr::FieldAccess {
                        expr: inner, field, ..
                    } = left.as_ref()
                    {
                        if let Some(var_name) = Self::extract_var_name(inner) {
                            if let Expr::Var(assigned_name, _) = right.as_ref() {
                                self.field_assignments.push((
                                    var_name,
                                    field.clone(),
                                    assigned_name.clone(),
                                ));
                            }
                        }
                    }
                }
                if let Some(init) = initializer {
                    if matches!(init, Expr::Ref { .. }) {
                        self.ref_vars.insert(name.clone());
                    }
                }
                if let Some(init) = initializer {
                    if let Expr::BinOp {
                        op: crate::ast::BinOp::Assign,
                        left,
                        right,
                        ..
                    } = init
                    {
                        if let Expr::Var(assigned_name, _) = left.as_ref() {
                            if assigned_name == &name {
                                results.extend(self.walk_expr(right));
                                return results;
                            }
                        }
                    }
                    // #312：清空上次残留，walk 后若初值是 `&x`（Borrow）则捕获新建令牌
                    self.last_created_token = None;
                    self.last_returned_borrow_token = None;
                    let previous_initializer = std::mem::replace(
                        &mut self.record_borrow_initializer,
                        (is_new && matches!(init, Expr::Call { .. })).then_some(init.span()),
                    );
                    results.extend(self.walk_expr_in(init, !matches!(init, Expr::Var(..))));
                    self.record_borrow_initializer = previous_initializer;
                    if matches!(init, Expr::Borrow { .. }) {
                        if let Some(tok) = self.last_created_token.take() {
                            // var 绑定：令牌活到作用域结束，撤销瞬态
                            self.brand_tree.set_transient(&tok, false);
                            self.ref_bindings.insert(name.clone(), tok);
                        }
                    }
                    if let Some(tok) = self.last_returned_borrow_token.take() {
                        self.ref_bindings.insert(name.clone(), tok);
                    }
                    if let Expr::Var(src_name, _) = init {
                        if let Some(source) = self.ref_bindings.get(src_name).cloned() {
                            self.ref_bindings.insert(name.clone(), source);
                        }
                        // #256/#257：类型驱动的复制语义（SPEC §11.2）
                        match self.classify_var(src_name) {
                            CopySemantics::Linear => {
                                results.push(Self::linear_copy_error(src_name, self.current_span));
                                return results;
                            }
                            _ => self.take_binding_value(src_name, Self::expr_span(init), false),
                        }
                        // ref 属性传播（spawn/Arc 机制）
                        if self.ref_vars.contains(src_name) {
                            self.ref_vars.insert(name.clone());
                        }
                    }
                }
                self.push_var_op(VarOp::Declare {
                    var: name.clone(),
                    scope_depth: 0,
                });
                if !is_new {
                    let depth = self.binding_scope_depth(&name);
                    self.set_last_var_op_depth(depth);
                }
                // Lambda 的函数体在独立值上下文中检查；块初始化器已由 walk_expr_in 处理。
                if let Some(Expr::Lambda { params, body, .. }) = initializer {
                    if !body.stmts.is_empty() {
                        for param in params {
                            self.push_var_op(VarOp::Declare {
                                var: param.name.clone(),
                                scope_depth: 0,
                            });
                            self.var_mutability.insert(param.name.clone(), param.is_mut);
                            self.record_binding(&param.name);
                        }
                        let previous = std::mem::replace(&mut self.inside_nested_lambda, true);
                        results.extend(self.walk_stmts(&body.stmts, true));
                        self.inside_nested_lambda = previous;
                    }
                }
                results
            }

            StmtKind::Return(Some(expr)) => {
                let results = self.walk_expr_in(expr, true);
                self.record_return_drop_candidates();
                results
            }
            StmtKind::Return(None) => {
                self.record_return_drop_candidates();
                vec![]
            }

            StmtKind::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => {
                let else_ifs: Vec<(&Expr, &[Stmt])> = else_if_branches
                    .iter()
                    .map(|(cond, body)| (cond.as_ref(), body.stmts.as_slice()))
                    .collect();
                let else_body = else_branch.as_ref().map(|b| b.stmts.as_slice());
                self.walk_if(
                    condition,
                    &then_branch.stmts,
                    &else_ifs,
                    else_body,
                    take_value,
                )
            }

            StmtKind::For {
                var,
                var_mut,
                iterable,
                body,
                ..
            } => self.walk_for(var, *var_mut, iterable, &body.stmts),

            _ => vec![],
        }
    }

    fn advance_walk_node(&mut self) {
        let next = self.cfg.add_node(self.current_condition.clone());
        self.cfg.add_edge(self.current_node, next, EdgeKind::Normal);
        self.current_node = next;
    }

    fn walk_stmts(
        &mut self,
        stmts: &[Stmt],
        take_value: bool,
    ) -> Vec<ProofResult> {
        self.scope_vars.push(Vec::new());
        self.scope_keys.push(HashMap::new());
        let mut results = Vec::new();
        for (index, stmt) in stmts.iter().enumerate() {
            // #290 F1b：语句级 CFG——每条语句独占节点并链接前驱。此前直线语句
            // 全部挤在分支骨架的同一节点上，令牌出生/消费的语句顺序对活性不可见：
            // 同节点内"先写后读"与"先读后写"无法区分（R2 直线回溯误报的根源）。
            // 节点继承 current_condition（守卫写 #312 的 SMT 切断依赖它）。
            self.advance_walk_node();
            results.extend(self.walk_stmt(stmt, take_value && index + 1 == stmts.len()));
        }
        // 作用域退出：将本作用域内声明且仍 Alive 的变量标记为 Dropped
        // #264：判定延迟到数据流分析（Drop op 在分析时检查状态）；
        // scope_drops（release plan 用）也由分析阶段收集。
        //
        // PlanId 键控：作用域退出的释放边界归属**本作用域最后一条语句**——
        // IR 生成在每条语句生成完即消费该语句的计划条目（函数体循环 / 块循环 /
        // 尾语句路径同款），故作用域退出的 Drop 落在最后一个语句边界上，
        // 产出与消费逐语句对齐（不再是「作用域退出时 current_span 恰好等于
        // 某条语句 span」的位置巧合）。
        let exit_plan_id = stmts.last().map_or(PlanId::UNPLANNED, |stmt| stmt.plan_id);
        if let Some(scope) = self.scope_vars.pop() {
            let scope_depth = self.scope_vars.len();
            for var in &scope {
                if let Some(ty) = self.lookup_var_type(var) {
                    self.drop_type_facts
                        .insert((exit_plan_id, scope_depth, var.clone()), ty);
                }
                self.push_var_op(VarOp::Drop {
                    var: var.clone(),
                    scope_depth: 0,
                    plan_id: exit_plan_id,
                });
                self.set_last_var_op_depth(scope_depth);
            }
            if !scope.is_empty()
                && self.brand_tree.nodes.values().any(|node| {
                    node.returned_borrow
                        && node
                            .origins
                            .iter()
                            .any(|(owner, path)| path.0.is_empty() && scope.contains(owner))
                })
            {
                self.advance_walk_node();
                let exit_span = stmts.last().map_or(self.current_span, |stmt| stmt.span);
                for var in &scope {
                    self.record_owner_invalidation(var, AccessPath::root(), exit_span);
                }
            }
        }
        self.scope_keys.pop();
        results
    }

    /// 检查 ref_a 是否持有 ref_b 的引用（通过检查字段赋值）
    fn ref_holds_ref(
        &self,
        ref_a: &str,
        ref_b: &str,
    ) -> bool {
        // 检查是否有 ref_a.field = ref_b 的赋值
        self.field_assignments
            .iter()
            .any(|(var, _, assigned)| var == ref_a && assigned == ref_b)
    }

    /// 检测 spawn ref 循环（DFS）
    fn detect_spawn_cycle(&self) -> Option<String> {
        let mut visited = HashSet::new();
        let mut recursion_stack = HashSet::new();
        let mut path = Vec::new();

        for node in self.spawn_ref_graph.keys() {
            if !visited.contains(node)
                && self.detect_cycle_dfs(node, &mut visited, &mut recursion_stack, &mut path)
            {
                return Some(path.join(" -> "));
            }
        }
        None
    }

    /// DFS 检测循环
    fn detect_cycle_dfs(
        &self,
        node: &str,
        visited: &mut HashSet<String>,
        recursion_stack: &mut HashSet<String>,
        path: &mut Vec<String>,
    ) -> bool {
        visited.insert(node.to_string());
        recursion_stack.insert(node.to_string());
        path.push(node.to_string());

        if let Some(neighbors) = self.spawn_ref_graph.get(node) {
            for neighbor in neighbors {
                if !visited.contains(neighbor) {
                    if self.detect_cycle_dfs(neighbor, visited, recursion_stack, path) {
                        return true;
                    }
                } else if recursion_stack.contains(neighbor) {
                    // 找到循环
                    return true;
                }
            }
        }

        path.pop();
        recursion_stack.remove(node);
        false
    }

    /// 变量在品牌树里的深度（根令牌 0，字段派生 +1）；不在树中返回 0。
    ///
    /// 同名多节点取**最大深度**——取值不许依赖 `HashMap` 迭代顺序（同
    /// [`Self::build_release_plan`] 的确定性要求）。
    fn brand_depth(
        &self,
        var: &str,
    ) -> usize {
        let mut deepest = 0usize;
        for node in self.brand_tree.nodes.values() {
            if !node.has_owner(var) {
                continue;
            }
            let mut depth = 0usize;
            let mut parent = node.parent.clone();
            while let Some(parent_id) = parent {
                let Some(parent_node) = self.brand_tree.nodes.get(&parent_id) else {
                    break;
                };
                depth += 1;
                parent = parent_node.parent.clone();
            }
            deepest = deepest.max(depth);
        }
        deepest
    }

    /// 生成局部释放计划（#614）
    ///
    /// **唯一来源：作用域退出**（RFC-009 §RAII「作用域结束自动释放」）。每个
    /// 局部变量的释放边界 = 它声明所在作用域的最后一条语句——`walk_stmts`
    /// 退出作用域时把 `VarOp::Drop` 打到该语句的 CFG 节点上，for 迭代变量
    /// 由 `walk_for` 打到循环体末尾（SPEC syntax §3.9.1）。
    ///
    /// 这里**不再**合并 BrandTree 的令牌消费者：自动借用会为每个 `&T` 实参
    /// 建一个瞬态读令牌、并在该调用节点登记一个消费者；把它当释放边界等于
    /// 「每传一次借用就释放一次」（修前语料 199 个槽被发 ≥2 条 `Drop(Local)`、
    /// 215 处释放后同槽读）。令牌活性只服务借用冲突判定（E2018/E2014）。
    ///
    /// 结果按释放边界所在**语句身份**分组，组内排序：子先父后（品牌树深度大的
    /// 先释放），同深度按变量名升序。
    ///
    /// **组内顺序必须是全序**：原实现按「a 是否为 b 的子」这种偏序 `sort_by`，
    /// 且输入来自 `HashSet` 迭代——组内顺序随进程哈希种子漂移。Drops 真正发射
    /// 之后，这种漂移会直接写进 IR（同一文件两次编译的 Drop 顺序不同），
    /// 快照 / 语料 C1 zero-diff 判据据不住。故此处改为确定性排序。
    fn build_release_plan(
        &mut self,
        params: &[crate::ast::Param],
    ) -> ReleasePlan {
        let param_names: HashSet<&str> = params.iter().map(|p| p.name.as_str()).collect();
        let mut plan_groups: HashMap<PlanId, Vec<(usize, &str, bool)>> = HashMap::new();

        // 唯一来源：作用域退出的 Drop 记录（含 for 迭代变量的逐迭代边界）。
        // 形参由调用方负责释放，不入计划。
        for (plan_id, scope_depth, var, conditional) in &self.scope_drops {
            if !param_names.contains(var.as_str()) {
                plan_groups
                    .entry(*plan_id)
                    .or_default()
                    .push((*scope_depth, var, *conditional));
            }
        }

        // 每组内去重 + 确定性排序（子先父后 → 同深度按名字升序）
        let mut drops: HashMap<PlanId, Vec<String>> = HashMap::new();
        let mut typed_drops: HashMap<PlanId, Vec<TypedDrop>> = HashMap::new();
        for (plan_id, vars) in plan_groups {
            let mut unique: Vec<String> =
                vars.iter().map(|(_, name, _)| name.to_string()).collect();
            unique.sort_unstable();
            unique.dedup();
            // 全序（反深度, 名字）：子令牌（品牌树深）先释放；同名不同节点的
            // 深度取最大值——取值本身也不许依赖 HashMap 迭代顺序
            unique.sort_by_key(|var| (std::cmp::Reverse(self.brand_depth(var)), var.clone()));
            drops.insert(plan_id, unique.clone());
            for (scope_depth, var, conditional) in &vars {
                let Some(ty) = self
                    .drop_type_facts
                    .get(&(plan_id, *scope_depth, var.to_string()))
                    .cloned()
                else {
                    continue;
                };
                if self.requires_drop(&ty) {
                    let entry = typed_drops.entry(plan_id).or_default();
                    if !entry
                        .iter()
                        .any(|drop| drop.scope_depth == *scope_depth && drop.var == *var)
                    {
                        entry.push(TypedDrop {
                            var: var.to_string(),
                            ty,
                            scope_depth: *scope_depth,
                            conditional: *conditional,
                        });
                    }
                }
            }
        }

        ReleasePlan {
            drops,
            dups: std::mem::take(&mut self.dup_sites),
            typed_drops,
            early_drops: std::mem::take(&mut self.early_drops),
            return_drops: std::mem::take(&mut self.return_drops),
            overwrite_drops: std::mem::take(&mut self.overwrite_drops),
            moves: std::mem::take(&mut self.move_sites),
            consume_value_moves: std::mem::take(&mut self.consume_value_moves),
            returned_param_args: std::mem::take(&mut self.returned_param_args),
            addressed_args: std::mem::take(&mut self.addressed_args),
            consumption: ConsumptionLedger::default(),
            dup_consumption: ConsumptionLedger::default(),
            early_drop_consumption: ConsumptionLedger::default(),
            return_drop_consumption: ConsumptionLedger::default(),
            overwrite_consumption: ConsumptionLedger::default(),
            move_consumption: ConsumptionLedger::default(),
        }
    }

    /// #264：前向数据流分析（NLL/Polonius 风格 move 分析）
    ///
    /// walk 阶段已把变量操作记录到各 CFG 节点。这里：
    /// 1. 每节点 in/out 状态（HashMap<String, VarState>）
    /// 2. 汇合 meet：所有前驱 out 取保守 max（Dropped > Moved > Alive）；
    ///    单方存在的变量保留原值（分支内新变量已被 Drop op 标 Dropped，
    ///    汇合后保持 Dropped = 作用域外不可见）
    /// 3. 循环回边 → 迭代到不动点（状态格有限单调，必收敛）
    /// 4. 检查：每节点按序执行 ops，Read 时按当前状态判 E2014/E2018；
    ///    Drop 时 Alive → Dropped 并收集 scope_drops（release plan）
    fn drops_at_point(
        &self,
        ins: &[HashMap<(usize, String), VarState>],
        outs: &[HashMap<(usize, String), VarState>],
        candidates: &DropCandidates,
    ) -> Vec<TypedDrop> {
        let mut state = ins[candidates.node].clone();
        for op in self.cfg.nodes[candidates.node]
            .ops
            .iter()
            .take(candidates.op_index)
        {
            Self::apply_op_state(&mut state, op);
        }
        candidates
            .drops
            .iter()
            .filter_map(|drop| {
                let key = (drop.scope_depth, drop.var.clone());
                let alive_here = state.get(&key) == Some(&VarState::Alive);
                let alive_on_edge =
                    self.alive_on_branch_path(candidates.node, &key, outs, &mut HashSet::new());
                (alive_here || alive_on_edge).then(|| TypedDrop {
                    conditional: !alive_here && alive_on_edge,
                    ..drop.clone()
                })
            })
            .collect()
    }

    fn alive_on_branch_path(
        &self,
        node: usize,
        key: &(usize, String),
        outs: &[HashMap<(usize, String), VarState>],
        visited: &mut HashSet<usize>,
    ) -> bool {
        if outs[node].get(key) == Some(&VarState::Alive) {
            return true;
        }
        let moved_here = self.cfg.nodes[node].ops.iter().any(|op| {
            matches!(
                op,
                VarOp::Move { var, scope_depth }
                    if (*scope_depth, var.clone()) == *key
            )
        });
        if moved_here || !visited.insert(node) {
            return false;
        }
        self.cfg.nodes[node]
            .predecessors
            .iter()
            .any(|pred| self.alive_on_branch_path(*pred, key, outs, visited))
    }

    fn analyze_var_flow(&mut self) -> Vec<ProofResult> {
        let n = self.cfg.nodes.len();
        // in/out 状态（Vec 下标 = CFG 节点 id）
        let mut ins: Vec<HashMap<(usize, String), VarState>> = vec![HashMap::new(); n];
        let mut outs: Vec<HashMap<(usize, String), VarState>> = vec![HashMap::new(); n];

        // 不动点迭代：直到所有节点 in/out 不再变化
        loop {
            let mut changed = false;
            for i in 0..n {
                // in = meet(所有前驱 out)
                let mut new_in: HashMap<(usize, String), VarState> = HashMap::new();
                for &pred in &self.cfg.nodes[i].predecessors {
                    Self::meet_into(&mut new_in, &outs[pred]);
                }
                // transfer：顺序执行 ops
                let mut new_out = new_in.clone();
                for op in &self.cfg.nodes[i].ops {
                    Self::apply_op_state(&mut new_out, op);
                }
                if new_in != ins[i] || new_out != outs[i] {
                    ins[i] = new_in;
                    outs[i] = new_out;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        // 检查阶段：每节点从 in 出发顺序执行，Read 判定 + Drop 收集
        for (span, candidates) in &self.early_drop_candidates {
            let drops = self.drops_at_point(&ins, &outs, candidates);
            if !drops.is_empty() {
                self.early_drops.insert(*span, drops);
            }
        }
        for (point, candidates) in &self.return_drop_candidates {
            let drops = self.drops_at_point(&ins, &outs, candidates);
            if !drops.is_empty() {
                self.return_drops.insert(*point, drops);
            }
        }

        let mut results = Vec::new();
        for (i, in_state) in ins.iter().enumerate() {
            let mut state = in_state.clone();
            for op in &self.cfg.nodes[i].ops {
                match op {
                    VarOp::Read {
                        var,
                        span,
                        scope_depth,
                    } => match state.get(&(*scope_depth, var.clone())) {
                        Some(VarState::Moved) => {
                            results.push(emit_move_predicate(var, true, *span));
                        }
                        Some(VarState::Dropped) => {
                            results.push(emit_drop_predicate(var, true, *span));
                        }
                        _ => {}
                    },
                    VarOp::Drop {
                        var,
                        plan_id,
                        scope_depth,
                    } => {
                        let key = (*scope_depth, var.clone());
                        let alive_here = state.get(&key) == Some(&VarState::Alive);
                        let alive_on_edge =
                            self.alive_on_branch_path(i, &key, &outs, &mut HashSet::new());
                        let typed_on_edge = alive_on_edge
                            && self
                                .drop_type_facts
                                .get(&(*plan_id, *scope_depth, var.clone()))
                                .is_some_and(|ty| self.requires_drop(ty));
                        if alive_here || typed_on_edge {
                            self.scope_drops.push((
                                *plan_id,
                                *scope_depth,
                                var.clone(),
                                !alive_here && typed_on_edge,
                            ));
                        }
                        state.insert(key, VarState::Dropped);
                    }
                    other => Self::apply_op_state(&mut state, other),
                }
            }
        }
        results
    }

    /// meet：把 other 合并进 acc（逐变量保守 max，单方存在保留原值）
    fn meet_into(
        acc: &mut HashMap<(usize, String), VarState>,
        other: &HashMap<(usize, String), VarState>,
    ) {
        for (k, v) in other {
            match acc.get(k) {
                Some(cur) if v > cur => {
                    acc.insert(k.clone(), *v);
                }
                None => {
                    acc.insert(k.clone(), *v);
                }
                _ => {}
            }
        }
    }

    /// transfer：单条 op 对状态的更新（Declare/Move/Drop；Read 不影响）
    fn apply_op_state(
        state: &mut HashMap<(usize, String), VarState>,
        op: &VarOp,
    ) {
        match op {
            VarOp::Declare { var, scope_depth } => {
                state.insert((*scope_depth, var.clone()), VarState::Alive);
            }
            VarOp::Move { var, scope_depth } => {
                state.insert((*scope_depth, var.clone()), VarState::Moved);
            }
            // #264：transfer 与检查阶段一致——Drop 把 Alive 降为 Dropped
            //（scope_drops 收集只在检查阶段做一次，transfer 多轮迭代不重复）
            VarOp::Drop {
                var, scope_depth, ..
            } => {
                let key = (*scope_depth, var.clone());
                if state.get(&key) == Some(&VarState::Alive) {
                    state.insert(key, VarState::Dropped);
                }
            }
            VarOp::Read { .. } => {}
        }
    }

    /// 检查单个函数体：重置状态 → 一趟遍历 → 排空待定写操作 → ReleasePlan
    fn check_function(
        &mut self,
        params: &[crate::ast::Param],
        body: &[Stmt],
        env: &crate::frontend::core::sema::environment::TypeEnvironment,
        returns_value: bool,
        stmt_key: usize,
    ) -> (Vec<ProofResult>, ReleasePlan, HashSet<String>) {
        self.reset();

        // 设置类型环境引用（供 walk_expr 使用）
        self.env = Some(env as *const _);

        // 标记参数为 Alive，记录可变性；参数键与推断层对齐（#256）
        // #264：参数作为 entry 节点的 Declare op（数据流分析的初值）
        self.cur_stmt_key = stmt_key;
        for param in params {
            self.push_var_op(VarOp::Declare {
                var: param.name.clone(),
                scope_depth: 0,
            });
            self.var_mutability.insert(param.name.clone(), param.is_mut);
            self.record_binding(&param.name);
        }

        // 一趟遍历：构建 CFG + 记录变量操作 + 收集待定写操作
        let mut results = self.walk_stmts(body, returns_value);
        self.cfg.exit = self.current_node;

        // #264：数据流分析——per-node 变量状态（汇合 meet + 循环不动点），
        // 对每个 Read op 判定 Move/Drop 违例，并收集 scope_drops。
        results.extend(self.analyze_var_flow());

        // 排空待定写操作：反向 BFS（CFG + BrandTree + 消费者此时全部完整）
        for pending in self.pending_writes.drain(..) {
            results.push(emit_borrow_predicate_with_smt(
                &self.brand_tree,
                &self.cfg,
                &pending.token,
                pending.node_idx,
                pending.span,
                self.allow_smt,
            ));
        }
        for pending in self.pending_owner_invalidations.drain(..) {
            results.push(emit_owner_invalidation_predicate(
                &self.brand_tree,
                &self.cfg,
                &pending.owner,
                &pending.path,
                pending.access,
                pending.node_idx,
                pending.span,
                self.allow_smt,
            ));
        }

        let release_plan = self.build_release_plan(params);
        let escaped = std::mem::take(&mut self.escaped_refs);
        (results, release_plan, escaped)
    }

    /// 遍历模块中的所有函数体，执行所有权检查
    pub fn check_module(
        &mut self,
        module: &Module,
        _env: &crate::frontend::core::sema::environment::TypeEnvironment,
        type_ledger: &HashMap<(usize, String), crate::frontend::core::types::PolyType>,
        global_var_types: &HashMap<String, crate::frontend::core::types::PolyType>,
        call_ownership: &CallOwnershipTable,
    ) -> (Vec<ProofResult>, ReleasePlan, HashSet<String>) {
        self.type_ledger = type_ledger.clone();
        self.global_var_types = global_var_types.clone();
        self.call_ownership = call_ownership.clone();
        let is_move_drop = |ty: &MonoType| {
            let ty = resolve_lifecycle_type(_env, ty);
            let drop = requires_lifecycle_call(
                &_env.trait_table,
                &_env.module_registry,
                "Drop",
                &ty,
                &|ty| lifecycle_type_view(_env, ty),
            );
            let dup = requires_lifecycle_call(
                &_env.trait_table,
                &_env.module_registry,
                "Dup",
                &ty,
                &|ty| lifecycle_type_view(_env, ty),
            );
            drop && !dup
        };
        self.returned_move_params = collect_returned_move_params(module, _env, &is_move_drop);
        let mut results = validate_lifecycle_contracts(module, _env);
        self.fn_borrow_summaries.clear();
        // 方法摘要与 method_bindings 同一可见面：导入模块携带的合法方法摘要先注入，
        // 缺摘要的返回借用方法在调用点继续失败关闭。
        for (key, entry) in _env.module_registry.all_method_borrow_summaries() {
            self.fn_borrow_summaries.insert(key, entry);
        }
        // 只取本单元可见的签名；不可见或未导出来源的借用返回必须失败关闭。
        let names =
            crate::frontend::core::sema::passes::dead_code::DeadCodeAnalyzer::collect_module_names(
                module,
            );
        let mut register = |key: String, export: &crate::frontend::module::Export| {
            if matches!(export.mono_type.as_ref(), Some(MonoType::Fn { return_type, .. }) if matches!(return_type.as_ref(), MonoType::Ref { .. }))
            {
                let summary = export.borrow_summary.clone().unwrap_or_else(|| {
                    FunctionBorrowSummary::Unproven {
                        reason: "borrowed result has no exported origin".into(),
                        span: module.span,
                    }
                });
                self.fn_borrow_summaries
                    .insert(key, (summary, export.call_site_params.clone()));
            }
        };
        for (local, target, path) in names.imported {
            if let Some(export) = _env
                .module_registry
                .get_exports(&path)
                .and_then(|exports| exports.get(&target))
            {
                register(local, export);
            }
        }
        for (_, path) in names.namespaces {
            if let Some(exports) = _env.module_registry.get_exports(&path) {
                for export in exports.values() {
                    register(export.full_path.clone(), export);
                }
            }
        }
        let mut local_method_keys = HashSet::new();
        for stmt in &module.items {
            let StmtKind::Assign { target, value, .. } = &stmt.kind else {
                continue;
            };
            let (key, signature, is_method, decl_span) = match target.as_ref() {
                Expr::Var(name, name_span) => {
                    let Some(signature) = _env.get_var(name).map(|p| p.body.clone()) else {
                        continue;
                    };
                    (name.clone(), signature, false, *name_span)
                }
                Expr::FieldAccess { expr, field, span } => {
                    let Expr::Var(type_name, _) = expr.as_ref() else {
                        continue;
                    };
                    let Some((method_key, signature)) = method_binding(_env, type_name, field)
                    else {
                        continue;
                    };
                    (method_key, signature.clone(), true, *span)
                }
                _ => continue,
            };
            let MonoType::Fn { return_type, .. } = &signature else {
                continue;
            };
            if !matches!(return_type.as_ref(), MonoType::Ref { .. }) {
                continue;
            }
            let (summary, formals) = if is_method {
                let Some(method_summary) = summarize_method_declaration(
                    &signature,
                    value.as_deref(),
                    decl_span,
                    &_env.types,
                ) else {
                    continue;
                };
                (method_summary.summary, method_summary.formals)
            } else {
                let summary = match value.as_deref() {
                    Some(Expr::Lambda { params, body, .. }) => {
                        super::borrow_provenance::summarize_return_borrow(
                            params,
                            body,
                            Some(&signature),
                            Some(&_env.types),
                        )
                    }
                    _ => FunctionBorrowSummary::Unproven {
                        reason: "function body is not a direct lambda declaration".to_string(),
                        span: decl_span,
                    },
                };
                let formals = match value.as_deref() {
                    Some(Expr::Lambda { params, .. }) => {
                        params.iter().map(|param| param.name.clone()).collect()
                    }
                    _ => Vec::new(),
                };
                (summary, formals)
            };
            match &summary {
                FunctionBorrowSummary::LocalEscape { owner, span } => {
                    results.push(local_return_borrow_disproof(owner, *span));
                }
                FunctionBorrowSummary::Unproven { reason, span } => {
                    results.push(unproven_provenance(reason, *span));
                }
                FunctionBorrowSummary::Parameters(_) => {}
            }
            if is_method && !local_method_keys.insert(key.clone()) {
                let same_summary = self.fn_borrow_summaries.get(&key).is_some_and(
                    |(existing_summary, existing_formals)| {
                        existing_summary == &summary && existing_formals == &formals
                    },
                );
                if same_summary {
                    continue;
                }
                let reason = "overloaded method has no unique borrow summary".to_string();
                results.push(unproven_provenance(&reason, decl_span));
                self.fn_borrow_summaries.insert(
                    key,
                    (
                        FunctionBorrowSummary::Unproven {
                            reason,
                            span: decl_span,
                        },
                        Vec::new(),
                    ),
                );
                continue;
            }
            self.fn_borrow_summaries.insert(key, (summary, formals));
        }
        // 类型体内联匿名方法：与语句级方法共用同一摘要判据，
        // 否则调用点只能看到 Ref 返回却找不到来源，按 E4023 失败关闭。
        for stmt in &module.items {
            let StmtKind::TypeDefinition {
                name,
                definition: crate::ast::Type::Struct { body },
                ..
            } = &stmt.kind
            else {
                continue;
            };
            for item in body {
                let crate::ast::TypeBodyItem::Binding(binding) = item else {
                    continue;
                };
                let Some((key, signature)) = method_binding(_env, name, &binding.name) else {
                    continue;
                };
                let MonoType::Fn {
                    params: signature_params,
                    return_type,
                } = signature
                else {
                    continue;
                };
                if !matches!(return_type.as_ref(), MonoType::Ref { .. }) {
                    continue;
                }
                let (summary, formals) = match &binding.kind {
                    crate::ast::BindingKind::Anonymous { body: value, .. } => {
                        let Some(method_summary) = summarize_method_declaration(
                            signature,
                            Some(value.as_ref()),
                            stmt.span,
                            &_env.types,
                        ) else {
                            continue;
                        };
                        (method_summary.summary, method_summary.formals)
                    }
                    crate::ast::BindingKind::External {
                        function,
                        positions,
                    } => {
                        let Some((summary, formals)) =
                            self.fn_borrow_summaries.get(function).cloned()
                        else {
                            continue;
                        };
                        let Some((summary, formals)) = adapt_external_binding_summary(
                            &summary,
                            &formals,
                            positions,
                            signature_params.len(),
                        ) else {
                            continue;
                        };
                        (summary, formals)
                    }
                    crate::ast::BindingKind::DefaultExternal { function } => {
                        let Some((summary, formals)) =
                            self.fn_borrow_summaries.get(function).cloned()
                        else {
                            continue;
                        };
                        let Some((summary, formals)) = adapt_external_binding_summary(
                            &summary,
                            &formals,
                            &[0],
                            signature_params.len(),
                        ) else {
                            continue;
                        };
                        (summary, formals)
                    }
                };
                match &summary {
                    FunctionBorrowSummary::LocalEscape { owner, span } => {
                        results.push(local_return_borrow_disproof(owner, *span));
                    }
                    FunctionBorrowSummary::Unproven { reason, span } => {
                        results.push(unproven_provenance(reason, *span));
                    }
                    FunctionBorrowSummary::Parameters(_) => {}
                }
                if !local_method_keys.insert(key.clone()) {
                    let same_summary = self.fn_borrow_summaries.get(&key).is_some_and(
                        |(existing_summary, existing_formals)| {
                            existing_summary == &summary && existing_formals == &formals
                        },
                    );
                    if same_summary {
                        continue;
                    }
                    let reason = "overloaded method has no unique borrow summary".to_string();
                    results.push(unproven_provenance(&reason, stmt.span));
                    self.fn_borrow_summaries.insert(
                        key,
                        (
                            FunctionBorrowSummary::Unproven {
                                reason,
                                span: stmt.span,
                            },
                            Vec::new(),
                        ),
                    );
                    continue;
                }
                self.fn_borrow_summaries.insert(key, (summary, formals));
            }
        }
        let mut merged_drops: HashMap<PlanId, Vec<String>> = HashMap::new();
        let mut merged_dups: HashMap<Span, MonoType> = HashMap::new();
        let mut merged_typed_drops: HashMap<PlanId, Vec<TypedDrop>> = HashMap::new();
        let mut merged_early_drops: HashMap<Span, Vec<TypedDrop>> = HashMap::new();
        let mut merged_return_drops: HashMap<PlanId, Vec<TypedDrop>> = HashMap::new();
        let mut merged_overwrite_drops: HashMap<PlanId, Vec<TypedDrop>> = HashMap::new();
        let mut merged_moves: HashMap<Span, TypedDrop> = HashMap::new();
        let mut merged_consume_value_moves = HashSet::new();
        let mut merged_returned_param_args: HashMap<Span, HashSet<usize>> = HashMap::new();
        let mut merged_addressed_args = HashMap::new();
        let mut merged_escaped: HashSet<String> = HashSet::new();
        for stmt in &module.items {
            let mut functions: Vec<(Vec<crate::ast::Param>, Vec<Stmt>, bool)> = Vec::new();
            match &stmt.kind {
                StmtKind::Assign { target, value, .. } => {
                    let (params, body) = match value {
                        Some(v) => {
                            if let Expr::Lambda { params, body, .. } = v.as_ref() {
                                (params.clone(), body.stmts.clone())
                            } else if let Expr::Block(block) = v.as_ref() {
                                (Vec::new(), block.stmts.clone())
                            } else {
                                (Vec::new(), Vec::new())
                            }
                        }
                        None => (Vec::new(), Vec::new()),
                    };
                    if params.is_empty() && body.is_empty() {
                        continue;
                    }
                    let returns_value = match target.as_ref() {
                        Expr::Var(name, _) => {
                            signature_returns_value(_env.get_var(name).map(|p| &p.body))
                        }
                        Expr::FieldAccess { expr, field, .. } => {
                            let Expr::Var(type_name, _) = expr.as_ref() else {
                                continue;
                            };
                            let Some((_, signature)) = method_binding(_env, type_name, field)
                            else {
                                continue;
                            };
                            signature_returns_value(Some(signature))
                        }
                        _ => continue,
                    };
                    functions.push((params, body, returns_value));
                }
                StmtKind::TypeDefinition {
                    name,
                    definition: crate::ast::Type::Struct { body },
                    ..
                } => {
                    for item in body {
                        let crate::ast::TypeBodyItem::Binding(binding) = item else {
                            continue;
                        };
                        let crate::ast::BindingKind::Anonymous { body: value, .. } = &binding.kind
                        else {
                            continue;
                        };
                        let Expr::Lambda { params, body, .. } = value.as_ref() else {
                            continue;
                        };
                        let Some((_, signature)) = method_binding(_env, name, &binding.name) else {
                            continue;
                        };
                        functions.push((
                            params.clone(),
                            body.stmts.clone(),
                            signature_returns_value(Some(signature)),
                        ));
                    }
                }
                _ => {}
            }
            for (params, body, returns_value) in functions {
                let (func_results, func_plan, escaped) = self.check_function(
                    &params,
                    &body,
                    _env,
                    returns_value,
                    stmt.span.start.offset,
                );
                results.extend(func_results);
                merged_drops.extend(func_plan.drops);
                merged_dups.extend(func_plan.dups);
                merged_typed_drops.extend(func_plan.typed_drops);
                merged_early_drops.extend(func_plan.early_drops);
                merged_return_drops.extend(func_plan.return_drops);
                merged_overwrite_drops.extend(func_plan.overwrite_drops);
                merged_moves.extend(func_plan.moves);
                merged_consume_value_moves.extend(func_plan.consume_value_moves);
                merged_returned_param_args.extend(func_plan.returned_param_args);
                merged_addressed_args.extend(func_plan.addressed_args);
                merged_escaped.extend(escaped);
            }
        }

        // 检测 spawn ref 循环
        if let Some(cycle) = self.detect_spawn_cycle() {
            results.push(Err(ProofFailure::Disproved(
                super::super::proof::verdict::DisproofModel {
                    kind: super::super::proof::verdict::DisproofKind::SpawnCycleViolation,
                    assignments: vec![],
                    constraint: format!("spawn ref cycle: {}", cycle),
                    span: None,
                    predicate_span: None,
                },
            )));
        }

        (
            results,
            ReleasePlan {
                drops: merged_drops,
                dups: merged_dups,
                typed_drops: merged_typed_drops,
                early_drops: merged_early_drops,
                return_drops: merged_return_drops,
                overwrite_drops: merged_overwrite_drops,
                moves: merged_moves,
                consume_value_moves: merged_consume_value_moves,
                returned_param_args: merged_returned_param_args,
                addressed_args: merged_addressed_args,
                consumption: ConsumptionLedger::default(),
                dup_consumption: ConsumptionLedger::default(),
                early_drop_consumption: ConsumptionLedger::default(),
                return_drop_consumption: ConsumptionLedger::default(),
                overwrite_consumption: ConsumptionLedger::default(),
                move_consumption: ConsumptionLedger::default(),
            },
            merged_escaped,
        )
    }
}
