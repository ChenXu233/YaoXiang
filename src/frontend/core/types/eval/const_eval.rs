//! RFC-011 Const泛型支持
//!
//! 提供Const泛型的编译期求值和尺寸计算能力。
//!
//! # 示例
//! ```yaoxiang
//! type Array[T, N: Int] = {
//!     data: T[N],
//!     length: N,
//! }
//!
//! const SIZE: Int = factorial(5)  # 120
//!
//! type IntArray[10] = Array[Int, 10]
//! ```

// 重新导出主要类型
use crate::ast::{BinOp as AstBinOp, Expr, UnOp as AstUnOp};
use crate::frontend::core::lexer::tokens::Literal;
use crate::frontend::core::sema::proof::budget::BudgetTracker;
use crate::frontend::core::sema::proof::verdict::{
    DisproofKind, DisproofModel, ProofFailure, UnprovenReason, UnprovenSubject,
};
use crate::frontend::core::types::ConstValue;
use crate::util::diagnostic::codes::ErrorCodeDefinition;
use crate::util::diagnostic::Diagnostic;

/// Const泛型求值结果
#[derive(Debug, Clone, PartialEq)]
pub struct ConstGenericResult {
    /// 求值结果
    pub value: ConstValue,

    /// 是否是编译期常量
    pub is_const: bool,
}

impl ConstGenericResult {
    /// 创建新的结果
    pub fn new(
        value: ConstValue,
        is_const: bool,
    ) -> Self {
        Self { value, is_const }
    }

    /// 检查是否是常量
    pub fn is_const(&self) -> bool {
        self.is_const
    }

    /// 获取整数值
    pub fn as_int(&self) -> Option<i128> {
        match &self.value {
            ConstValue::Int(n) => Some(*n),
            _ => None,
        }
    }

