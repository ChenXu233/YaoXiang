//! 字面量、区间、λ、expected 传参族与类型判据助手。
//!
//! 判据助手（`type_ctor_value_type` / `is_self_type_mirror` / `bind_type_params_from` /
//! `literal_matches_single_value_type`）的调用点横跨本文件与 `dispatch.rs`，是叶子推断
//! 与分派共用的类型判定，故落在这里而不再单开文件。
//!
//! 与 `super`（`expressions/mod.rs`）的分界：本文件放「叶子表达式的推断与其期望
//! 类型传导」；运算符在 `operators.rs`，总分派在 `dispatch.rs`。

//! 除调用裁决族以外的全部方法（甲案）。
//!
//! 方法体与文档注释逐字搬自原 `inference/expressions.rs`，语义未改；仅补跨模块可见性
//! （`pub(super)`）与相对路径（`super::` 改指 crate 路径）。调用裁决族见 `super::call`。

use crate::frontend::core::types::{MonoType, PolyType};
use crate::util::diagnostic::{ErrorCodeDefinition, Result};

use super::ExpressionInferrer;
use crate::frontend::core::sema::inference::mono_type_is_witness_bearing;
use crate::frontend::core::sema::inference::statements;
use crate::frontend::core::types::identity::Nominal;

impl<'a> ExpressionInferrer<'a> {
    /// 推断字面量表达式类型
    pub fn infer_literal(
        &mut self,
        lit: &crate::frontend::core::lexer::tokens::Literal,
    ) -> Result<MonoType> {
        // 6.8.7：期望类型驱动的字面量定型——单值类型（int64::3）要有居民。
        //
        // 判据只有一条：当前期望类型是 Literal{v} 且本字面量取值等于 v。
        // 否则（无期望 / 期望不是单值类型 / 值不等）仍取基类型——值不等的情形
        // 由后续形参/标注对照按单值类型报 E1002，不在这里改判。
        if let Some(expected) = self.current_expected.clone() {
            if let Some(ty) = Self::literal_matches_single_value_type(
                lit,
                Some(&self.solver.resolve_type(&expected)),
            ) {
                return Ok(ty);
            }
        }
        let ty = match lit {
            crate::frontend::core::lexer::tokens::Literal::Int(_) => MonoType::Int(64),
            crate::frontend::core::lexer::tokens::Literal::Float(_) => MonoType::Float(64),
            crate::frontend::core::lexer::tokens::Literal::Bool(_) => MonoType::Bool,
            crate::frontend::core::lexer::tokens::Literal::Char(_) => MonoType::Char,
            crate::frontend::core::lexer::tokens::Literal::String(_) => MonoType::make_string(),
            crate::frontend::core::lexer::tokens::Literal::Void => MonoType::Void,
        };
        Ok(ty)
    }
    /// #300 I 项：Range 构造的类型推断（表达式级，能看到嵌套与字面量）
    ///
    /// - `a..b`：Range(Int)，元素类型必须是 Int（for 逐次 +1、in 界推理都要求整数域）
    /// - `(a..b)..c`：step 形态，c 必须是 Int；字面量 0 编译期拒绝（Never 不可居留）；
    ///   动态 step 的零检查在 ir_gen 生成运行时断言（未来错误系统落地后升格 Result，#301）
    /// - 左操作数已是 Range 而右侧再嵌套 Range（`a..b..c..d`）：拒绝，区间是三分量构造
    pub(super) fn infer_range_expr(
        &mut self,
        left: &crate::ast::Expr,
        right: &crate::ast::Expr,
        span: crate::util::span::Span,
    ) -> Result<MonoType> {
        use crate::ast::Expr;
        use crate::frontend::core::lexer::tokens::Literal;

        let left_ty = self.infer_expr(left)?;
        let right_ty = self.infer_expr(right)?;

        if left_ty.is_range() {
            // step 形态：右侧是步长
            if right_ty.is_range() {
                return Err(ErrorCodeDefinition::type_mismatch(
                    "Int (range step)",
                    &format!("{right_ty}"),
                )
                .at(span)
                .build());
            }
            if let Expr::Lit(Literal::Int(0), _) = right {
                return Err(ErrorCodeDefinition::type_mismatch(
                    "non-zero Int (range step)",
                    "int64::0",
                )
                .at(span)
                .build());
            }
            return match right_ty {
                MonoType::Int(_) => Ok(left_ty),
                _ => Err(
                    ErrorCodeDefinition::type_mismatch("Int", &format!("{right_ty}"))
                        .at(span)
                        .build(),
                ),
            };
        }

        // 基础形态：两端必须 Int
        match (left_ty, right_ty) {
            (MonoType::Int(_), MonoType::Int(_)) => Ok(MonoType::Generic {
                name: Nominal::flat(AsRef::<str>::as_ref(&("Range")))
                    .expect("type name must be bare and non-empty"),
                args: vec![MonoType::Int(64)],
            }),
            (l, r) => Err({
                let names = crate::frontend::core::types::mono::render_type_names(&[&l, &r]);
                ErrorCodeDefinition::type_mismatch(
                    "Int range bounds",
                    &format!("{}..{}", names[0], names[1]),
                )
                .at(span)
                .build()
            }),
        }
    }
    /// 带期望类型的表达式推断：只有匿名 lambda 消费期望——被调签名的
    /// 形参位就是它的权威签名（议题 1 机制的 Call 臂延伸）。其余表达式
    /// 形态与 [`Self::infer_expr`] 完全一致。
    pub fn infer_expr_with_expected(
        &mut self,
        expr: &crate::ast::Expr,
        expected: Option<&MonoType>,
    ) -> Result<MonoType> {
        match expr {
            crate::ast::Expr::Lambda {
                params,
                body,
                plan_id,
                ..
            } => {
                let ty = self.infer_lambda(*plan_id, params, body, expected)?;
                self.record_lambda_result_type(*plan_id, &ty);
                Ok(ty)
            }
            // 6.8.7：字面量同样消费期望——期望是单值类型且取值相等时定型为该
            // 单值类型。调用实参位因此能拿到 Literal{v} 型实参：
            // f(42)(42) 的 42 定型为 int64::42，与形参 n: N 的单值类型对齐。
            crate::ast::Expr::Lit(lit, _) => {
                let expected_resolved = expected.map(|e| self.solver.resolve_type(e));
                match Self::literal_matches_single_value_type(lit, expected_resolved.as_ref()) {
                    Some(ty) => Ok(ty),
                    None => self.infer_literal(lit),
                }
            }
            _ => self.infer_expr(expr),
        }
    }
    /// 类型是否是 witness-bearing 记录（6.9.5-B.1c / 5A）。形状归一在
    /// `inference::mono_type_is_witness_bearing`（唯一读取点）。
    pub(super) fn is_witness_bearing_type(
        &self,
        ty: &MonoType,
    ) -> bool {
        mono_type_is_witness_bearing(ty, self.type_defs, self.type_identity_index)
    }
    /// Any 多态槽位判定：`TypeRef("Any")`（可带 Ref 壳）。求解器对
    /// `unify(Any, T)` 恒放行，期望传播时此类位退回 fresh var。
    fn is_any_slot(ty: &MonoType) -> bool {
        match ty {
            MonoType::Ref { inner, .. } => Self::is_any_slot(inner),
            MonoType::TypeRef(n) => n == "Any",
            _ => false,
        }
    }
    /// 期望 Fn 类型剥纯类型参数层（议题 1 已拍板规则）：只有「参数全是
    /// 类型位（MetaType）」的层才剥；混合层无法安全剥除 → None，调用方
    /// 退回无期望推断。期望不是 Fn 同样 None。
    fn value_level_expected(expected: &MonoType) -> Option<MonoType> {
        let mut cur = expected.clone();
        loop {
            match cur {
                MonoType::Fn {
                    ref params,
                    ref return_type,
                } => {
                    if params.is_empty() {
                        return Some(cur);
                    }
                    let meta_flags = params
                        .iter()
                        .map(|p| matches!(p, MonoType::MetaType { .. }))
                        .collect::<Vec<_>>();
                    if meta_flags.iter().any(|&m| m) {
                        if !meta_flags.iter().all(|&m| m) {
                            return None;
                        }
                        cur = *return_type.clone();
                    } else {
                        return Some(cur);
                    }
                }
                _ => return None,
            }
        }
    }
    /// 闭包结果类型落表（PlanId 键控：与调用点同一张表、同一身份形态）。
    ///
    /// 存**原样**推断结果；收敛与「未收敛即不落」在导出点做一次（与调用点
    /// 共用 `finalize_expr_result_types`）。身份未分配（合成 lambda）不进表。
    pub(super) fn record_lambda_result_type(
        &mut self,
        plan_id: crate::util::plan_id::PlanId,
        ty: &MonoType,
    ) {
        if plan_id.is_planned() {
            self.expr_result_types.insert(plan_id, ty.clone());
        }
    }
    /// 匿名 lambda 推断（从 infer_expr 的 Lambda 臂抽出，供期望下传共用）。
    ///
    /// `expected`：被调签名的形参位类型（None = 无期望，行为与历史一致）。
    /// 有期望时剥掉纯类型参数层，参数按期望位取（调用方签名是匿名 lambda
    /// 的权威对齐来源，自带标注与期望的分歧由后续 unify 暴露），体的
    /// return 检查以期望返回位为准。
    pub(super) fn infer_lambda(
        &mut self,
        plan_id: crate::ast::PlanId,
        params: &[crate::ast::Param],
        body: &crate::ast::Block,
        expected: Option<&MonoType>,
    ) -> Result<MonoType> {
        let value_sig: Option<(Vec<MonoType>, MonoType)> = expected
            .and_then(Self::value_level_expected)
            .and_then(|ty| match ty {
                MonoType::Fn {
                    params: ps,
                    return_type,
                } if ps.len() == params.len() => Some((ps, *return_type)),
                _ => None,
            });

        if let Some(bounds) = self.call_bounds.as_deref_mut() {
            bounds.enter(plan_id, self.scope, None);
        }
        self.scope.enter_fn();
        // 6.9.4 P5 / T17(b)：lambda 体是**Γ 证据边界**。闭包体延迟执行，外层分支守卫
        // 的事实到调用时刻未必仍成立 ⇒ 体外事实不入体；体内自产的事实只在本体内可见
        // （restore_barrier 同时退 scope ⇒ 随体亡）。
        let saved_gamma_barrier = self.gamma.as_deref_mut().map(|gamma| gamma.enter_barrier());
        // #295：三链模型——enter_fn 推新局部层，外层函数局部变量不在链上（闭包不捕获），
        // 参数链跨边界累积可见（柯里化固化）。
        for (i, param) in params.iter().enumerate() {
            // 两类期望位不传播（退回标注/fresh var，保留旧路径行为）：
            // - Any 多态槽位（std range/list 的 `fn(Any) -> Any` 回调位）：
            //   钉死会让体推断失去自由度；fresh var 与 Any 的 unify 恒成立
            //   且发生在体检查之后（延迟绑定）
            // - 含未解析参数（TypeVar / 声明名 TypeRef，如泛型被调的 `T`，
            //   调用点尚未实例化）：钉死悬空名字会让 `x * 2` 立即报错
            let param_ty = match value_sig.as_ref().and_then(|(ps, _)| ps.get(i)) {
                Some(ty)
                    if !Self::is_any_slot(ty) && !statements::contains_unresolved_param(ty) =>
                {
                    ty.clone()
                }
                _ => match &param.ty {
                    Some(t) => self.mono_from_annotation(&t.clone()),
                    None => self.solver.new_var(),
                },
            };
            self.add_param(
                param.name.clone(),
                PolyType::mono(param_ty),
                param.is_mut,
                param.span,
            );
        }

        // Lambda is a function boundary: it must not inherit outer `Result` context.
        let saved_result_err = self.result_err.take();
        self.result_err = None;
        // Lambda is also a return type boundary
        let saved_expected_ret = self.expected_return_type.take();
        // 期望返回位：体的 return 检查以被调签名的返回类型为准
        self.expected_return_type = value_sig.as_ref().map(|(_, r)| r.clone());
        // 期望位来自**调用点**（被调签名）而非本地声明：注解位置同样隔离，
        // 否则 lambda 体内的 return 不符会指向外层那个无关的绑定注解。
        let saved_ann_span = self.return_annotation_span.take();
        // #311：函数体同样是循环上下文边界
        let saved_loop_depth = self.loop_depth;
        self.loop_depth = 0;
        // Lambda 也是函数边界（RFC-010a 规则②）：体内 return 退出的是本 lambda
        let saved_fn_depth = self.fn_depth;
        self.fn_depth += 1;
        let body_ty = self.infer_block(body, true, None);
        // 箭头 lambda（`(x) => expr`）的体被解析成只含 `return expr` 的块，
        // 块值按规则恒为 `Never`（`return : Never`）。此处**在退出 lambda 作用域前**
        // 取出载荷类型——退出后形参已不在 scope，重推会失败。
        let arrow_payload_ty = match &body_ty {
            Ok(MonoType::Never) if body.stmts.len() == 1 => match &body.stmts[0].kind {
                crate::ast::StmtKind::Return(Some(e)) => self.infer_expr(e).ok(),
                _ => None,
            },
            _ => None,
        };
        self.loop_depth = saved_loop_depth;
        self.fn_depth = saved_fn_depth;
        self.expected_return_type = saved_expected_ret;
        self.return_annotation_span = saved_ann_span;
        self.result_err = saved_result_err;
        // 6.9.4 P5：退出 lambda 体的证据边界（与上方 enter_barrier 成对；
        // 箭头 lambda 的载荷重推也在边界内，故放在其后）
        if let (Some(gamma), Some(saved)) = (self.gamma.as_deref_mut(), saved_gamma_barrier) {
            gamma.restore_barrier(saved);
        }

        self.scope.exit_fn();
        if let Some(bounds) = self.call_bounds.as_deref_mut() {
            bounds.leave(body_ty.is_ok(), None);
        }
        let body_ty = body_ty?;

        // 返回的 Fn 形态与参数注册同源：期望位优先（Any 槽位同上退回），
        // 否则标注/fresh var
        let param_types: Vec<MonoType> = params
            .iter()
            .enumerate()
            .map(
                |(i, p)| match value_sig.as_ref().and_then(|(ps, _)| ps.get(i)) {
                    Some(ty)
                        if !Self::is_any_slot(ty) && !statements::contains_unresolved_param(ty) =>
                    {
                        ty.clone()
                    }
                    _ => match &p.ty {
                        Some(t) => self.mono_from_annotation(&t.clone()),
                        None => self.solver.new_var(),
                    },
                },
            )
            .collect();

        let return_type = arrow_payload_ty.unwrap_or_else(|| body_ty.clone());

        Ok(MonoType::Fn {
            params: param_types,
            return_type: Box::new(return_type),
        })
    }
    /// 泛型类型构造器名在**值位置**的类型：类型级函数 (T: Type, ...) -> Type
    /// （RFC-010 元类型层级——构造器本身是 Type1 值，Box 的类型是 (T: Type) -> Type，
    /// 而 Int 的类型是 Type）。
    ///
    /// 仅泛型类型构造器（generic_type_defs）有此形态；非泛型类型名在值位置
    /// 仍是记录构造器调用（Point(1.0, 2.0)），返回 None 不改写。
    pub(super) fn type_ctor_value_type(
        &self,
        name: &str,
    ) -> Option<MonoType> {
        let def = self.generic_def(&self.nominal_for(name))?;
        let meta = MonoType::MetaType {
            universe_level: crate::frontend::core::types::mono::UniverseLevel::type0(),
            type_params: Vec::new(),
        };
        let mut params: Vec<MonoType> = vec![meta.clone(); def.type_param_names.len()];
        for binder in &def.poly.const_binders {
            params.push(match binder.kind {
                crate::frontend::core::types::const_data::ConstKind::Int(_) => MonoType::Int(64),
                crate::frontend::core::types::const_data::ConstKind::Bool => MonoType::Bool,
                crate::frontend::core::types::const_data::ConstKind::Float(_) => {
                    MonoType::Float(64)
                }
            });
        }
        if params.is_empty() {
            return None;
        }
        Some(MonoType::Fn {
            params,
            return_type: Box::new(meta),
        })
    }

