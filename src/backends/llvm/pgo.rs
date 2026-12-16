//! 证明驱动优化分析（Phase 3 Slice 3.2 — Proof-Guided Optimization）。
//!
//! 职责：
//! 1. 从 `FunctionIR` 已有参数/局部槽/值表的 `MonoType::Refined { base, constraint }`
//!    提取经前端证明通过的静态一元区间与非零事实；
//! 2. 在函数真实 CFG 上执行保守的前驱交集数据流分析（含条件守卫精化、单调有界
//!    循环归纳变量识别与严格别名/副作用失效规则）；
//! 3. 产出供 LLVM 发射层直接消费的 [`PgoFacts`]：
//!    - `no_overflow_arith`：`Add`/`Sub`/`Mul` 结果严格落在 `[i64::MIN, i64::MAX]` 内，
//!      可直接发射 `nsw` 指令，免除 `with.overflow` 与冷 trap 切块；
//!    - `no_div_zero` / `no_div_overflow`：`Div`/`Mod` 静态证得除数非零或不会触发
//!      `INT64_MIN / -1`；
//!    - `in_bounds_vec_reads` / `in_bounds_vec_writes`：`LoadIndex`/`StoreIndex` 与
//!      `std.list.{get,set}` 静态证得 `0 <= index < vec.length`（写路径严格 `< len`，
//!      绝不误伤 `index == len` 的 append 语义）。
//!
//! **健全性原则（Soundness）**：任一条件不确定时一律保守退回 `TOP`（保留运行时检查），
//! 绝不为了激进优化引入未证明的安全假设。

use std::collections::{HashMap, HashSet};

use crate::frontend::core::sema::MonoType;
use crate::frontend::core::types::const_data::{
    BinOp, ConstExpr, ConstValue as TypeConstValue, UnOp,
};
use crate::middle::ir::ir::{ConstValue, FunctionBody, FunctionIR, Instruction, Operand};

const I64_MIN: i128 = i64::MIN as i128;
const I64_MAX: i128 = i64::MAX as i128;

/// 单函数证明驱动优化事实集合（按扁平指令索引标注）。
#[derive(Debug, Default, Clone)]
pub(super) struct PgoFacts {
    /// 静态证明不会溢出的整数 `Add`/`Sub`/`Mul` 指令索引。
    pub(super) no_overflow_arith: HashSet<usize>,
    /// 静态证明除数非零的整数 `Div`/`Mod` 指令索引。
    pub(super) no_div_zero: HashSet<usize>,
    /// 静态证明不会触发 `INT64_MIN / -1` 溢出的整数 `Div`/`Mod` 指令索引。
    pub(super) no_div_overflow: HashSet<usize>,
    /// 静态证明 `0 <= index < vec.length` 的 `LoadIndex` / `std.list.get` 指令索引。
    pub(super) in_bounds_vec_reads: HashSet<usize>,
    /// 静态证明严格 `0 <= index < vec.length` 的 `StoreIndex` / `std.list.set` 指令索引。
    pub(super) in_bounds_vec_writes: HashSet<usize>,
}

/// 64 位有符号整数的保守抽象区间与非零事实。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IntFact {
    lo: i128,
    hi: i128,
    non_zero: bool,
}

impl IntFact {
    const TOP: Self = Self {
        lo: I64_MIN,
        hi: I64_MAX,
        non_zero: false,
    };

    fn from_const(value: i128) -> Self {
        if (I64_MIN..=I64_MAX).contains(&value) {
            Self {
                lo: value,
                hi: value,
                non_zero: value != 0,
            }
        } else {
            Self::TOP
        }
    }

    fn is_non_zero(self) -> bool {
        self.non_zero || self.lo > 0 || self.hi < 0
    }

    fn cannot_be_neg_one(self) -> bool {
        self.lo > -1 || self.hi < -1
    }

    /// 区间交集（同时满足两条事实，例如合取精化或条件守卫收窄）。
    /// 若出现空区间（不可达分支），保守退回 `TOP` 而非引入矛盾推理。
    fn meet(
        self,
        other: Self,
    ) -> Self {
        let lo = self.lo.max(other.lo);
        let hi = self.hi.min(other.hi);
        if lo > hi {
            return Self::TOP;
        }
        let non_zero = self.non_zero || other.non_zero || lo > 0 || hi < 0;
        Self { lo, hi, non_zero }
    }

    /// 区间并集（CFG 多前驱汇合）。
    fn join(
        self,
        other: Self,
    ) -> Self {
        let lo = self.lo.min(other.lo);
        let hi = self.hi.max(other.hi);
        let non_zero = (self.is_non_zero() && other.is_non_zero()) || lo > 0 || hi < 0;
        Self { lo, hi, non_zero }
    }

    fn refine_lt(
        self,
        rhs_hi: i128,
    ) -> Self {
        let bound = rhs_hi.saturating_sub(1).clamp(I64_MIN, I64_MAX);
        self.meet(Self {
            lo: I64_MIN,
            hi: bound,
            non_zero: false,
        })
    }

    fn refine_le(
        self,
        rhs_hi: i128,
    ) -> Self {
        let bound = rhs_hi.clamp(I64_MIN, I64_MAX);
        self.meet(Self {
            lo: I64_MIN,
            hi: bound,
            non_zero: false,
        })
    }

    fn refine_gt(
        self,
        rhs_lo: i128,
    ) -> Self {
        let bound = rhs_lo.saturating_add(1).clamp(I64_MIN, I64_MAX);
        self.meet(Self {
            lo: bound,
            hi: I64_MAX,
            non_zero: false,
        })
    }

    fn refine_ge(
        self,
        rhs_lo: i128,
    ) -> Self {
        let bound = rhs_lo.clamp(I64_MIN, I64_MAX);
        self.meet(Self {
            lo: bound,
            hi: I64_MAX,
            non_zero: false,
        })
    }

    fn refine_ne_zero(self) -> Self {
        if self.lo == 0 && self.hi == 0 {
            return self;
        }
        Self {
            lo: self.lo,
            hi: self.hi,
            non_zero: true,
        }
    }
}

/// 数据流状态里被追踪的操作数标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum BoundKey {
    Arg(usize),
    Local(usize),
    Value(u32),
}

impl BoundKey {
    fn from_operand(op: &Operand) -> Option<Self> {
        match op {
            Operand::Arg(i) => Some(Self::Arg(*i)),
            Operand::Local(s) => Some(Self::Local(*s)),
            Operand::Value(id) => Some(Self::Value(id.0)),
            _ => None,
        }
    }
}

/// 比较条件种类（记录在 SSA 布尔值上，供 `JmpIf` / `JmpIfNot` 生成分支守卫）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CmpKind {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl CmpKind {
    fn negate(self) -> Self {
        match self {
            Self::Lt => Self::Ge,
            Self::Le => Self::Gt,
            Self::Gt => Self::Le,
            Self::Ge => Self::Lt,
            Self::Eq => Self::Ne,
            Self::Ne => Self::Eq,
        }
    }

    fn swap(self) -> Self {
        match self {
            Self::Lt => Self::Gt,
            Self::Le => Self::Ge,
            Self::Gt => Self::Lt,
            Self::Ge => Self::Le,
            Self::Eq => Self::Eq,
            Self::Ne => Self::Ne,
        }
    }
}