    /// 获取布尔值
    pub fn as_bool(&self) -> Option<bool> {
        match &self.value {
            ConstValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

// ConstGenericEval
/// RFC-011 Const泛型求值
///
/// 实现Const泛型的编译期求值。
///
/// 支持：
/// - Const表达式求值
/// - Const函数调用
/// - Const参数替换
use std::collections::HashMap;

/// 将 AST Expr 转换为 const_data::ConstExpr
///
/// 只支持常量约束表达式：字面量、变量引用、二元运算、一元运算。
/// 其他表达式（函数调用、if、match 等）返回 None。
/// 块 → 常量表达式：只认「单语句即返回值」（`{ expr }` 归一后是 `return expr`）。
///
/// 多语句块（局部绑定、控制流语句）**不可转换**——返回 `None`，调用方据此不进
/// 常量函数表，类型位仍按既有路径报错。宁可少求值，不做半个解释器。
pub fn convert_block_to_const_expr(
    block: &crate::ast::Block
) -> Option<crate::frontend::core::types::const_data::ConstExpr> {
    let [stmt] = block.stmts.as_slice() else {
        return None;
    };
    match &stmt.kind {
        crate::ast::StmtKind::Return(Some(value)) => convert_body_expr_to_const_expr(value),
        // `{ n * 2 }` 这类单表达式块在解析后是表达式语句
        crate::ast::StmtKind::Expr(expr) => convert_body_expr_to_const_expr(expr),
        // 语句位的 `if`：`{ if n <= 1 { 1 } else { 2 } }`。它与表达式位的
        // `Expr::If` 是两个 AST 形态（块值由 `return` 给出），转换走同一条链式归约。
        crate::ast::StmtKind::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => convert_if_chain_to_const_expr(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
        ),
        _ => None,
    }
}

/// **函数体专用**的表达式转换（#624）：比共享的 [`convert_expr_to_const_expr`] 多认
/// 函数调用与条件表达式，叶子形态仍委托它——**不**扩大共享转换器的接受面。
///
/// 为什么必须分开：共享转换器同时服务精化约束与证明谓词的「可转换性」判据
/// （`test_return_refinement_not_checked_when_expression_unconvertible` 一类用例把
/// 「不可转换 ⇒ 不检查精化」钉成契约）。在共享层加调用/条件会把那条判据放宽，
/// 属于改变既有语义，不是本条的授权范围。
fn convert_body_expr_to_const_expr(
    expr: &Expr
) -> Option<crate::frontend::core::types::const_data::ConstExpr> {
    use crate::frontend::core::types::const_data::ConstExpr as CE;
    match expr {
        Expr::Block(block) => convert_block_to_const_expr(block),
        Expr::Return(Some(value), _) => convert_body_expr_to_const_expr(value),
        Expr::If {
            condition,
            then_branch,
            else_if_branches,
            else_branch,
            ..
        } => convert_if_chain_to_const_expr(
            condition,
            then_branch,
            else_if_branches,
            else_branch.as_deref(),
        ),
        // 常量函数调用：只认裸名被调方 + 位置实参（命名实参不在常量面内）。
        Expr::Call {
            func,
            args,
            named_args,
            ..
        } if named_args.is_empty() => {
            let Expr::Var(name, _) = func.as_ref() else {
                return None;
            };
            let args = args
                .iter()
                .map(convert_body_expr_to_const_expr)
                .collect::<Option<Vec<_>>>()?;
            Some(CE::Call {
                func: name.clone(),
                args,
            })
        }
        // 算术/比较/位运算：共享转换器的同名分支只递归它自己，会在实参里的
        // 调用处断掉——这里显式接管，递归回**函数体转换器**，叶子才走共享实现。
        Expr::BinOp {
            op, left, right, ..
        } => {
            let const_op = convert_ast_binop(op)?;
            Some(CE::BinOp {
                op: const_op,
                left: Box::new(convert_body_expr_to_const_expr(left)?),
                right: Box::new(convert_body_expr_to_const_expr(right)?),
            })
        }
        Expr::UnOp { op, expr, .. } => {
            let const_op = convert_ast_unop(op)?;
            Some(CE::UnOp {
                op: const_op,
                expr: Box::new(convert_body_expr_to_const_expr(expr)?),
            })
        }
        // 其余叶子形态（字面量 / 变量 / 字段路径）走共享转换器。
        other => convert_expr_to_const_expr(other),
    }
}

/// `if` / `else if` 链 → 嵌套 `ConstExpr::If`（求值器只有二元 `If`）。
fn convert_if_chain_to_const_expr(
    condition: &Expr,
    then_branch: &crate::ast::Block,
    else_if_branches: &[(Box<Expr>, Box<crate::ast::Block>)],
    else_branch: Option<&crate::ast::Block>,
) -> Option<crate::frontend::core::types::const_data::ConstExpr> {
    use crate::frontend::core::types::const_data::ConstExpr as CE;
    let else_expr = match else_if_branches.split_first() {
        Some(((cond, body), rest)) => {
            convert_if_chain_to_const_expr(cond, body, rest, else_branch)?
        }
        None => convert_block_to_const_expr(else_branch?)?,
    };
    Some(CE::If {
        condition: Box::new(convert_body_expr_to_const_expr(condition)?),
        then_branch: Box::new(convert_block_to_const_expr(then_branch)?),
        else_branch: Box::new(else_expr),
    })
}

pub fn convert_expr_to_const_expr(
    expr: &Expr
) -> Option<crate::frontend::core::types::const_data::ConstExpr> {
    use crate::frontend::core::types::const_data::{ConstExpr as CE, ConstValue};
    match expr {
        Expr::Lit(lit, _) => match lit {
            Literal::Int(n) => Some(CE::Lit(ConstValue::Int(*n))),
            Literal::Bool(b) => Some(CE::Lit(ConstValue::Bool(*b))),
            Literal::Float(f) => Some(CE::Lit(ConstValue::Float(*f as f32))),
            _ => None,
        },
        Expr::Var(name, _) => Some(CE::NamedVar(name.clone())),
        // RFC-027 §14.5：`b.w` 是类型级证据项，不是常量值。V1 只接受 `Var.field`；
        // 其他基座（调用/字面量/嵌套路径）返回 None，走既有「实参不可转换」诊断形态。
        Expr::FieldAccess { expr, field, .. } => match expr.as_ref() {
            Expr::Var(name, _) => Some(CE::FieldPath {
                base: Box::new(CE::NamedVar(name.clone())),
                field: field.clone(),
            }),
            _ => None,
        },
        Expr::BinOp {
            op, left, right, ..
        } => {
            let const_op = convert_ast_binop(op)?;
            Some(CE::BinOp {
                op: const_op,
                left: Box::new(convert_expr_to_const_expr(left)?),
                right: Box::new(convert_expr_to_const_expr(right)?),
            })
        }
        Expr::UnOp { op, expr, .. } => {
            let const_op = convert_ast_unop(op)?;
            Some(CE::UnOp {
                op: const_op,
                expr: Box::new(convert_expr_to_const_expr(expr)?),
            })
        }
        Expr::In {
            elem, container, ..
        } => {
            // #302：区间命题识别——保持区间，不物化（#299 §3 同款定位）。
            // 字面量形态纯语法可识别：
            //   x in a..b     ⟺ x >= a && x < b
            //   x in a..b..c  ⟺ x >= a && x < b && (x - a) % c == 0
            // 变量容器（x in r）需类型信息判定 Range，本层拿不到 → None（同现状降级，
            // 调用方守卫转换失败只减信息不中断）；变量形态留 RFC-027 管道方向锚。
            let x = convert_expr_to_const_expr(elem)?;
            match container.as_ref() {
                Expr::BinOp {
                    op: AstBinOp::Range,
                    left,
                    right,
                    ..
                } => {
                    // 解构 step 形态：左操作数本身是 Range 构造（与 ir_gen 同构）
                    let (s_expr, e_expr, step_expr) = match left.as_ref() {
                        Expr::BinOp {
                            op: AstBinOp::Range,
                            left: a,
                            right: b,
                            ..
                        } => (a.as_ref(), b.as_ref(), Some(right.as_ref())),
                        other => (other, right.as_ref(), None),
                    };
                    let s = convert_expr_to_const_expr(s_expr)?;
                    let e = convert_expr_to_const_expr(e_expr)?;
                    // bounds = x >= s && x < e
                    let bounds = CE::BinOp {
                        op: crate::frontend::core::types::const_data::BinOp::And,
                        left: Box::new(CE::BinOp {
                            op: crate::frontend::core::types::const_data::BinOp::Ge,
                            left: Box::new(x.clone()),
                            right: Box::new(s.clone()),
                        }),
                        right: Box::new(CE::BinOp {
                            op: crate::frontend::core::types::const_data::BinOp::Lt,
                            left: Box::new(x.clone()),
                            right: Box::new(e),
                        }),
                    };
                    match step_expr {
                        None => Some(bounds),
                        Some(c_expr) => {
                            let c = convert_expr_to_const_expr(c_expr)?;
                            // aligned = (x - s) % c == 0（Z3 mod 负除数可用：整除性与符号无关）
                            let aligned = CE::BinOp {
                                op: crate::frontend::core::types::const_data::BinOp::Eq,
                                left: Box::new(CE::BinOp {
                                    op: crate::frontend::core::types::const_data::BinOp::Mod,
                                    left: Box::new(CE::BinOp {
                                        op: crate::frontend::core::types::const_data::BinOp::Sub,
                                        left: Box::new(x),
                                        right: Box::new(s),
                                    }),
                                    right: Box::new(c),
                                }),
                                right: Box::new(CE::Lit(ConstValue::Int(0))),
                            };
                            Some(CE::BinOp {
                                op: crate::frontend::core::types::const_data::BinOp::And,
                                left: Box::new(bounds),
                                right: Box::new(aligned),
                            })
                        }
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn convert_ast_binop(op: &AstBinOp) -> Option<crate::frontend::core::types::const_data::BinOp> {
    use crate::frontend::core::types::const_data::BinOp;
    match op {
        AstBinOp::Add => Some(BinOp::Add),
        AstBinOp::Sub => Some(BinOp::Sub),
        AstBinOp::Mul => Some(BinOp::Mul),
        AstBinOp::Div => Some(BinOp::Div),
        AstBinOp::Mod => Some(BinOp::Mod),
        AstBinOp::Eq => Some(BinOp::Eq),
        AstBinOp::Neq => Some(BinOp::Ne),
        AstBinOp::Lt => Some(BinOp::Lt),
        AstBinOp::Le => Some(BinOp::Le),
        AstBinOp::Gt => Some(BinOp::Gt),
        AstBinOp::Ge => Some(BinOp::Ge),
        // 下游 const_data::BinOp 与求值器均支持 And/Or，此前缺失导致
        // `&&`/`||` 连接的精化约束整体转换失败被静默丢弃（审计发现）
        AstBinOp::And => Some(BinOp::And),
        AstBinOp::Or => Some(BinOp::Or),
        // 6.9.2-C1：位运算/移位补齐（求值器早已支持，此前仅转换表缺项 ⇒
        // `N & 3` 这类编译期项整体转换失败被静默丢弃）。本表是**唯一**算子映射；
        // `Assign`/`Range` 仍不转换（不产生编译期标量 / 区间另有表示）。
        AstBinOp::BitAnd => Some(BinOp::BitAnd),
        AstBinOp::BitOr => Some(BinOp::BitOr),
        AstBinOp::BitXor => Some(BinOp::BitXor),
        AstBinOp::Shl => Some(BinOp::Shl),
        AstBinOp::Shr => Some(BinOp::Shr),
        _ => None,
    }
}

/// 编译期项的环境（6.9.2-C1 / 量词读数）：一个**归一化入口**，两种环境。
///
/// - checker 侧：由 `frame_term_env()` 投影**既有判据**（本帧 q=0 binder、单值钉住
///   形参、值环境的最内层绑定）+ Γ 的**常量等式事实**（6.9.4，见
///   [`TermEnv::with_equalities`]）——不新增判据；Σ 不在此列。
/// - mono 侧（C2）：由特化 `name_map` 构造同一类型。
#[derive(Debug, Default, Clone)]
pub struct TermEnv {
    /// 此刻**无值**的编译期名（q=0 binder 本身、单值钉住形参）：出现即 Unproven
    symbolic: std::collections::HashSet<String>,
    /// 此刻**有值**的编译期名（值环境最内层绑定）
    values:
        std::collections::BTreeMap<String, crate::frontend::core::types::const_data::ConstValue>,
}

impl TermEnv {
    /// 构造环境：符号名（无值）+ 值绑定（有值）。同名同时出现时以**值**为准
    /// （有值即可算，符号只是「没有值」的另一种来源）。
    pub fn new(
        symbolic: impl IntoIterator<Item = String>,
        values: impl IntoIterator<Item = (String, crate::frontend::core::types::const_data::ConstValue)>,
    ) -> Self {
        let values: std::collections::BTreeMap<_, _> = values.into_iter().collect();
        let symbolic = symbolic
            .into_iter()
            .filter(|name| !values.contains_key(name))
            .collect();
        TermEnv { symbolic, values }
    }

    /// 构造环境并并入**等式事实**（6.9.4 的第四证据源）：
    /// 形如 (名字, 值) 的对，表示该名字此刻有常量值（来自分支守卫 `y == 42` / 裸
    /// `assert(y == 42)`）。
    ///
    /// 合并口径（两条都必要）：
    /// - **值优先**：值环境已有的绑定不被等式覆盖——既有证据源排在前面，等式只补空缺；
    /// - **符号剔除**：同名在符号集里被剔除——此刻它「有值」，不再是「没有值」。
    pub fn with_equalities(
        symbolic: impl IntoIterator<Item = String>,
        values: impl IntoIterator<Item = (String, crate::frontend::core::types::const_data::ConstValue)>,
        equalities: impl IntoIterator<
            Item = (String, crate::frontend::core::types::const_data::ConstValue),
        >,
    ) -> Self {
        let mut env = Self::new(symbolic, values);
        for (name, value) in equalities {
            env.symbolic.remove(&name);
            env.values.entry(name).or_insert(value);
        }
        env
    }

    /// 自由变量义务：项里出现的每个名字都必须是**已知的编译期名**
    /// （有值或符号）。运行期值（普通形参、局部变量）不在环境里 ⇒ 拒绝。
    pub fn admits(
        &self,
        term: &crate::frontend::core::types::const_data::ConstExpr,
    ) -> bool {
        const_expr_free_names(term)
            .iter()
            .all(|name| self.values.contains_key(name) || self.symbolic.contains(name))
    }

    fn is_symbolic(
        &self,
        name: &str,
    ) -> bool {
        self.symbolic.contains(name)
    }
}

/// 项里出现的自由名（`NamedVar` 与 `Var(ConstVar)` 都按名，与求值器的绑定键同一口径）。
pub fn const_expr_free_names(
    term: &crate::frontend::core::types::const_data::ConstExpr
) -> Vec<String> {
    use crate::frontend::core::types::const_data::ConstExpr as CE;
    let mut out = Vec::new();
    let mut stack = vec![term];
    while let Some(node) = stack.pop() {
        match node {
            CE::Lit(_) => {}
            CE::NamedVar(name) => out.push(name.clone()),
            CE::Var(cv) => out.push(cv.to_string()),
            CE::BinOp { left, right, .. } => {
                stack.push(left);
                stack.push(right);
            }
            CE::UnOp { expr, .. } => stack.push(expr),
            CE::Call { args, .. } => stack.extend(args.iter()),
            CE::If {
                condition,
                then_branch,
                else_branch,
            } => {
                stack.push(condition);
                stack.push(then_branch);
                stack.push(else_branch);
            }
            CE::Range { start, end } => {
                stack.push(start);
                stack.push(end);
            }
            // `field` 不是自由名；基座递归（与 normalize 的符号名闸门同口径）
            CE::FieldPath { base, .. } => stack.push(base),
        }
    }
    out
}

/// 项树的节点数（归一化的预算扣步单位：一个节点一步）。
pub fn const_expr_node_count(term: &crate::frontend::core::types::const_data::ConstExpr) -> u32 {
    use crate::frontend::core::types::const_data::ConstExpr as CE;
    let mut count: u32 = 0;
    let mut stack = vec![term];
    while let Some(node) = stack.pop() {
        count += 1;
        match node {
            CE::Lit(_) | CE::NamedVar(_) | CE::Var(_) => {}
            CE::BinOp { left, right, .. } => {
                stack.push(left);
                stack.push(right);
            }
            CE::UnOp { expr, .. } => stack.push(expr),
            CE::Call { args, .. } => stack.extend(args.iter()),
            CE::If {
                condition,
                then_branch,
                else_branch,
            } => {
                stack.push(condition);
                stack.push(then_branch);
                stack.push(else_branch);
            }
            CE::Range { start, end } => {
                stack.push(start);
                stack.push(end);
            }
            // `1 + base` 节点：FieldPath 节点自身计 1，基座入栈
            CE::FieldPath { base, .. } => stack.push(base),
        }
    }
    count
}

/// **项归一化的唯一入口**（6.9.2-C1 / 6.9.3a）：checker 与 mono 同一函数、不同环境。
///
/// 三态各有**类型化出口**，互不降格（失败侧走唯一失败代数 [`ProofFailure`]）：
/// 1. 值已知 ⇒ `Ok(value)`；
/// 2. 含此刻无值的编译期名 ⇒ `Err(Unproven { reason: Symbolic(名字), .. })`
///    （名字**必须**带出去：6.9.3a 之前这里丢名字，诊断只能说「无法确定」）；
/// 3. 预算耗尽 ⇒ `Err(Unproven { reason: BudgetExceeded, .. })`（预算语义仍是
///    **每次判定**一份，调用方用 `BudgetTracker::for_judgment()` 新建）；
/// 4. 闭项求值失败（除零/溢出/类型不合/不支持的算子）⇒ `Err(Disproved(..))`。
///
/// `Unproven` 永不降格成 `Disproved`：前者「还不能算」，后者「算出来是错的」。
pub fn normalize(
    term: &crate::frontend::core::types::const_data::ConstExpr,
    env: &TermEnv,
    budget: &BudgetTracker,
) -> Result<ConstValue, ProofFailure> {
    // 1. 自由变量义务：符号名是「此刻没有值」，不是「算错」
    if let Some(name) = const_expr_free_names(term)
        .into_iter()
        .find(|name| env.is_symbolic(name))
    {
        return Err(ProofFailure::Unproven {
            reason: UnprovenReason::Symbolic(name),
            proof_calls: Vec::new(),
            budget: budget.report(),

            subject: Some(UnprovenSubject::Term(term.clone())),
            span: None,
        });
    }
    // 2. 预算：一次判定按项规模扣步（缺省 10k 步；测试可注入小预算触发）
    for _ in 0..const_expr_node_count(term) {
        if !budget.spend() {
            return Err(ProofFailure::Unproven {
                reason: UnprovenReason::BudgetExceeded,
                proof_calls: Vec::new(),
                budget: budget.report(),

                subject: Some(UnprovenSubject::Term(term.clone())),
                span: None,
            });
        }
    }
    // 3. 求值：唯一求值器（不新写）
    let mut evaluator = ConstGenericEval::new();
    for (name, value) in &env.values {
        evaluator.bind_var(name.clone(), value.clone());
    }
    // 求值失败时 `ConstGenericEval` 会经 span 强制的 builder 构造一条诊断；归一化只
    // 关心「成不成」，但把它的 message 收进反例文本以免丢信息，故给一个占位 span
    // 上下文——本函数因此 **不 panic**，mono 路径（没有类型检查 walk 上下文）也能调用。
    let _span_guard =
        crate::util::diagnostic::push_current_span(crate::util::span::Span::default());
    match evaluator.eval(term) {
        Ok(value) => Ok(value),
        Err(diagnostic) => Err(ProofFailure::Disproved(DisproofModel {
            // 占位 kind：该 Disproved **从不经** `into_diagnostic` 发射——消费方一律映射
            // 成 E1113（缺编译期证据）或「无类型位投影」；求值失败文本收进 `constraint`，
            // 正式分类与文案留给 6.9.3c 的码表轮（本轮不动码表/locales）。
            kind: DisproofKind::PredicateViolation,
            assignments: Vec::new(),
            constraint: diagnostic.message,
            span: None,
            predicate_span: None,
        })),
    }
}
fn convert_ast_unop(op: &AstUnOp) -> Option<crate::frontend::core::types::const_data::UnOp> {
    use crate::frontend::core::types::const_data::UnOp;
    match op {
        AstUnOp::Neg => Some(UnOp::Neg),
        AstUnOp::Not => Some(UnOp::Not),
        // 下游支持 Pos（const_eval.rs:342），此前缺失同被静默丢弃
        AstUnOp::Pos => Some(UnOp::Pos),
        _ => None,
    }
}

/// 默认最大递归深度
const DEFAULT_MAX_CONST_EVAL_DEPTH: usize = 256;

/// Const泛型求值器
#[derive(Debug, Clone)]
pub struct ConstGenericEval {
    /// 函数定义
    functions: HashMap<String, ConstFunction>,

    /// 变量绑定
    bindings: HashMap<String, ConstValue>,

    /// 当前递归深度
    current_depth: usize,

    /// 最大递归深度
    max_depth: usize,
}

impl Default for ConstGenericEval {
    fn default() -> Self {
        Self::new()
    }
}

impl ConstGenericEval {
    /// 创建新的求值器
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
            bindings: HashMap::new(),
            current_depth: 0,
            max_depth: DEFAULT_MAX_CONST_EVAL_DEPTH,
        }
    }

    /// 注册Const函数
    pub fn register_function(
        &mut self,
        name: String,
        func: ConstFunction,
    ) {
        self.functions.insert(name, func);
    }

    /// 绑定变量
    pub fn bind_var(
        &mut self,
        name: String,
        value: ConstValue,
    ) {
        self.bindings.insert(name, value);
    }

    /// 设置最大递归深度
    pub fn set_max_depth(
        &mut self,
        max_depth: usize,
    ) {
        self.max_depth = max_depth;
    }

    /// 求值Const表达式
    pub fn eval(
        &self,
        expr: &crate::frontend::core::types::const_data::ConstExpr,
    ) -> Result<ConstValue, Diagnostic> {
        use crate::frontend::core::types::const_data::ConstExpr as CE;
        match expr {
            CE::Lit(v) => Ok(v.clone()),
            CE::Var(cv) => self.bindings.get(&cv.to_string()).cloned().ok_or_else(|| {
                ErrorCodeDefinition::const_eval_failed(&format!("Undefined variable: {}", cv))
                    .build()
            }),
            CE::NamedVar(name) => self.bindings.get(name).cloned().ok_or_else(|| {
                ErrorCodeDefinition::const_eval_failed(&format!("Undefined variable: {}", name))
                    .build()
            }),
            CE::BinOp { op, left, right } => {
                let l = self.eval(left)?;
                let r = self.eval(right)?;
                self.eval_binop(*op, l, r)
            }
            CE::UnOp { op, expr } => {
                let v = self.eval(expr)?;
                self.eval_unop(*op, v)
            }
            CE::Call { func, args } => self.eval_call(func, args),
            CE::If {
                condition,
                then_branch,
                else_branch,
            } => match self.eval(condition)? {
                ConstValue::Bool(true) => self.eval(then_branch),
                ConstValue::Bool(false) => self.eval(else_branch),
                _ => Err(
                    ErrorCodeDefinition::const_eval_failed("Condition must be a boolean").build(),
                ),
            },
            CE::Range { .. } => Err(ErrorCodeDefinition::const_eval_failed(
                "Range cannot be evaluated as a scalar constraint",
            )
            .build()),
            // RFC-027 §14.5：证据字段路径不是运行期/常量值项。不得查 bindings 当 NamedVar。
            CE::FieldPath { .. } => Err(ErrorCodeDefinition::const_eval_failed(
                "evidence field path cannot be evaluated as a constant value",
            )
            .build()),
        }
    }

    /// 求值二元运算
    fn eval_binop(
        &self,
        op: crate::frontend::core::types::const_data::BinOp,
        left: ConstValue,
        right: ConstValue,
    ) -> Result<ConstValue, Diagnostic> {
        use crate::frontend::core::types::const_data::BinOp;
        match (op, &left, &right) {
            // 整数运算
            (BinOp::Add, ConstValue::Int(a), ConstValue::Int(b)) => {
                Ok(ConstValue::Int(a.saturating_add(*b)))
            }
            (BinOp::Sub, ConstValue::Int(a), ConstValue::Int(b)) => {
                Ok(ConstValue::Int(a.saturating_sub(*b)))
            }
            (BinOp::Mul, ConstValue::Int(a), ConstValue::Int(b)) => {
                Ok(ConstValue::Int(a.saturating_mul(*b)))
            }
            (BinOp::Div, ConstValue::Int(a), ConstValue::Int(b)) => {
                if *b == 0 {
                    Err(ErrorCodeDefinition::const_division_by_zero().build())
                } else {
                    Ok(ConstValue::Int(a.saturating_div(*b)))
                }
            }
            (BinOp::Mod, ConstValue::Int(a), ConstValue::Int(b)) => {
                if *b == 0 {
                    Err(ErrorCodeDefinition::const_division_by_zero().build())
                } else {
                    // RFC-011b：`%` floor 取模（共享实现，见 util::arith）
                    crate::util::arith::floor_mod_signed(*a, *b)
                        .map(ConstValue::Int)
                        .ok_or_else(|| ErrorCodeDefinition::const_division_by_zero().build())
                }
            }

            // 浮点数运算（仅限加法和乘法，保持编译期可确定性）
            (BinOp::Add, ConstValue::Float(a), ConstValue::Float(b)) => {
                Ok(ConstValue::Float(*a + *b))
            }
            (BinOp::Mul, ConstValue::Float(a), ConstValue::Float(b)) => {
                Ok(ConstValue::Float(*a * *b))
            }

            // 位运算（仅限整数）
            (BinOp::BitAnd, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Int(a & b)),
            (BinOp::BitOr, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Int(a | b)),
            (BinOp::BitXor, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Int(a ^ b)),
            (BinOp::Shl, ConstValue::Int(a), ConstValue::Int(b)) => {
                // 检查移位是否超出范围
                if *b < 0 || *b >= 128 {
                    Err(ErrorCodeDefinition::const_overflow().build())
                } else {
                    // #271 #7：checked_shl 失败（b >= 64 时 i64 溢出）不再静默归零
                    a.checked_shl(*b as u32)
                        .map(ConstValue::Int)
                        .ok_or_else(|| ErrorCodeDefinition::const_overflow().build())
                }
            }
            (BinOp::Shr, ConstValue::Int(a), ConstValue::Int(b)) => {
                if *b < 0 || *b >= 128 {
                    Err(ErrorCodeDefinition::const_overflow().build())
                } else {
                    a.checked_shr(*b as u32)
                        .map(ConstValue::Int)
                        .ok_or_else(|| ErrorCodeDefinition::const_overflow().build())
                }
            }

            // 比较运算（整数）
            (BinOp::Eq, _, _) => Ok(ConstValue::Bool(left == right)),
            (BinOp::Ne, _, _) => Ok(ConstValue::Bool(left != right)),
            (BinOp::Lt, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a < b)),
            (BinOp::Gt, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a > b)),
            (BinOp::Le, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a <= b)),
            (BinOp::Ge, ConstValue::Int(a), ConstValue::Int(b)) => Ok(ConstValue::Bool(a >= b)),
            // 比较运算（浮点数）
            (BinOp::Lt, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a < b)),
            (BinOp::Gt, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a > b)),
            (BinOp::Le, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a <= b)),
            (BinOp::Ge, ConstValue::Float(a), ConstValue::Float(b)) => Ok(ConstValue::Bool(a >= b)),

            _ => Err(ErrorCodeDefinition::const_eval_failed(&format!(
                "Unsupported operation: {:?} for {:?} and {:?}",
                op, left, right
            ))
            .build()),
        }
    }

    /// 求值一元运算
    fn eval_unop(
        &self,
        op: crate::frontend::core::types::const_data::UnOp,
        value: ConstValue,
    ) -> Result<ConstValue, Diagnostic> {
        use crate::frontend::core::types::const_data::UnOp;
        match (op, &value) {
            // #507：i128 裸取负在 `n = i128::MIN` 时 panic（saturating 链可
            // 精确构造 MIN：`0 - i128::MAX - 1`，实测探针 p10 exit 101）——
            // 走 checked_neg 报 const_overflow（与上方 Shl/Shr 的求值溢出
            // 同通道），编译器不再崩。
            (UnOp::Neg, ConstValue::Int(n)) => n
                .checked_neg()
                .map(ConstValue::Int)
                .ok_or_else(|| ErrorCodeDefinition::const_overflow().build()),
            (UnOp::Not, ConstValue::Bool(b)) => Ok(ConstValue::Bool(!*b)),
            (UnOp::BitNot, ConstValue::Int(n)) => Ok(ConstValue::Int(!*n)),
            (UnOp::Pos, ConstValue::Int(n)) => Ok(ConstValue::Int(*n)),
            _ => Err(ErrorCodeDefinition::const_eval_failed(&format!(
                "Unsupported unary operation: {:?} for {:?}",
                op, value
            ))
            .build()),
        }
    }

    /// 求值函数调用
    fn eval_call(
        &self,
        name: &str,
        args: &[crate::frontend::core::types::const_data::ConstExpr],
    ) -> Result<ConstValue, Diagnostic> {
        // 查找内置函数
        if let Some(result) = self.eval_builtin(name, args) {
            return result;
        }

        // 查找用户定义函数
        if let Some(func) = self.functions.get(name) {
            return self.eval_function_call(func, args);
        }

        Err(
            ErrorCodeDefinition::const_eval_failed(&format!("Undefined function: {}", name))
                .build(),
        )
    }

    /// 求值内置函数
    fn eval_builtin(
        &self,
        name: &str,
        args: &[crate::frontend::core::types::const_data::ConstExpr],
    ) -> Option<Result<ConstValue, Diagnostic>> {
        match name {
            "abs" => {
                if let Ok(ConstValue::Int(n)) = self.eval(&args[0]) {
                    Some(Ok(ConstValue::Int(n.abs())))
                } else {
                    None
                }
            }
            "min" => match (self.eval(&args[0]), self.eval(&args[1])) {
                (Ok(ConstValue::Int(x)), Ok(ConstValue::Int(y))) => {
                    Some(Ok(ConstValue::Int(x.min(y))))
                }
                _ => None,
            },
            "max" => match (self.eval(&args[0]), self.eval(&args[1])) {
                (Ok(ConstValue::Int(x)), Ok(ConstValue::Int(y))) => {
                    Some(Ok(ConstValue::Int(x.max(y))))
                }
                _ => None,
            },
            "sizeof" => {
                // 期望参数是类型名称字符串
                let type_name = match args.first() {
                    Some(crate::frontend::core::types::const_data::ConstExpr::NamedVar(name)) => {
                        name.as_str()
                    }
                    _ => {
                        return Some(Err(ErrorCodeDefinition::const_eval_failed(
                            "sizeof expects a type name",
                        )
                        .build()))
                    }
                };

                // 基础类型大小表（只收内置名，且**不是**内置名的清单——
                // 清单在 `MonoType::from_builtin_name`；本表不覆盖的名字一律报
                // Unknown type，不猜大小）。
                //
                // 此前有 `"Uint"` 臂：它不是内置类型名（`MonoType` 无无符号变体），
                // 留着等于让 `sizeof(Uint)` 对一个任何类型标注都写不出的名字返回
                // 8 字节——静默给错答案。无符号语义按 SPEC §2.1 用 `Int` 加下界约定。
                let size = match type_name {
                    "Void" | "()" => 0,
                    "Never" => 0,
                    "Bool" => 1,
                    "Char" => 4,
                    "Int" | "Float" | "String" => 8,
                    _ => {
                        return Some(Err(ErrorCodeDefinition::const_eval_failed(&format!(
                            "Unknown type: {}",
                            type_name
                        ))
                        .build()))
                    }
                };
                Some(Ok(ConstValue::Int(size as i128)))
            }
            // RFC-011: compile_time - 检查表达式是否可以在编译期求值
            "compile_time" => {
                // compile_time() 总是返回 true（表示可以在编译期求值）
                Some(Ok(ConstValue::Bool(true)))
            }
            _ => None,
        }
    }

    /// 求值用户函数调用
    fn eval_function_call(
        &self,
        func: &ConstFunction,
        args: &[crate::frontend::core::types::const_data::ConstExpr],
    ) -> Result<ConstValue, Diagnostic> {
        if args.len() != func.params.len() {
            return Err(ErrorCodeDefinition::const_eval_failed(&format!(
                "Function {} expects {} arguments, got {}",
                func.name,
                func.params.len(),
                args.len()
            ))
            .build());
        }

        if self.current_depth >= self.max_depth {
            return Err(ErrorCodeDefinition::const_recursion_too_deep(self.max_depth).build());
        }

        // 创建新的作用域，递归深度 +1
        let mut eval = self.clone();
        eval.current_depth += 1;
        for (param, arg) in func.params.iter().zip(args.iter()) {
            let value = eval.eval(arg)?;
            eval.bind_var(param.clone(), value);
        }

        eval.eval(&func.body)
    }
}

/// Const函数定义
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConstFunction {
    /// 函数名称
    pub name: String,

    /// 参数列表
    pub params: Vec<String>,

    /// 函数体
    pub body: crate::frontend::core::types::const_data::ConstExpr,
}

impl ConstFunction {
    /// 创建新的Const函数
    pub fn new(
        name: String,
        params: Vec<String>,
        body: crate::frontend::core::types::const_data::ConstExpr,
    ) -> Self {
        Self { name, params, body }
    }
}

/// 类型位的**预定义常量函数应用**求值（SPEC `type-system.md` §7.1 的规范示例）。
///
/// 规范里写得很直白：
///
/// ```text
/// arr: Measure(Int, factorial(5))   // 编译器在编译期计算 factorial(5) = 120
/// ```
///
/// 但类型位把 `factorial(5)` 先解析成 `Generic { name: factorial, args: [Literal 5] }`
/// ——与 `Array(Int, N)` **同一个 AST 形态**，转换层没有语义信息区分「类型构造器应用」
/// 与「常量函数应用」。本函数是这条判据的**唯一**补救点：
///
/// - 名字登记为常量函数（`TypeEnvironment::const_functions`，今天 = 内建 `factorial`
///   / `fibonacci`）且每个实参都已求值成字面量项 ⇒ 编译期求值，落 `Literal`；
/// - 任一条件不满足 ⇒ **原样返回**。求值不了是「此刻算不出」，由判等层按 RFC-027
///   §12.2 决定报什么（`Unproven` 不得渲染成「不等」），本函数不猜。
pub fn evaluate_const_call_in_type_position(
    ty: &MonoType,
    functions: &std::collections::HashMap<String, ConstFunction>,
) -> MonoType {
    use crate::frontend::core::types::const_data::ConstExpr;
    match ty {
        MonoType::Generic { name, args } => {
            // 实参先归约（内→外），再判本层是否常量函数应用。
            let args: Vec<MonoType> = args
                .iter()
                .map(|arg| evaluate_const_call_in_type_position(arg, functions))
                .collect();
            if functions.contains_key(name.bare()) {
                let terms: Option<Vec<ConstExpr>> = args
                    .iter()
                    .map(|arg| match arg {
                        MonoType::Literal { value, .. } => Some(ConstExpr::Lit(value.clone())),
                        _ => None,
                    })
                    .collect();
                if let Some(terms) = terms {
                    let mut evaluator = ConstGenericEval::new();
                    for (name, function) in functions {
                        evaluator.register_function(name.clone(), function.clone());
                    }
                    let call = ConstExpr::Call {
                        func: name.bare().to_string(),
                        args: terms,
                    };
                    if let Ok(value) = evaluator.eval(&call) {
                        if let Some(literal) = MonoType::literal_of_value(&value) {
                            return literal;
                        }
                    }
                }
            }
            MonoType::Generic {
                name: name.clone(),
                args,
            }
        }
        MonoType::Fn {
            params,
            return_type,
        } => MonoType::Fn {
            params: params
                .iter()
                .map(|param| evaluate_const_call_in_type_position(param, functions))
                .collect(),
            return_type: Box::new(evaluate_const_call_in_type_position(return_type, functions)),
        },
        MonoType::Ref { mutable, inner } => MonoType::Ref {
            mutable: *mutable,
            inner: Box::new(evaluate_const_call_in_type_position(inner, functions)),
        },
        MonoType::Refined { base, constraint } => MonoType::Refined {
            base: Box::new(evaluate_const_call_in_type_position(base, functions)),
            constraint: constraint.clone(),
        },
        _ => ty.clone(),
    }
}
/// 预定义的Const函数
pub mod functions {
    use crate::frontend::core::types::const_data::{BinOp, ConstExpr as CE, ConstValue};