    /// 作用域里的类型名条目是否为「该类型自身的记录镜像」：add_type_definition
    /// 把类型名同时登记为值名（env.add_var），其类型就是该记录类型本身。
    /// 同名真值变量（mut Box = ...）不是镜像，按普通值处理。
    pub(super) fn is_self_type_mirror(
        name: &str,
        body: &MonoType,
    ) -> bool {
        matches!(body, MonoType::Struct(s) if s.identity == name)
    }

    /// 用实际类型 `actual` 解出 `shape` 里未绑定的 `TypeRef` 类型参数，返回替换后的类型。
    ///
    /// 只在**结构对齐**处绑定（泛型名相同、实参个数相同、以及 Ref/Fn 逐位），
    /// 因此 `List(TypeRef "A")` vs `List(Int)` → `List(Int)`。
    /// 无绑定则原样返回，交由常规 unify 决定。
    pub(super) fn bind_type_params_from(
        shape: &MonoType,
        actual: &MonoType,
    ) -> MonoType {
        match (shape, actual) {
            (MonoType::TypeRef(_), act) => {
                if matches!(act, MonoType::TypeRef(_)) {
                    shape.clone()
                } else {
                    act.clone()
                }
            }
            (
                MonoType::Generic { name: n1, args: a1 },
                MonoType::Generic { name: n2, args: a2 },
            ) if n1 == n2 && a1.len() == a2.len() => MonoType::Generic {
                name: n1.clone(),
                args: a1
                    .iter()
                    .zip(a2.iter())
                    .map(|(s, a)| Self::bind_type_params_from(s, a))
                    .collect(),
            },
            (MonoType::Ref { mutable, inner: i1 }, MonoType::Ref { inner: i2, .. }) => {
                MonoType::Ref {
                    mutable: *mutable,
                    inner: Box::new(Self::bind_type_params_from(i1, i2)),
                }
            }
            (
                MonoType::Fn {
                    params: p1,
                    return_type: r1,
                },
                MonoType::Fn {
                    params: p2,
                    return_type: r2,
                },
            ) if p1.len() == p2.len() => MonoType::Fn {
                params: p1
                    .iter()
                    .zip(p2.iter())
                    .map(|(s, a)| Self::bind_type_params_from(s, a))
                    .collect(),
                return_type: Box::new(Self::bind_type_params_from(r1, r2)),
            },
            _ => shape.clone(),
        }
    }

    /// 6.8.7：期望类型是**单值类型** Literal{v} 且字面量取值等于 v 时，返回该
    /// 单值类型（单值类型的居民）；否则 None（调用方按既有基类型定型）。
    ///
    /// 只在「期望明确是 Literal{v} 且值相等」时命中——不是「字面量恒为 Literal」
    /// （后者会让全部整数字面量改型、224 份快照大面积漂移，本轮不选）。
    fn literal_matches_single_value_type(
        lit: &crate::frontend::core::lexer::tokens::Literal,
        expected: Option<&MonoType>,
    ) -> Option<MonoType> {
        let MonoType::Literal {
            value: want,
            base_type,
            name,
        } = expected?
        else {
            return None;
        };
        let have = crate::frontend::core::sema::const_param::literal_const_value(lit)?;
        (have == *want).then(|| MonoType::Literal {
            name: name.clone(),
            base_type: base_type.clone(),
            value: want.clone(),
        })
    }
}