/// 单条条件分支边上附加的守卫事实。
#[derive(Debug, Clone, Copy)]
struct BranchGuard {
    kind: CmpKind,
    lhs: GuardOperand,
    rhs: GuardOperand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GuardOperand {
    Key(BoundKey),
    Const(i128),
}

/// 基本块内传播的抽象状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct BlockState {
    int_facts: HashMap<BoundKey, IntFact>,
    /// `Value(v) -> Local(slot)`：记录未覆写前的局部槽读取镜像。
    local_alias: HashMap<u32, usize>,
    /// `Value(v) -> vec_key`：记录 `v == len(vec_key)`。
    vec_len_of: HashMap<u32, BoundKey>,
    /// `(idx_key, vec_key)`：严格满足 `idx < len(vec_key)`。
    lt_vec_len: HashSet<(BoundKey, BoundKey)>,
}

impl BlockState {
    fn fact_of_operand(
        &self,
        op: &Operand,
    ) -> IntFact {
        match op {
            Operand::Const(ConstValue::Int(n)) => IntFact::from_const(*n),
            _ => BoundKey::from_operand(op)
                .and_then(|k| self.fact_of_key(k))
                .unwrap_or(IntFact::TOP),
        }
    }

    fn fact_of_key(
        &self,
        key: BoundKey,
    ) -> Option<IntFact> {
        let direct = self.int_facts.get(&key).copied();
        if let BoundKey::Value(id) = key {
            if let Some(&slot) = self.local_alias.get(&id) {
                let via_local = self.int_facts.get(&BoundKey::Local(slot)).copied();
                return match (direct, via_local) {
                    (Some(a), Some(b)) => Some(a.meet(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
            }
        }
        direct
    }

    fn canonical_key(
        &self,
        op: &Operand,
    ) -> Option<BoundKey> {
        match op {
            Operand::Value(id) => Some(
                self.local_alias
                    .get(&id.0)
                    .map(|&slot| BoundKey::Local(slot))
                    .unwrap_or(BoundKey::Value(id.0)),
            ),
            _ => BoundKey::from_operand(op),
        }
    }

    fn is_lt_vec_len(
        &self,
        idx: &Operand,
        vec_op: &Operand,
    ) -> bool {
        let Some(vec_key) = self.canonical_key(vec_op) else {
            return false;
        };
        let mut idx_keys = Vec::with_capacity(2);
        if let Some(k) = BoundKey::from_operand(idx) {
            idx_keys.push(k);
        }
        if let Some(ck) = self.canonical_key(idx) {
            if !idx_keys.contains(&ck) {
                idx_keys.push(ck);
            }
        }
        let mut vec_keys = vec![vec_key];
        if let Some(raw_v) = BoundKey::from_operand(vec_op) {
            if raw_v != vec_key {
                vec_keys.push(raw_v);
            }
        }
        idx_keys.iter().any(|ik| {
            vec_keys
                .iter()
                .any(|vk| self.lt_vec_len.contains(&(*ik, *vk)))
        })
    }

    fn set_fact(
        &mut self,
        key: BoundKey,
        fact: IntFact,
    ) {
        if fact == IntFact::TOP {
            self.int_facts.remove(&key);
        } else {
            self.int_facts.insert(key, fact);
        }
    }

    fn kill_local(
        &mut self,
        slot: usize,
        declared_fact: IntFact,
    ) {
        let lk = BoundKey::Local(slot);
        self.set_fact(lk, declared_fact);
        self.local_alias.retain(|_, s| *s != slot);
        self.vec_len_of.retain(|_, vk| *vk != lk);
        self.lt_vec_len.retain(|(ik, vk)| *ik != lk && *vk != lk);
    }

    fn kill_all_vec_lengths(&mut self) {
        self.vec_len_of.clear();
        self.lt_vec_len.clear();
    }

    /// 按分支条件守卫收窄当前状态。
    fn apply_guard(
        &mut self,
        guard: BranchGuard,
    ) {
        self.apply_guard_directed(guard.kind, guard.lhs, guard.rhs);
        self.apply_guard_directed(guard.kind.swap(), guard.rhs, guard.lhs);
    }

    fn apply_guard_directed(
        &mut self,
        kind: CmpKind,
        lhs: GuardOperand,
        rhs: GuardOperand,
    ) {
        let GuardOperand::Key(lhs_key) = lhs else {
            return;
        };
        let cur = self.fact_of_key(lhs_key).unwrap_or(IntFact::TOP);
        match rhs {
            GuardOperand::Const(c) => {
                let narrowed = match kind {
                    CmpKind::Lt => cur.refine_lt(c),
                    CmpKind::Le => cur.refine_le(c),
                    CmpKind::Gt => cur.refine_gt(c),
                    CmpKind::Ge => cur.refine_ge(c),
                    CmpKind::Eq => cur.meet(IntFact::from_const(c)),
                    CmpKind::Ne if c == 0 => cur.refine_ne_zero(),
                    CmpKind::Ne => cur,
                };
                self.set_fact(lhs_key, narrowed);
                if let BoundKey::Value(id) = lhs_key {
                    if let Some(&slot) = self.local_alias.get(&id) {
                        let lk = BoundKey::Local(slot);
                        let merged = self.fact_of_key(lk).unwrap_or(IntFact::TOP).meet(narrowed);
                        self.set_fact(lk, merged);
                    }
                }
            }
            GuardOperand::Key(rhs_key) => {
                let rhs_fact = self.fact_of_key(rhs_key).unwrap_or(IntFact::TOP);
                let narrowed = match kind {
                    CmpKind::Lt => cur.refine_lt(rhs_fact.hi),
                    CmpKind::Le => cur.refine_le(rhs_fact.hi),
                    CmpKind::Gt => cur.refine_gt(rhs_fact.lo),
                    CmpKind::Ge => cur.refine_ge(rhs_fact.lo),
                    CmpKind::Eq => cur.meet(rhs_fact),
                    CmpKind::Ne => cur,
                };
                self.set_fact(lhs_key, narrowed);
                if let BoundKey::Value(id) = lhs_key {
                    if let Some(&slot) = self.local_alias.get(&id) {
                        let lk = BoundKey::Local(slot);
                        let merged = self.fact_of_key(lk).unwrap_or(IntFact::TOP).meet(narrowed);
                        self.set_fact(lk, merged);
                    }
                }
                // `idx < len(vec)`：建立严格边界关系！
                if kind == CmpKind::Lt {
                    if let BoundKey::Value(rhs_v) = rhs_key {
                        if let Some(&vec_key) = self.vec_len_of.get(&rhs_v) {
                            self.lt_vec_len.insert((lhs_key, vec_key));
                            if let BoundKey::Value(lhs_v) = lhs_key {
                                if let Some(&slot) = self.local_alias.get(&lhs_v) {
                                    self.lt_vec_len.insert((BoundKey::Local(slot), vec_key));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// 多个前驱块出口状态汇合（区间取 join，集合关系取交集）。
    fn join_all(states: &[BlockState]) -> BlockState {
        let Some((first, rest)) = states.split_first() else {
            return BlockState::default();
        };
        let mut out = first.clone();
        for other in rest {
            let mut next_ints = HashMap::new();
            for (&k, &f1) in &out.int_facts {
                if let Some(&f2) = other.int_facts.get(&k) {
                    let joined = f1.join(f2);
                    if joined != IntFact::TOP {
                        next_ints.insert(k, joined);
                    }
                }
            }
            out.int_facts = next_ints;
            out.local_alias
                .retain(|k, v| other.local_alias.get(k) == Some(v));
            out.vec_len_of
                .retain(|k, v| other.vec_len_of.get(k) == Some(v));
            out.lt_vec_len
                .retain(|pair| other.lt_vec_len.contains(pair));
        }
        out
    }
}

/// 从单变量精化约束表达式提取保守一元整数事实。
///
/// 当 `expected_var` 为 `Some(name)` 时，要求约束的唯一自由变量必须精确等于 `name`
/// （防止跨参数约束 `b: Positive(a)` 错绑到 `b` 上）；当 `expected_var` 为 `None` 时，
/// 仅允许用于无参/已确认自绑定的独立谓词定义体提取。
fn extract_constraint_int_fact(
    constraint: &ConstExpr,
    expected_var: Option<&str>,
) -> IntFact {
    let mut vars = HashSet::new();
    collect_const_expr_named_vars(constraint, &mut vars);
    // 仅当约束只涉及单个自由变量时才安全提取一元区间界。
    if vars.len() == 1 {
        let var = vars.into_iter().next().expect("vars.len() == 1");
        if let Some(expected) = expected_var {
            if var != expected {
                return IntFact::TOP;
            }
        }
        extract_unary_constraint_fact(constraint, &var)
    } else {
        IntFact::TOP
    }
}

/// 从 `MonoType::Refined { base, constraint }` 提取经前端证明通过的保守一元整数事实。
///
/// 必须提供声明头绑定的变量名 `declared_name`：若声明名缺失或与约束中的唯一自由变量不匹配，
/// 保守返回 `IntFact::TOP`，防止跨参数精化或实现头改名触发同名错绑。
fn extract_refined_int_fact(
    ty: &MonoType,
    declared_name: Option<&str>,
) -> IntFact {
    let Some(expected_var) = declared_name else {
        return IntFact::TOP;
    };
    match ty {
        MonoType::Refined { base, constraint } => {
            extract_refined_int_fact(base, Some(expected_var))
                .meet(extract_constraint_int_fact(constraint, Some(expected_var)))
        }
        _ => IntFact::TOP,
    }
}

/// 从参数声明类型提取精化整数事实：
/// - 直接 `MonoType::Refined` 走一元约束提取（严格比对 `declared_name`）；
/// - 具名精化谓词 `TypeRef(Pred)` 或自绑定 `Generic { name: Pred, args: [TypeRef(declared_name)] }`
///   从模块收集的单参数谓词声明约束提取（严格校验实参绑定到声明头参数名，绝不把跨参数约束
///   `f: (a: Int, b: Positive(a)) -> Int = (x, a) => ...` 错算到第 1 槽上）。
fn extract_param_int_fact(
    param_ty: &MonoType,
    declared_name: Option<&str>,
    refinement_predicates: &HashMap<String, (MonoType, Option<ConstExpr>)>,
) -> IntFact {
    let direct = extract_refined_int_fact(param_ty, declared_name);
    if direct != IntFact::TOP {
        return direct;
    }
    match param_ty {
        MonoType::TypeRef(name) => refinement_predicates
            .get(name.as_str())
            .or_else(|| refinement_predicates.get(name.bare()))
            .and_then(|(_, constraint)| constraint.as_ref())
            .map(|c| extract_constraint_int_fact(c, None))
            .unwrap_or(IntFact::TOP),
        MonoType::Generic { name, args } => {
            let self_bound = args.is_empty()
                || matches!(
                    (args.as_slice(), declared_name),
                    ([MonoType::TypeRef(arg_var)], Some(pname)) if arg_var.bare() == pname
                );
            if !self_bound {
                return IntFact::TOP;
            }
            refinement_predicates
                .get(name.as_str())
                .or_else(|| refinement_predicates.get(name.bare()))
                .and_then(|(_, constraint)| constraint.as_ref())
                .map(|c| extract_constraint_int_fact(c, None))
                .unwrap_or(IntFact::TOP)
        }
        _ => IntFact::TOP,
    }
}

fn collect_const_expr_named_vars(
    expr: &ConstExpr,
    out: &mut HashSet<String>,
) {
    match expr {
        ConstExpr::NamedVar(name) => {
            out.insert(name.clone());
        }
        ConstExpr::BinOp { left, right, .. } => {
            collect_const_expr_named_vars(left, out);
            collect_const_expr_named_vars(right, out);
        }
        ConstExpr::UnOp { expr, .. } => collect_const_expr_named_vars(expr, out),
        ConstExpr::Call { args, .. } => {
            for arg in args {
                collect_const_expr_named_vars(arg, out);
            }
        }
        ConstExpr::If {
            condition,
            then_branch,
            else_branch,
        } => {
            collect_const_expr_named_vars(condition, out);
            collect_const_expr_named_vars(then_branch, out);
            collect_const_expr_named_vars(else_branch, out);
        }
        ConstExpr::Range { start, end } => {
            collect_const_expr_named_vars(start, out);
            collect_const_expr_named_vars(end, out);
        }
        ConstExpr::FieldPath { base, .. } => collect_const_expr_named_vars(base, out),
        ConstExpr::Lit(_) | ConstExpr::Var(_) => {}
    }
}

fn eval_const_int(expr: &ConstExpr) -> Option<i128> {
    match expr {
        ConstExpr::Lit(TypeConstValue::Int(n)) => Some(*n),
        ConstExpr::UnOp {
            op: UnOp::Neg,
            expr,
        } => eval_const_int(expr).and_then(|v| v.checked_neg()),
        _ => None,
    }
}

fn extract_unary_constraint_fact(
    expr: &ConstExpr,
    var: &str,
) -> IntFact {
    let ConstExpr::BinOp { op, left, right } = expr else {
        return IntFact::TOP;
    };
    if *op == BinOp::And {
        return extract_unary_constraint_fact(left, var)
            .meet(extract_unary_constraint_fact(right, var));
    }
    let cmp = match op {
        BinOp::Lt => CmpKind::Lt,
        BinOp::Le => CmpKind::Le,
        BinOp::Gt => CmpKind::Gt,
        BinOp::Ge => CmpKind::Ge,
        BinOp::Eq => CmpKind::Eq,
        BinOp::Ne => CmpKind::Ne,
        _ => return IntFact::TOP,
    };
    let apply_cmp = |k: CmpKind, c: i128| -> IntFact {
        if !(I64_MIN..=I64_MAX).contains(&c) {
            return IntFact::TOP;
        }
        match k {
            CmpKind::Lt => IntFact::TOP.refine_lt(c),
            CmpKind::Le => IntFact::TOP.refine_le(c),
            CmpKind::Gt => IntFact::TOP.refine_gt(c),
            CmpKind::Ge => IntFact::TOP.refine_ge(c),
            CmpKind::Eq => IntFact::from_const(c),
            CmpKind::Ne if c == 0 => IntFact::TOP.refine_ne_zero(),
            CmpKind::Ne => IntFact::TOP,
        }
    };
    match (left.as_ref(), right.as_ref()) {
        (ConstExpr::NamedVar(name), rhs) if name == var => {
            eval_const_int(rhs).map_or(IntFact::TOP, |c| apply_cmp(cmp, c))
        }
        (lhs, ConstExpr::NamedVar(name)) if name == var => {
            eval_const_int(lhs).map_or(IntFact::TOP, |c| apply_cmp(cmp.swap(), c))
        }
        _ => IntFact::TOP,
    }
}

/// 单调有界循环归纳变量信息（仅用于循环头安全区间不变量）。
#[derive(Debug, Clone, Copy)]
struct LoopInductionBound {
    /// 单步正增量（`step > 0`）。
    step: i128,
    /// 循环守卫给出的常量上界（`slot <= guard_hi` 进入循环体；`None` 表示非常量上界如 `xs.length`）。
    guard_hi: Option<i128>,
}

/// 分析单个函数，产出所有可安全消除的运行时检查点。
pub(super) fn analyze_function_pgo(
    function: &FunctionIR,
    instructions: &[&Instruction],
    block_starts: &[usize],
    refinement_predicates: &HashMap<String, (MonoType, Option<ConstExpr>)>,
) -> PgoFacts {
    let mut facts = PgoFacts::default();
    if instructions.is_empty() {
        return facts;
    }

    let FunctionBody::Code { locals, .. } = &function.body else {
        return facts;
    };

    // 1. 收集声明期静态精化事实（参数 + 局部槽；仅认声明头身份 `declared_name`）。
    let mut entry_state = BlockState::default();
    for (idx, param_ty) in function.params.iter().enumerate() {
        let declared_name = locals
            .get(idx)
            .and_then(|slot| slot.declared_name.as_deref());
        let f = extract_param_int_fact(param_ty, declared_name, refinement_predicates);
        if f != IntFact::TOP {
            entry_state.set_fact(BoundKey::Arg(idx), f);
        }
    }
    let declared_local_facts: Vec<IntFact> = locals
        .iter()
        .map(|slot| extract_refined_int_fact(&slot.ty, slot.declared_name.as_deref()))
        .collect();
    for (slot, &f) in declared_local_facts.iter().enumerate() {
        if f != IntFact::TOP {
            entry_state.set_fact(BoundKey::Local(slot), f);
        }
    }

    // 2. 构建真实 CFG 基本块区间与块索引映射。
    let mut starts: Vec<usize> = if block_starts.is_empty() {
        vec![0]
    } else {
        block_starts
            .iter()
            .copied()
            .filter(|&s| s < instructions.len())
            .collect()
    };
    if starts.first().copied() != Some(0) {
        starts.insert(0, 0);
    }
    starts.sort_unstable();
    starts.dedup();

    let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(starts.len());
    for i in 0..starts.len() {
        let start = starts[i];
        let end = starts.get(i + 1).copied().unwrap_or(instructions.len());
        if start < end {
            ranges.push((start, end));
        }
    }
    let block_count = ranges.len();
    if block_count == 0 {
        return facts;
    }
    let mut flat_to_block: HashMap<usize, usize> = HashMap::with_capacity(block_count);
    for (b_idx, &(start, _)) in ranges.iter().enumerate() {
        flat_to_block.insert(start, b_idx);
    }

    // 3. 预构建 CFG 边表与回边信息。
    let mut succs: Vec<Vec<(usize, Option<BranchGuard>)>> = vec![Vec::new(); block_count];
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); block_count];
    let mut loop_backedge_max_pred: HashMap<usize, usize> = HashMap::new();

    for (b_idx, &(start, end)) in ranges.iter().enumerate() {
        // 识别块内比较指令，供块尾条件跳转构造精确守卫；
        // 若比较之后、跳转之前有任何指令改写了守卫引用的局部槽或值，则该守卫失效（防过期守卫）。
        let mut cmps: HashMap<u32, BranchGuard> = HashMap::new();
        for &instr in &instructions[start..end] {
            for def in instr.def_operands() {
                match def {
                    Operand::Local(slot) => {
                        cmps.retain(|_, g| {
                            g.lhs != GuardOperand::Key(BoundKey::Local(*slot))
                                && g.rhs != GuardOperand::Key(BoundKey::Local(*slot))
                        });
                    }
                    Operand::Value(v) => {
                        cmps.remove(&v.0);
                        cmps.retain(|_, g| {
                            g.lhs != GuardOperand::Key(BoundKey::Value(v.0))
                                && g.rhs != GuardOperand::Key(BoundKey::Value(v.0))
                        });
                    }
                    _ => {}
                }
            }
            if let Some((vid, guard)) = extract_cmp_guard(instr) {
                cmps.insert(vid, guard);
            }
        }
        let fallthrough = if b_idx + 1 < block_count {
            Some(b_idx + 1)
        } else {
            None
        };
        let mut add_edge = |to_b: usize, guard: Option<BranchGuard>| {
            succs[b_idx].push((to_b, guard));
            preds[to_b].push(b_idx);
            if b_idx >= to_b {
                loop_backedge_max_pred
                    .entry(to_b)
                    .and_modify(|m| *m = (*m).max(b_idx))
                    .or_insert(b_idx);
            }
        };
        match instructions[end - 1] {
            Instruction::Jmp { target, .. } => {
                if let Some(&dst_b) = flat_to_block.get(target) {
                    add_edge(dst_b, None);
                }
            }
            Instruction::JmpIf { cond, target, .. } => {
                let guard = match cond {
                    Operand::Value(id) => cmps.get(&id.0).copied(),
                    _ => None,
                };
                match (flat_to_block.get(target).copied(), fallthrough) {
                    (Some(dst_b), Some(ft_b)) if dst_b == ft_b => {
                        // 跳转目标与 fallthrough 为同一块时，真假分支汇聚为无守卫边，绝不伪造分支条件。
                        add_edge(dst_b, None);
                    }
                    (dst_opt, ft_opt) => {
                        if let Some(dst_b) = dst_opt {
                            add_edge(dst_b, guard);
                        }
                        if let Some(ft_b) = ft_opt {
                            let neg = guard.map(|g| BranchGuard {
                                kind: g.kind.negate(),
                                lhs: g.lhs,
                                rhs: g.rhs,
                            });
                            add_edge(ft_b, neg);
                        }
                    }
                }
            }
            Instruction::JmpIfNot { cond, target, .. } => {
                let guard = match cond {
                    Operand::Value(id) => cmps.get(&id.0).copied(),
                    _ => None,
                };
                match (flat_to_block.get(target).copied(), fallthrough) {
                    (Some(dst_b), Some(ft_b)) if dst_b == ft_b => {
                        add_edge(dst_b, None);
                    }
                    (dst_opt, ft_opt) => {
                        if let Some(dst_b) = dst_opt {
                            let neg = guard.map(|g| BranchGuard {
                                kind: g.kind.negate(),
                                lhs: g.lhs,
                                rhs: g.rhs,
                            });
                            add_edge(dst_b, neg);
                        }
                        if let Some(ft_b) = ft_opt {
                            add_edge(ft_b, guard);
                        }
                    }
                }
            }
            Instruction::Ret { .. } => {}
            _ => {
                if let Some(ft_b) = fallthrough {
                    add_edge(ft_b, None);
                }
            }
        }
    }

    // 4. 针对每个含回边的循环头，预先识别循环体修改的槽集合与安全单调归纳变量。
    let mut loop_written_locals: HashMap<usize, HashSet<usize>> = HashMap::new();
    let mut loop_mutates_vec_len: HashMap<usize, bool> = HashMap::new();
    let mut loop_induction_bounds: HashMap<(usize, usize), LoopInductionBound> = HashMap::new();

    for (&head_b, &max_pred_b) in &loop_backedge_max_pred {
        let mut written = HashSet::new();
        let mut mutates_vec = false;
        for &(s, e) in &ranges[head_b..=max_pred_b] {
            for &instr in &instructions[s..e] {
                for def in instr.def_operands() {
                    if let Operand::Local(slot) = def {
                        written.insert(*slot);
                    }
                }
                if instr_may_mutate_vec_length(instr) {
                    mutates_vec = true;
                }
            }
        }
        for &slot in &written {
            if let Some(bound) = detect_monotonic_induction(
                head_b,
                max_pred_b,
                slot,
                &ranges,
                instructions,
                &succs,
                &preds,
            ) {
                loop_induction_bounds.insert((head_b, slot), bound);
            }
        }
        loop_written_locals.insert(head_b, written);
        loop_mutates_vec_len.insert(head_b, mutates_vec);
    }

    // 5. 前向数据流传播（每块基于其所有非回边前驱 + 循环不变量计算入口状态，
    //    普通前向块在所有前驱就绪后合并；多轮收敛保证无遗漏且必停机）。
    let mut block_in: Vec<Option<BlockState>> = vec![None; block_count];
    let mut block_out_edges: Vec<HashMap<usize, BlockState>> = vec![HashMap::new(); block_count];
    block_in[0] = Some(entry_state);

    for _round in 0..8 {
        let mut changed = false;
        for b_idx in 0..block_count {
            let next_in = if b_idx == 0 {
                block_in[0].clone()
            } else if let Some(&max_pred_b) = loop_backedge_max_pred.get(&b_idx) {
                let _ = max_pred_b;
                // 循环头：用所有前向入口边（pred < b_idx）构造入口基线，并对循环体写入槽
                // 应用严格归纳不变量或保守退回声明类型精化界（绝不盲目信任未验证回边）。
                let entry_preds: Vec<BlockState> = preds[b_idx]
                    .iter()
                    .copied()
                    .filter(|&p| p < b_idx)
                    .filter_map(|p| block_out_edges[p].get(&b_idx).cloned())
                    .collect();
                let expected_entry_preds = preds[b_idx].iter().filter(|&&p| p < b_idx).count();
                if entry_preds.is_empty() || entry_preds.len() < expected_entry_preds {
                    None
                } else {
                    let mut joined = BlockState::join_all(&entry_preds);
                    if loop_mutates_vec_len.get(&b_idx).copied().unwrap_or(true) {
                        joined.kill_all_vec_lengths();
                    }
                    if let Some(written) = loop_written_locals.get(&b_idx) {
                        for &slot in written {
                            let declared = declared_local_facts
                                .get(slot)
                                .copied()
                                .unwrap_or(IntFact::TOP);
                            let init_fact = joined
                                .fact_of_key(BoundKey::Local(slot))
                                .unwrap_or(IntFact::TOP);
                            joined.kill_local(slot, declared);
                            if let Some(ind) = loop_induction_bounds.get(&(b_idx, slot)) {
                                // 单调递增归纳变量：入口下界 lo0 在循环体内恒成立；
                                // 若有常量上界 guard_hi 且 guard_hi + step <= I64_MAX，
                                // 则在循环头处满足 [lo0, max(init_hi, guard_hi + step)]。
                                if init_fact.lo > I64_MIN || init_fact.lo == 0 {
                                    let hi = match ind.guard_hi {
                                        Some(gh)
                                            if gh
                                                .checked_add(ind.step)
                                                .is_some_and(|v| v <= I64_MAX) =>
                                        {
                                            init_fact.hi.max(gh + ind.step)
                                        }
                                        _ => I64_MAX,
                                    };
                                    let inv = IntFact {
                                        lo: init_fact.lo,
                                        hi,
                                        non_zero: init_fact.lo > 0,
                                    }
                                    .meet(declared);
                                    joined.set_fact(BoundKey::Local(slot), inv);
                                }
                            }
                        }
                    }
                    Some(joined)
                }
            } else {
                // 普通前向汇合块：要求全部前驱均已有输出状态后再取交集/并集，杜绝未就绪前驱假精化。
                let all_preds = &preds[b_idx];
                if all_preds.is_empty() {
                    None
                } else {
                    let mut incoming_states = Vec::with_capacity(all_preds.len());
                    let mut ready = true;
                    for &p in all_preds {
                        if let Some(st) = block_out_edges[p].get(&b_idx) {
                            incoming_states.push(st.clone());
                        } else {
                            ready = false;
                            break;
                        }
                    }
                    if ready {
                        Some(BlockState::join_all(&incoming_states))
                    } else {
                        None
                    }
                }
            };

            let Some(mut state) = next_in else {
                continue;
            };
            if block_in[b_idx].as_ref() != Some(&state) {
                block_in[b_idx] = Some(state.clone());
                changed = true;
            }

            let (start, end) = ranges[b_idx];
            for &instr in &instructions[start..end] {
                transfer_instruction(instr, &mut state, &declared_local_facts, None);
            }
            let mut next_out_edges: HashMap<usize, BlockState> = HashMap::new();
            for &(dst_b, guard) in &succs[b_idx] {
                let mut edge_state = state.clone();
                if let Some(g) = guard {
                    edge_state.apply_guard(g);
                }
                next_out_edges
                    .entry(dst_b)
                    .and_modify(|prev| {
                        *prev = BlockState::join_all(&[prev.clone(), edge_state.clone()]);
                    })
                    .or_insert(edge_state);
            }
            if block_out_edges[b_idx] != next_out_edges {
                block_out_edges[b_idx] = next_out_edges;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // 6. 最终一趟在收敛状态上逐指令收集可证明消除的检查点。
    for (b_idx, &(start, end)) in ranges.iter().enumerate() {
        let Some(mut state) = block_in[b_idx].clone() else {
            continue;
        };
        for (offset, &instr) in instructions[start..end].iter().enumerate() {
            let idx = start + offset;
            transfer_instruction(
                instr,
                &mut state,
                &declared_local_facts,
                Some((idx, &mut facts)),
            );
        }
    }

    facts
}

/// 判断指令是否可能改变某个 `Vec` 的长度（保守别名守卫）。
fn instr_may_mutate_vec_length(instr: &Instruction) -> bool {
    match instr {
        Instruction::StoreIndex { .. } => true,
        Instruction::Call { func, .. } => !matches!(
            func,
            Operand::Const(ConstValue::String(name))
                if matches!(
                    name.as_str(),
                    "std.list.len"
                        | "std.list.get"
                        | "std.assert.assert"
                        | "std.io.println"
                )
        ),
        Instruction::CallDyn { .. } => true,
        _ => false,
    }
}

/// 识别循环体内的单调递增归纳变量：
/// 1. 整个循环体 `[head_b..=max_pred_b]` 内对 `Local(slot)` 仅有恰好 1 次写入；
/// 2. 该写入形式为 `cur = Load Local(slot); next = Add(cur, Const(step))`（`step > 0`），
///    `Store/Move/Load Local(slot) <- next`，中间未改写 `slot`；
/// 3. 若循环头 `head_b` 经 `Lt(slot, C)` / `Le(slot, C)` 守卫进入循环体，提取常量上界 `guard_hi`。
fn detect_monotonic_induction(
    head_b: usize,
    max_pred_b: usize,
    slot: usize,
    ranges: &[(usize, usize)],
    instructions: &[&Instruction],
    succs: &[Vec<(usize, Option<BranchGuard>)>],
    preds: &[Vec<usize>],
) -> Option<LoopInductionBound> {
    // 正规单入口自然循环守卫：循环体非头块不得有来自循环外部的直跳前驱（排除不可约 CFG）。
    for block_preds in &preds[(head_b + 1)..=max_pred_b] {
        if block_preds.iter().any(|&p| p < head_b || p > max_pred_b) {
            return None;
        }
    }
    let mut write_sites: Vec<(usize, usize)> = Vec::new();
    for (b_offset, &(s, e)) in ranges[head_b..=max_pred_b].iter().enumerate() {
        let b = head_b + b_offset;
        for (i_offset, &instr) in instructions[s..e].iter().enumerate() {
            if instr
                .def_operands()
                .iter()
                .any(|op| matches!(op, Operand::Local(l) if *l == slot))
            {
                write_sites.push((b, s + i_offset));
            }
        }
    }
    if write_sites.len() != 1 {
        return None;
    }
    let (write_b, write_idx) = write_sites[0];
    // 写入点必须位于循环体（非循环头），且在删去循环头 `head_b` 的子图
    // `(head_b + 1)..=max_pred_b` 内不可由自身经非空路径再次到达（排除内层循环多次递增）。
    if write_b == head_b
        || is_block_self_reachable_without_header(write_b, head_b, max_pred_b, succs)
    {
        return None;
    }
    let (wb_start, _) = ranges[write_b];
    let next_val = match instructions[write_idx] {
        Instruction::Store {
            dst: Operand::Local(l),
            src: Operand::Value(v),
            ..
        }
        | Instruction::Move {
            dst: Operand::Local(l),
            src: Operand::Value(v),
            ..
        }
        | Instruction::Load {
            dst: Operand::Local(l),
            src: Operand::Value(v),
            ..
        } if *l == slot => *v,
        _ => return None,
    };

    // 在同块内找到 `next_val = Add(cur_op, Const(step))`（step > 0）
    let mut step_found: Option<(Operand, i128)> = None;
    for &instr in &instructions[wb_start..write_idx] {
        if let Instruction::Add {
            dst: Operand::Value(dst_v),
            lhs,
            rhs,
            ..
        } = instr
        {
            if *dst_v == next_val {
                match (lhs, rhs) {
                    (other, Operand::Const(ConstValue::Int(step)))
                    | (Operand::Const(ConstValue::Int(step)), other)
                        if *step > 0 && *step <= I64_MAX =>
                    {
                        step_found = Some((other.clone(), *step));
                    }
                    _ => return None,
                }
            }
        }
    }
    let (cur_op, step) = step_found?;

    // 验证 `cur_op` 直接来自 `Local(slot)`（直接操作数或同块 `Load Local(slot)`）
    let cur_from_slot = match cur_op {
        Operand::Local(l) => l == slot,
        Operand::Value(cur_v) => instructions[wb_start..write_idx].iter().any(|instr| {
            matches!(
                instr,
                Instruction::Load {
                    dst: Operand::Value(d),
                    src: Operand::Local(l),
                    ..
                } | Instruction::Move {
                    dst: Operand::Value(d),
                    src: Operand::Local(l),
                    ..
                } if *d == cur_v && *l == slot
            )
        }),
        _ => false,
    };
    if !cur_from_slot {
        return None;
    }

    // 尝试从循环头进入循环体（target in head_b..=max_pred_b）的守卫边提取常量上界。
    // 只有当所有进入循环体的边都满足同一个常量上界时才记录 guard_hi。
    let mut head_local_alias: HashMap<u32, usize> = HashMap::new();
    let (hs, he) = ranges[head_b];
    for &instr in &instructions[hs..he] {
        if let Instruction::Load {
            dst: Operand::Value(v),
            src: Operand::Local(l),
            ..
        } = instr
        {
            head_local_alias.insert(v.0, *l);
        }
    }

    let mut guard_hi: Option<i128> = None;
    let mut body_edge_count = 0usize;
    let mut guarded_body_edges = 0usize;
    for &(dst_b, guard) in &succs[head_b] {
        if dst_b < head_b || dst_b > max_pred_b {
            continue;
        }
        body_edge_count += 1;
        if let Some(g) = guard {
            let ub = extract_slot_const_upper_bound(g, slot, &head_local_alias);
            if let Some(ub_val) = ub {
                guarded_body_edges += 1;
                guard_hi = Some(match guard_hi {
                    Some(prev) => prev.max(ub_val),
                    None => ub_val,
                });
            }
        }
    }
    if body_edge_count == 0 || guarded_body_edges != body_edge_count {
        guard_hi = None;
    }

    Some(LoopInductionBound { step, guard_hi })
}

/// 检查在删去外层循环头 `head_b` 后的循环体子图 `(head_b + 1)..=max_pred_b` 内，
/// `target_b` 是否存在非空路径回到自身（即位于内层循环中、单次外层迭代可执行多次）。
fn is_block_self_reachable_without_header(
    target_b: usize,
    head_b: usize,
    max_pred_b: usize,
    succs: &[Vec<(usize, Option<BranchGuard>)>],
) -> bool {
    let mut visited = HashSet::new();
    let mut stack = Vec::new();
    for &(next, _) in &succs[target_b] {
        if next == target_b {
            return true;
        }
        if next > head_b && next <= max_pred_b && visited.insert(next) {
            stack.push(next);
        }
    }
    while let Some(cur) = stack.pop() {
        for &(next, _) in &succs[cur] {
            if next == target_b {
                return true;
            }
            if next > head_b && next <= max_pred_b && visited.insert(next) {
                stack.push(next);
            }
        }
    }
    false
}

fn extract_slot_const_upper_bound(
    guard: BranchGuard,
    slot: usize,
    alias: &HashMap<u32, usize>,
) -> Option<i128> {
    let matches_slot = |op: GuardOperand| -> bool {
        match op {
            GuardOperand::Key(BoundKey::Local(l)) => l == slot,
            GuardOperand::Key(BoundKey::Value(v)) => alias.get(&v) == Some(&slot),
            _ => false,
        }
    };
    if matches_slot(guard.lhs) {
        if let GuardOperand::Const(c) = guard.rhs {
            return match guard.kind {
                CmpKind::Lt => c.checked_sub(1),
                CmpKind::Le => Some(c),
                _ => None,
            };
        }
    }
    if matches_slot(guard.rhs) {
        if let GuardOperand::Const(c) = guard.lhs {
            return match guard.kind.swap() {
                CmpKind::Lt => c.checked_sub(1),
                CmpKind::Le => Some(c),
                _ => None,
            };
        }
    }
    None
}

fn to_guard_operand(op: &Operand) -> Option<GuardOperand> {
    match op {
        // 越域常量不能 clamp 后参与推理：`2^63` 在发射层以 `i64::MIN` 位形装载。
        Operand::Const(ConstValue::Int(c)) if (I64_MIN..=I64_MAX).contains(c) => {
            Some(GuardOperand::Const(*c))
        }
        _ => BoundKey::from_operand(op).map(GuardOperand::Key),
    }
}

fn extract_cmp_guard(instr: &Instruction) -> Option<(u32, BranchGuard)> {
    let (dst, kind, lhs, rhs) = match instr {
        Instruction::Lt { dst, lhs, rhs, .. } => (dst, CmpKind::Lt, lhs, rhs),
        Instruction::Le { dst, lhs, rhs, .. } => (dst, CmpKind::Le, lhs, rhs),
        Instruction::Gt { dst, lhs, rhs, .. } => (dst, CmpKind::Gt, lhs, rhs),
        Instruction::Ge { dst, lhs, rhs, .. } => (dst, CmpKind::Ge, lhs, rhs),
        Instruction::Eq { dst, lhs, rhs, .. } => (dst, CmpKind::Eq, lhs, rhs),
        Instruction::Ne { dst, lhs, rhs, .. } => (dst, CmpKind::Ne, lhs, rhs),
        _ => return None,
    };
    let Operand::Value(id) = dst else {
        return None;
    };
    let lhs = to_guard_operand(lhs)?;
    let rhs = to_guard_operand(rhs)?;
    Some((id.0, BranchGuard { kind, lhs, rhs }))
}

/// 单条指令的抽象转移；当 `record` 为 `Some((instr_index, facts))` 时顺带登记可消除的检查点。
fn transfer_instruction(
    instr: &Instruction,
    state: &mut BlockState,
    declared_local_facts: &[IntFact],
    mut record: Option<(usize, &mut PgoFacts)>,
) {
    match instr {
        Instruction::Move { dst, src, .. }
        | Instruction::Load { dst, src, .. }
        | Instruction::Store { dst, src, .. } => {
            let src_fact = state.fact_of_operand(src);
            let src_vec_len = match src {
                Operand::Value(v) => state.vec_len_of.get(&v.0).copied(),
                _ => None,
            };
            let src_lt_vecs: Vec<BoundKey> = BoundKey::from_operand(src)
                .map(|sk| {
                    state
                        .lt_vec_len
                        .iter()
                        .filter(|(ik, _)| *ik == sk)
                        .map(|(_, vk)| *vk)
                        .collect()
                })
                .unwrap_or_default();

            match dst {
                Operand::Local(slot) => {
                    let declared = declared_local_facts
                        .get(*slot)
                        .copied()
                        .unwrap_or(IntFact::TOP);
                    state.kill_local(*slot, declared);
                    let merged = src_fact.meet(declared);
                    state.set_fact(BoundKey::Local(*slot), merged);
                    for vk in src_lt_vecs {
                        state.lt_vec_len.insert((BoundKey::Local(*slot), vk));
                    }
                }
                Operand::Value(id) => {
                    state.set_fact(BoundKey::Value(id.0), src_fact);
                    if let Operand::Local(slot) = src {
                        state.local_alias.insert(id.0, *slot);
                    }
                    if let Some(vk) = src_vec_len {
                        state.vec_len_of.insert(id.0, vk);
                    }
                    for vk in src_lt_vecs {
                        state.lt_vec_len.insert((BoundKey::Value(id.0), vk));
                    }
                }
                _ => {}
            }
        }
        Instruction::Add { dst, lhs, rhs, .. } => {
            let a = state.fact_of_operand(lhs);
            let b = state.fact_of_operand(rhs);
            let out_fact = match (a.lo.checked_add(b.lo), a.hi.checked_add(b.hi)) {
                (Some(lo), Some(hi)) if lo >= I64_MIN && hi <= I64_MAX => {
                    if let Some((idx, facts)) = record.as_mut() {
                        facts.no_overflow_arith.insert(*idx);
                    }
                    IntFact {
                        lo,
                        hi,
                        non_zero: lo > 0 || hi < 0,
                    }
                }
                _ => IntFact::TOP,
            };
            write_dst_int(dst, out_fact, state, declared_local_facts);
        }
        Instruction::Sub { dst, lhs, rhs, .. } => {
            let a = state.fact_of_operand(lhs);
            let b = state.fact_of_operand(rhs);
            let out_fact = match (a.lo.checked_sub(b.hi), a.hi.checked_sub(b.lo)) {
                (Some(lo), Some(hi)) if lo >= I64_MIN && hi <= I64_MAX => {
                    if let Some((idx, facts)) = record.as_mut() {
                        facts.no_overflow_arith.insert(*idx);
                    }
                    IntFact {
                        lo,
                        hi,
                        non_zero: lo > 0 || hi < 0,
                    }
                }
                _ => IntFact::TOP,
            };
            write_dst_int(dst, out_fact, state, declared_local_facts);
        }
        Instruction::Mul { dst, lhs, rhs, .. } => {
            let a = state.fact_of_operand(lhs);
            let b = state.fact_of_operand(rhs);
            let corners = [
                a.lo.checked_mul(b.lo),
                a.lo.checked_mul(b.hi),
                a.hi.checked_mul(b.lo),
                a.hi.checked_mul(b.hi),
            ];
            let out_fact = if corners
                .iter()
                .all(|c| c.is_some_and(|v| (I64_MIN..=I64_MAX).contains(&v)))
            {
                let vals: Vec<i128> = corners.into_iter().map(|c| c.unwrap()).collect();
                let lo = *vals.iter().min().unwrap();
                let hi = *vals.iter().max().unwrap();
                if let Some((idx, facts)) = record.as_mut() {
                    facts.no_overflow_arith.insert(*idx);
                }
                IntFact {
                    lo,
                    hi,
                    non_zero: lo > 0 || hi < 0,
                }
            } else {
                IntFact::TOP
            };
            write_dst_int(dst, out_fact, state, declared_local_facts);
        }
        Instruction::Div { dst, lhs, rhs, .. } | Instruction::Mod { dst, lhs, rhs, .. } => {
            let a = state.fact_of_operand(lhs);
            let b = state.fact_of_operand(rhs);
            if let Some((idx, facts)) = record.as_mut() {
                if b.is_non_zero() {
                    facts.no_div_zero.insert(*idx);
                }
                if a.lo > I64_MIN || b.cannot_be_neg_one() {
                    facts.no_div_overflow.insert(*idx);
                }
            }
            // 取模在正除数下结果严格落在 [0, b.hi - 1]（YaoXiang floor-mod 语义：余数符号随除数）。
            let out_fact = if matches!(instr, Instruction::Mod { .. }) && b.lo > 0 {
                IntFact {
                    lo: 0,
                    hi: (b.hi - 1).max(0),
                    non_zero: false,
                }
            } else if matches!(instr, Instruction::Div { .. }) && a.lo >= 0 && b.lo > 0 {
                IntFact {
                    lo: 0,
                    hi: a.hi / b.lo,
                    non_zero: false,
                }
            } else {
                IntFact::TOP
            };
            write_dst_int(dst, out_fact, state, declared_local_facts);
        }
        Instruction::StringLength { dst, src, .. } => {
            // 容器长度恒为非负整数 [0, I64_MAX]。
            let non_neg = IntFact {
                lo: 0,
                hi: I64_MAX,
                non_zero: false,
            };
            write_dst_int(dst, non_neg, state, declared_local_facts);
            if let Operand::Value(id) = dst {
                if let Some(vec_key) = state.canonical_key(src) {
                    state.vec_len_of.insert(id.0, vec_key);
                }
            }
        }
        Instruction::LoadIndex {
            dst, src, index, ..
        } => {
            let idx_fact = state.fact_of_operand(index);
            if idx_fact.lo >= 0 && state.is_lt_vec_len(index, src) {
                if let Some((idx, facts)) = record.as_mut() {
                    facts.in_bounds_vec_reads.insert(*idx);
                }
            }
            write_dst_int(dst, IntFact::TOP, state, declared_local_facts);
        }
        Instruction::StoreIndex { dst, index, .. } => {
            let idx_fact = state.fact_of_operand(index);
            let strict_in_bounds = idx_fact.lo >= 0 && state.is_lt_vec_len(index, dst);
            if strict_in_bounds {
                if let Some((idx, facts)) = record.as_mut() {
                    facts.in_bounds_vec_writes.insert(*idx);
                }
                // 严格 `< len` 的原地写不会改变容器长度，无需清空 vec_len_of / lt_vec_len。
            } else {
                // 可能触发 `index == len` append 扩容，保守清空所有容器长度关系。
                state.kill_all_vec_lengths();
            }
        }
        Instruction::Call {
            dst, func, args, ..
        } => {
            let fn_name = match func {
                Operand::Const(ConstValue::String(name)) => Some(name.as_str()),
                _ => None,
            };
            match fn_name {
                Some("std.list.len") if args.len() == 1 => {
                    if let Some(d) = dst {
                        let non_neg = IntFact {
                            lo: 0,
                            hi: I64_MAX,
                            non_zero: false,
                        };
                        write_dst_int(d, non_neg, state, declared_local_facts);
                        if let Operand::Value(id) = d {
                            if let Some(vec_key) = state.canonical_key(&args[0]) {
                                state.vec_len_of.insert(id.0, vec_key);
                            }
                        }
                    }
                }
                Some("std.list.get") if args.len() == 2 => {
                    let idx_fact = state.fact_of_operand(&args[1]);
                    if idx_fact.lo >= 0 && state.is_lt_vec_len(&args[1], &args[0]) {
                        if let Some((idx, facts)) = record.as_mut() {
                            facts.in_bounds_vec_reads.insert(*idx);
                        }
                    }
                    if let Some(d) = dst {
                        write_dst_int(d, IntFact::TOP, state, declared_local_facts);
                    }
                }
                Some("std.list.set") if args.len() == 3 => {
                    let idx_fact = state.fact_of_operand(&args[1]);
                    if idx_fact.lo >= 0 && state.is_lt_vec_len(&args[1], &args[0]) {
                        if let Some((idx, facts)) = record.as_mut() {
                            facts.in_bounds_vec_writes.insert(*idx);
                        }
                    }
                    // `std.list.set` 返回新 Vec 句柄，原槽长度未缩短，但结果是新对象。
                    if let Some(d) = dst {
                        write_dst_int(d, IntFact::TOP, state, declared_local_facts);
                    }
                }
                Some("std.assert.assert" | "std.io.println") => {
                    if let Some(d) = dst {
                        write_dst_int(d, IntFact::TOP, state, declared_local_facts);
                    }
                }
                _ => {
                    state.kill_all_vec_lengths();
                    if let Some(d) = dst {
                        write_dst_int(d, IntFact::TOP, state, declared_local_facts);
                    }
                }
            }
        }
        other => {
            if matches!(other, Instruction::CallDyn { .. }) {
                state.kill_all_vec_lengths();
            }
            for def in other.def_operands() {
                write_dst_int(def, IntFact::TOP, state, declared_local_facts);
            }
        }
    }
}

fn write_dst_int(
    dst: &Operand,
    fact: IntFact,
    state: &mut BlockState,
    declared_local_facts: &[IntFact],
) {
    match dst {
        Operand::Local(slot) => {
            let declared = declared_local_facts
                .get(*slot)
                .copied()
                .unwrap_or(IntFact::TOP);
            state.kill_local(*slot, declared);
            state.set_fact(BoundKey::Local(*slot), fact.meet(declared));
        }
        Operand::Value(id) => {
            state.set_fact(BoundKey::Value(id.0), fact);
        }
        _ => {}
    }
}