    /// Factorial 函数
    pub fn factorial() -> super::ConstFunction {
        super::ConstFunction::new(
            "factorial".to_string(),
            vec!["n".to_string()],
            CE::If {
                condition: Box::new(CE::BinOp {
                    op: BinOp::Le,
                    left: Box::new(CE::NamedVar("n".to_string())),
                    right: Box::new(CE::Lit(ConstValue::Int(1))),
                }),
                then_branch: Box::new(CE::Lit(ConstValue::Int(1))),
                else_branch: Box::new(CE::BinOp {
                    op: BinOp::Mul,
                    left: Box::new(CE::NamedVar("n".to_string())),
                    right: Box::new(CE::Call {
                        func: "factorial".to_string(),
                        args: vec![CE::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(CE::NamedVar("n".to_string())),
                            right: Box::new(CE::Lit(ConstValue::Int(1))),
                        }],
                    }),
                }),
            },
        )
    }

    /// Fibonacci 函数
    pub fn fibonacci() -> super::ConstFunction {
        super::ConstFunction::new(
            "fibonacci".to_string(),
            vec!["n".to_string()],
            CE::If {
                condition: Box::new(CE::BinOp {
                    op: BinOp::Le,
                    left: Box::new(CE::NamedVar("n".to_string())),
                    right: Box::new(CE::Lit(ConstValue::Int(1))),
                }),
                then_branch: Box::new(CE::NamedVar("n".to_string())),
                else_branch: Box::new(CE::BinOp {
                    op: BinOp::Add,
                    left: Box::new(CE::Call {
                        func: "fibonacci".to_string(),
                        args: vec![CE::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(CE::NamedVar("n".to_string())),
                            right: Box::new(CE::Lit(ConstValue::Int(1))),
                        }],
                    }),
                    right: Box::new(CE::Call {
                        func: "fibonacci".to_string(),
                        args: vec![CE::BinOp {
                            op: BinOp::Sub,
                            left: Box::new(CE::NamedVar("n".to_string())),
                            right: Box::new(CE::Lit(ConstValue::Int(2))),
                        }],
                    }),
                }),
            },
        )
    }
}

// GenericSize
/// RFC-011 泛型尺寸计算
///
/// 实现泛型类型的尺寸计算，用于Const泛型和数组类型。
use crate::frontend::core::types::MonoType;

/// 泛型尺寸计算器
///
/// 计算泛型类型的编译期尺寸
#[derive(Debug, Clone, Default)]
pub struct GenericSize {
    /// 基础类型大小（字节）
    base_sizes: std::collections::HashMap<&'static str, usize>,
}

impl GenericSize {
    /// 创建新的尺寸计算器
    pub fn new() -> Self {
        let mut base_sizes = std::collections::HashMap::new();
        base_sizes.insert("Bool", 1);
        base_sizes.insert("Int", 8);
        base_sizes.insert("Float", 8);
        base_sizes.insert("String", 8); // 指针
        base_sizes.insert("Void", 0);
        base_sizes.insert("Never", 0);

        Self { base_sizes }
    }

    /// 计算类型的尺寸
    pub fn size_of(
        &self,
        ty: &MonoType,
    ) -> Result<usize, String> {
        match ty {
            MonoType::Bool => self
                .base_sizes
                .get("Bool")
                .cloned()
                .ok_or("Bool not found".to_string()),
            MonoType::Int(_) => self
                .base_sizes
                .get("Int")
                .cloned()
                .ok_or("Int not found".to_string()),
            MonoType::Float(_) => self
                .base_sizes
                .get("Float")
                .cloned()
                .ok_or("Float not found".to_string()),
            MonoType::Generic { name, .. } if name == "String" => self
                .base_sizes
                .get("String")
                .cloned()
                .ok_or("String not found".to_string()),
            MonoType::Void => self
                .base_sizes
                .get("Void")
                .cloned()
                .ok_or("Void not found".to_string()),
            MonoType::Never => Ok(0),
            MonoType::TypeRef(name) => {
                // 检查是否是 Array<T, N> 类型
                if let Some((elem_type, count)) = self.parse_array_type(name.bare()) {
                    return self.size_of_array(elem_type.as_ref(), count);
                }
                // 对于类型引用，尝试查找基础大小
                self.base_sizes
                    .get(name.as_str())
                    .cloned()
                    .ok_or_else(|| format!("TypeRef {} not found", name))
            }
            MonoType::Generic { name, args } if name == "Tuple" => {
                let mut total = 0;
                for ty in args {
                    total += self.size_of(ty)?;
                }
                Ok(total)
            }
            MonoType::Generic { name, .. } if name == "List" => {
                // List<T> 大小未知（动态大小），返回错误
                Err("Cannot compute size of dynamic List type".to_string())
            }
            MonoType::TypeVar(_) => Err("Cannot compute size of type variable".to_string()),
            MonoType::Fn { .. } => Ok(8), // 指针
            _ => Err(format!("Unknown type: {:?}", ty)),
        }
    }

    /// 解析 Array<T, N> 类型的元素类型和数量
    fn parse_array_type(
        &self,
        type_name: &str,
    ) -> Option<(Box<MonoType>, usize)> {
        if !type_name.starts_with("Array(") {
            return None;
        }

        // 提取泛型参数部分
        let args_str = &type_name["Array(".len()..type_name.len().saturating_sub(1)];

        // 分割参数，找到元素类型和数量
        let args = split_args_at_depth_zero(args_str).unwrap_or_default();

        if args.len() < 2 {
            return None;
        }

        // 解析元素类型
        let elem_type = Box::new(MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&(args[0].clone())))
                .expect("type name must be bare and non-empty"),
        ));

        // 解析数组长度（尝试解析为整数）
        let count = args[1].parse::<usize>().ok()?;

        Some((elem_type, count))
    }

    /// 计算数组的尺寸
    fn size_of_array(
        &self,
        elem_type: &MonoType,
        count: usize,
    ) -> Result<usize, String> {
        let elem_size = self.size_of(elem_type)?;
        Ok(elem_size.saturating_mul(count))
    }
}

/// 尺寸表达式
///
/// 用于表示类型尺寸的表达式
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SizeExpr {
    /// 常量
    Const(usize),

    /// 乘法
    Mul(Box<SizeExpr>, Box<SizeExpr>),

    /// 加法
    Add(Box<SizeExpr>, Box<SizeExpr>),
}

impl SizeExpr {
    /// 计算表达式
    pub fn eval(&self) -> Result<SizeResult, String> {
        match self {
            SizeExpr::Const(n) => Ok(SizeResult::new(*n, true)),
            SizeExpr::Mul(a, b) => {
                let a_result = a.eval()?;
                let b_result = b.eval()?;
                Ok(SizeResult::new(
                    a_result.size.saturating_mul(b_result.size),
                    a_result.is_const && b_result.is_const,
                ))
            }
            SizeExpr::Add(a, b) => {
                let a_result = a.eval()?;
                let b_result = b.eval()?;
                Ok(SizeResult::new(
                    a_result.size.saturating_add(b_result.size),
                    a_result.is_const && b_result.is_const,
                ))
            }
        }
    }
}

/// 泛型尺寸计算结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeResult {
    /// 尺寸值
    pub size: usize,

    /// 是否是常量
    pub is_const: bool,
}

impl SizeResult {
    /// 创建成功结果
    pub fn new(
        size: usize,
        is_const: bool,
    ) -> Self {
        Self { size, is_const }
    }
}

/// 预定义的尺寸计算
pub mod predefined_sizes {
    use super::*;

    /// 计算类型数组的尺寸
    pub fn array_type_size(
        elem_type: MonoType,
        count: usize,
    ) -> Result<SizeResult, String> {
        let elem_size = GenericSize::new().size_of(&elem_type)?;
        Ok(SizeResult::new(elem_size * count, true))
    }

    /// 计算元组的尺寸
    pub fn tuple_size(types: &[MonoType]) -> Result<SizeResult, String> {
        let mut total = 0;
        let mut all_const = true;

        for ty in types {
            let size = GenericSize::new().size_of(ty)?;
            total += size;
            if matches!(ty, MonoType::TypeVar(_)) {
                all_const = false;
            }
        }

        Ok(SizeResult::new(total, all_const))
    }
}

// LiteralTypeValidator
/// 字面量类型验证
///
/// 实现 Const 泛型的字面量类型验证和类型检查。
///
/// 支持：
/// - 字面量类型到 ConstValue 的转换
/// - Const 参数的类型验证
/// - 字面量类型约束检查
use crate::ast::{GenericParam, GenericParamKind, Type};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::ConstKind;

/// Integer types for const parameters
const INT_TYPES: &[&str] = &["Int", "I8", "I16", "I32", "I64", "U8", "U16", "U32", "U64"];
/// Float types for const parameters
const FLOAT_TYPES: &[&str] = &["Float", "F32", "F64"];

/// 字面量类型信息
#[derive(Debug, Clone)]
pub struct LiteralTypeInfo {
    /// 字面量名称
    pub name: String,
    /// 对应的 ConstValue
    pub value: ConstValue,
    /// 基础类型
    pub base_type: MonoType,
}

/// Helper to convert type name to ConstKind
fn type_name_to_const_kind(name: &str) -> Option<ConstKind> {
    if INT_TYPES.contains(&name) {
        Some(ConstKind::Int(None))
    } else if name == "Bool" {
        Some(ConstKind::Bool)
    } else if FLOAT_TYPES.contains(&name) {
        Some(ConstKind::Float(None))
    } else if name == "Char" {
        Some(ConstKind::Int(None))
    } else {
        None
    }
}

/// 字面量类型验证器
#[derive(Debug, Clone, Default)]
pub struct LiteralTypeValidator {
    /// 注册的字面量类型
    literal_types: HashMap<String, LiteralTypeInfo>,
    /// Const 参数绑定
    const_params: HashMap<String, ConstValue>,
}

impl LiteralTypeValidator {
    /// 创建新的验证器
    pub fn new() -> Self {
        Self {
            literal_types: HashMap::new(),
            const_params: HashMap::new(),
        }
    }

    /// 注册字面量类型
    pub fn register_literal_type(
        &mut self,
        name: String,
        value: ConstValue,
        base_type: MonoType,
    ) {
        self.literal_types.insert(
            name.clone(),
            LiteralTypeInfo {
                name,
                value,
                base_type,
            },
        );
    }

    /// 绑定 Const 参数
    pub fn bind_const_param(
        &mut self,
        name: String,
        value: ConstValue,
    ) {
        self.const_params.insert(name, value);
    }

    /// 解析 AST 类型为字面量类型信息
    pub fn parse_literal_type<'a>(
        &'a self,
        ty: &'a Type,
    ) -> Option<(String, ConstValue)> {
        match ty {
            Type::Literal { name, .. } => {
                // 首先检查是否是已注册的 Const 参数
                if let Some(value) = self.const_params.get(name) {
                    return Some((name.clone(), value.clone()));
                }
                // 然后检查是否是已注册的字面量类型
                if let Some(info) = self.literal_types.get(name) {
                    return Some((info.name.clone(), info.value.clone()));
                }
                // 尝试从名称解析
                if let Some(value) = ConstValue::from_literal_name(name) {
                    return Some((name.clone(), value));
                }
                None
            }
            Type::Name { name, .. } => {
                // 检查是否是已注册的 Const 参数
                if let Some(value) = self.const_params.get(name) {
                    return Some((name.clone(), value.clone()));
                }
                None
            }
            _ => None,
        }
    }

    /// 验证类型是否是有效的 Const 类型
    pub fn validate_const_type(
        &self,
        ty: &Type,
    ) -> Option<ConstKind> {
        match ty {
            Type::Name { name, .. } => type_name_to_const_kind(name),
            Type::Literal { name, .. } => {
                ConstValue::from_literal_name(name).and_then(|v| v.kind())
            }
            _ => None,
        }
    }

    /// 检查值是否是给定类型的有效值
    pub fn matches_type(
        &self,
        value: &ConstValue,
        kind: &ConstKind,
    ) -> bool {
        kind.matches(value)
    }

    /// 获取所有注册的 Const 参数
    pub fn const_params(&self) -> &HashMap<String, ConstValue> {
        &self.const_params
    }

    /// 获取所有注册的字面量类型
    pub fn literal_types(&self) -> &HashMap<String, LiteralTypeInfo> {
        &self.literal_types
    }

    /// 清除所有绑定
    pub fn clear(&mut self) {
        self.literal_types.clear();
        self.const_params.clear();
    }
}

/// 从 AST GenericParam 提取 Const 参数信息
pub fn extract_const_param_info(param: &GenericParam) -> Option<(String, ConstKind)> {
    match &param.kind {
        GenericParamKind::Const { const_type } => {
            let name = param.name.clone();
            if let Type::Name {
                name: type_name, ..
            } = const_type.as_ref()
            {
                type_name_to_const_kind(type_name).map(|kind| (name, kind))
            } else {
                None
            }
        }
        GenericParamKind::Type => None,
    }
}

/// 将 AST 类型转换为 MonoType
pub fn ast_type_to_mono_type(ty: &Type) -> Option<MonoType> {
    match ty {
        Type::Name { name, .. } => Some(MonoType::TypeRef(
            Nominal::flat(AsRef::<str>::as_ref(&(name.clone())))
                .expect("type name must be bare and non-empty"),
        )),
        _ => None,
    }
}

/// 按深度 0 的逗号切分实参串（`A, B(C, D)` ⇒ `["A", "B(C, D)"]`）。
///
/// 6.9.3b 决策 5：本函数原属 `normalizer.rs`，是那里唯一**仍被生产路径使用**的
/// 纯字符串助手（类型族实参切分）；`TypeNormalizer`/`ReductionConfig` 等第三套
/// 归约随模块一并删除，助手随调用方（`const_eval` 的类型族解析）落到这里。
pub(crate) fn split_args_at_depth_zero(args_str: &str) -> Result<Vec<String>, ()> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut depth = 0;

    for c in args_str.chars() {
        match c {
            ',' if depth == 0 => {
                if !current.trim().is_empty() {
                    args.push(current.trim().to_string());
                }
                current = String::new();
            }
            '(' => {
                depth += 1;
                current.push(c);
            }
            ')' => {
                if depth == 0 {
                    return Err(());
                }
                depth -= 1;
                current.push(c);
            }
            _ => current.push(c),
        }
    }

    if !current.trim().is_empty() {
        args.push(current.trim().to_string());
    }

    Ok(args)
}

// ── C3（6.9.2-C3，F4 裁决 A）：项的自由名替换 ──────────────────────────────

/// 项的自由名替换（C3 P2）：把 `subst` 里映射到**字面量类型**的名字换成该值。
///
/// 这是 **substitution（符号代入）**，不是 evaluation：不做算术、不判真假、不归一化。
/// 只按 name_map 把名字换成值；映射缺项或映射目标不是字面量（容器参数仍是
/// `TypeRef` / 符号名）时**原样保留**——「是否已成闭项」由 `normalize` 判定。
///
/// 为什么需要它：开项请求在 `deferred` 桶里带着容器参数（`k-1` ⇒ 消解成 `N-1`），
/// 到具体实例开火时按该实例的 name_map（`N → Literal{5}`）代入，再归一化得 `4`。
pub fn substitute_term_names(
    term: &crate::frontend::core::types::const_data::ConstExpr,
    subst: &std::collections::HashMap<String, crate::frontend::core::types::mono::MonoType>,
) -> crate::frontend::core::types::const_data::ConstExpr {
    rewrite_term_names(term, &|name| match subst.get(name) {
        Some(crate::frontend::core::types::mono::MonoType::Literal { value, .. }) => Some(
            crate::frontend::core::types::const_data::ConstExpr::Lit(value.clone()),
        ),
        _ => None,
    })
}

/// 项的自由名**改名**（C3 P3 的钉住消去 `k → N`）：`renames` 命中即以新名替换。
///
/// 与 [`substitute_term_names`] 共用同一遍走树（同一个核心），差别只在「换成什么」：
/// 这里换成**名字**（容器 binder），那里换成**值**（字面量）。
pub fn rename_term_names(
    term: &crate::frontend::core::types::const_data::ConstExpr,
    renames: &std::collections::HashMap<String, String>,
) -> crate::frontend::core::types::const_data::ConstExpr {
    rewrite_term_names(term, &|name| {
        renames
            .get(name)
            .map(|to| crate::frontend::core::types::const_data::ConstExpr::NamedVar(to.clone()))
    })
}

/// 自由名替换的**唯一**走树实现（8 变体穷尽；新增变体由编译器逼着补臂）。
fn rewrite_term_names(
    term: &crate::frontend::core::types::const_data::ConstExpr,
    resolve: &dyn Fn(&str) -> Option<crate::frontend::core::types::const_data::ConstExpr>,
) -> crate::frontend::core::types::const_data::ConstExpr {
    use crate::frontend::core::types::const_data::ConstExpr as CE;
    match term {
        CE::Lit(value) => CE::Lit(value.clone()),
        CE::Var(var) => match resolve(&var.to_string()) {
            Some(replacement) => replacement,
            None => CE::Var(*var),
        },
        CE::NamedVar(name) => match resolve(name) {
            Some(replacement) => replacement,
            None => CE::NamedVar(name.clone()),
        },
        CE::BinOp { op, left, right } => CE::BinOp {
            op: *op,
            left: Box::new(rewrite_term_names(left, resolve)),
            right: Box::new(rewrite_term_names(right, resolve)),
        },
        CE::UnOp { op, expr } => CE::UnOp {
            op: *op,
            expr: Box::new(rewrite_term_names(expr, resolve)),
        },
        CE::Call { func, args } => CE::Call {
            func: func.clone(),
            args: args
                .iter()
                .map(|arg| rewrite_term_names(arg, resolve))
                .collect(),
        },
        CE::If {
            condition,
            then_branch,
            else_branch,
        } => CE::If {
            condition: Box::new(rewrite_term_names(condition, resolve)),
            then_branch: Box::new(rewrite_term_names(then_branch, resolve)),
            else_branch: Box::new(rewrite_term_names(else_branch, resolve)),
        },
        CE::Range { start, end } => CE::Range {
            start: Box::new(rewrite_term_names(start, resolve)),
            end: Box::new(rewrite_term_names(end, resolve)),
        },
        CE::FieldPath { base, field } => CE::FieldPath {
            base: Box::new(rewrite_term_names(base, resolve)),
            field: field.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{BinOp as AB, Expr};
    use crate::util::span::Span;

    fn test_span() -> Span {
        Span::default()
    }

    fn var(name: &str) -> Expr {
        Expr::Var(name.into(), test_span())
    }

    fn int(n: i128) -> Expr {
        Expr::Lit(Literal::Int(n), test_span())
    }

    fn range(
        left: Expr,
        right: Expr,
    ) -> Expr {
        Expr::BinOp {
            op: AB::Range,
            left: Box::new(left),
            right: Box::new(right),
            span: test_span(),
        }
    }

    fn in_expr(
        elem: Expr,
        container: Expr,
    ) -> Expr {
        Expr::In {
            elem: Box::new(elem),
            container: Box::new(container),
            span: test_span(),
        }
    }

    #[test]
    fn in_range_literal_recognized_as_bounds() {
        // x in 1..10 → 界合取（x >= 1 && x < 10）
        let e = in_expr(var("x"), range(int(1), int(10)));
        let ce = convert_expr_to_const_expr(&e);
        assert!(ce.is_some(), "range literal in-proposition must convert");
        let s = format!("{}", ce.unwrap());
        assert!(s.contains(">=") && s.contains("<"), "bounds missing: {s}");
    }

    #[test]
    fn in_range_step_recognized_with_alignment() {
        // x in 0..10..2 → 界合取 + 对齐 (x - 0) % 2 == 0
        let e = in_expr(var("x"), range(range(int(0), int(10)), int(2)));
        let ce = convert_expr_to_const_expr(&e);
        assert!(ce.is_some(), "step form must convert");
        let s = format!("{}", ce.unwrap());
        assert!(
            s.contains("mod") || s.contains("%"),
            "alignment missing: {s}"
        );
    }

    #[test]
    fn in_non_range_container_not_converted() {
        // 变量容器需类型信息判定 Range，语法层不猜 → None（守卫降级，不中断）
        let e = in_expr(var("x"), var("ys"));
        assert!(convert_expr_to_const_expr(&e).is_none());
    }

    // ── C3 P2：项的自由名替换（substitution ≠ evaluation）──────────────────

    /// 值代入：`N-1` 在 `N → Literal{5}` 下变成 `5-1`，**不求值**（仍是一棵 BinOp）。
    #[test]
    fn test_substitute_term_names_replaces_literal_mapped_names() {
        // Arrange
        use crate::frontend::core::types::const_data::{
            BinOp as CBinOp, ConstExpr as CE, ConstValue as CV,
        };
        let term = CE::BinOp {
            op: CBinOp::Sub,
            left: Box::new(CE::NamedVar("N".into())),
            right: Box::new(CE::Lit(CV::Int(1))),
        };
        let subst = std::collections::HashMap::from([(
            "N".to_string(),
            crate::frontend::core::types::mono::MonoType::Literal {
                name: "5".to_string(),
                base_type: Box::new(crate::frontend::core::types::mono::MonoType::Int(64)),
                value: CV::Int(5),
            },
        )]);

        // Act
        let substituted = substitute_term_names(&term, &subst);

        // Assert：仍是表达式树（代入不是求值），且不再有自由名
        assert!(
            !matches!(substituted, CE::Lit(_)),
            "代入不是求值：结果必须仍是表达式树，不得直接折成字面量"
        );
        let names = const_expr_free_names(&substituted);
        assert!(
            names.is_empty(),
            "代入后不得再有自由名（N 已被换成字面量）；实际: {names:?}"
        );
    }

    /// 映射目标不是字面量（容器参数仍是 TypeRef/符号名）⇒ **原样保留**该名字。
    #[test]
    fn test_substitute_term_names_keeps_unmapped_names() {
        // Arrange
        use crate::frontend::core::types::const_data::ConstExpr as CE;
        let term = CE::NamedVar("M".into());
        let subst = std::collections::HashMap::from([(
            "N".to_string(),
            crate::frontend::core::types::mono::MonoType::Int(64),
        )]);

        // Act
        let substituted = substitute_term_names(&term, &subst);

        // Assert
        assert_eq!(
            const_expr_free_names(&substituted),
            vec!["M".to_string()],
            "未映射的名字必须原样保留（留给 normalize 判是否已闭）"
        );
    }

    /// 改名（C3 P3 的钉住消去）：`k → N`，名字换成名字，不引入值。
    #[test]
    fn test_rename_term_names_swaps_names_only() {
        // Arrange
        use crate::frontend::core::types::const_data::{
            BinOp as CBinOp, ConstExpr as CE, ConstValue as CV,
        };
        let term = CE::BinOp {
            op: CBinOp::Sub,
            left: Box::new(CE::NamedVar("k".into())),
            right: Box::new(CE::Lit(CV::Int(1))),
        };
        let renames = std::collections::HashMap::from([("k".to_string(), "N".to_string())]);

        // Act
        let renamed = rename_term_names(&term, &renames);

        // Assert
        assert_eq!(
            const_expr_free_names(&renamed),
            vec!["N".to_string()],
            "钉住消去只换名：k 换成 binder 名 N"
        );
    }
}
