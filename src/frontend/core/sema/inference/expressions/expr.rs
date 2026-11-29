//! 除调用裁决族以外的全部方法（WBS 7.0.4 甲案）。
//!
//! 方法体与文档注释逐字搬自原 `inference/expressions.rs`，语义未改；仅补跨模块可见性
//! （`pub(super)`）与相对路径（`super::` 改指 crate 路径）。调用裁决族见 `super::call`。

use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::{MonoType, PolyType};
use crate::util::diagnostic::{ErrorCodeDefinition, Result};

use super::ExpressionInferrer;
use crate::frontend::core::sema::inference::mono_type_is_witness_bearing;
use crate::frontend::core::sema::inference::statements;
use crate::frontend::core::sema::operator_interfaces;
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
            (l, r) => Err(ErrorCodeDefinition::type_mismatch(
                "Int range bounds",
                &format!("{l}..{r}"),
            )
            .at(span)
            .build()),
        }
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
        matches!(body, MonoType::Struct(s) if s.name == name)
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
                let ty = self.infer_lambda(params, body, expected)?;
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
    /// 闭包结果类型落表（RFC-039 D20：与调用点同一张表、同一身份形态）。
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
    /// `e?` 的类型判定（自 `infer_expr` 的 Try 臂抽出）。
    ///
    /// RFC-011b 阶段 2：`?` 由 `Try` 接口驱动——接收者须实现 Try，
    /// 外层函数返回类型也须实现，且 E 位接得住残余类型。
    pub(super) fn infer_try_expr(
        &mut self,
        expr: &crate::ast::Expr,
        span: crate::util::span::Span,
    ) -> Result<MonoType> {
        let inner_ty = self.infer_expr(expr)?;
        let mut resolved = self.solver.resolve_type(&inner_ty);
        while let MonoType::Ref { inner, .. } = resolved {
            resolved = *inner;
        }
        let resolved = self.solver.resolve_type(&resolved);

        // 1) 接收者类型必须实现 Try（登记表查询，Self 位名义匹配 +
        //    抽象条目按 scrutinee 实参实例化）
        let Some((impl_name, ok_ty, err_ty)) =
            operator_interfaces::query_try_impl(self.interface_impl_registry, &resolved)
        else {
            return Err(
                ErrorCodeDefinition::try_requires_result(&resolved.to_string())
                    .at(span)
                    .build(),
            );
        };

        // 2) 外层函数返回类型必须也实现 Try，且 E 位接得住 err_ty
        //    （`?` 的失败值经 from_error 桥沿返回类型传播）
        let Some(expected_ret) = self.expected_return_type.clone() else {
            return Err(ErrorCodeDefinition::try_only_allowed_in_result()
                .at(span)
                .build());
        };
        let mut expected = self.solver.resolve_type(&expected_ret);
        while let MonoType::Ref { inner, .. } = expected {
            expected = *inner;
        }
        let expected = self.solver.resolve_type(&expected);
        match operator_interfaces::query_try_impl(self.interface_impl_registry, &expected) {
            Some((_, _, ret_err_ty)) => {
                if let Err(failure) = decide(
                    self.solver,
                    &ret_err_ty,
                    &err_ty,
                    Some(span),
                    self.type_defs,
                    self.dep_env,
                ) {
                    return Err(failure.or_site(
                        ErrorCodeDefinition::try_error_type_mismatch(
                            &self.solver.resolve_type(&ret_err_ty).to_string(),
                            &self.solver.resolve_type(&err_ty).to_string(),
                        )
                        .at(span)
                        .build(),
                    ));
                }
            }
            None => {
                return Err(ErrorCodeDefinition::try_only_allowed_in_result()
                    .at(span)
                    .build());
            }
        }

        // 记录实现的**类型身份**与两个载荷位（ir_gen 按同一 AST span 查表命名
        // 四方法调用并落它们的结果类型）：接收者类型自身携带名义头（跨模块同名
        // Try 类型按定义模块限定），拿不到名义头时才退回登记名（接口实现表的
        // impl_type 是定义侧裸名）。三样同出 `query_try_impl` 的一次结算。
        let impl_identity = match &resolved {
            MonoType::Generic { name, .. } => Some(name.clone()),
            MonoType::Struct(s) => Some(s.name.clone()),
            MonoType::TypeRef(n) => Some(n.clone()),
            _ => None,
        }
        .unwrap_or_else(|| self.nominal_for(&impl_name));
        self.try_expr_impls.push((
            span,
            operator_interfaces::TryExprInfo {
                impl_identity,
                ok_ty: ok_ty.clone(),
                err_ty,
            },
        ));

        Ok(ok_ty)
    }
    /// #394：容器族判定——泛型容器构造器及其借用形态（`&Dict(K, V)` 等）。
    /// 期望为 Fn 的块作值形态（`main = { ... }`）天然排除在外。
    pub(super) fn is_container_family(ty: &MonoType) -> bool {
        match ty {
            MonoType::Generic { name, .. } => {
                matches!(
                    name.as_str(),
                    "Dict" | "List" | "Vec" | "Array" | "Set" | "Tuple"
                )
            }
            MonoType::Ref { inner, .. } => Self::is_container_family(inner),
            _ => false,
        }
    }
    /// 推断代码块的类型
    ///
    /// 语义（RFC-010）：
    /// - `{}` 块的值 = 块内 `return expr` 的 `expr` 的值
    /// - 没有 `return` = Void
    /// - 尾随表达式不影响块的返回类型
    pub fn infer_block(
        &mut self,
        block: &crate::ast::Block,
        _allow_unit: bool,
        _expected_type: Option<&MonoType>,
    ) -> Result<MonoType> {
        // spec §2.15：每个 `{}` 块创建一个作用域——
        // 内层可读外层，**外层不可读内层**。
        //
        // 此前本函数不开作用域，导致内层块变量泄漏到外层可见
        //（`{ inner = 1 }; print(inner)` 不报未定义），进而使 spec §4.3 的
        // 跨作用域规则（E2010 / E2013）无从判定。
        self.scope.enter_block();
        let result = (|| {
            // RFC-010a 规则①：块的值 = 尾表达式（唯一出口）。
            // 空块 `{}` → Void；末位为语句（如赋值）→ Void；否则为尾表达式类型。
            //
            // 与 `return` 的关系（规则②）：`return : Never`。带 `return` 的分支经
            // `join` 被忽略（`Never` 不参与合并），故不再需要单独收集 `return` 类型。
            let mut block_ty: MonoType = MonoType::Void;

            let last_idx = block.stmts.len().checked_sub(1);
            for (i, stmt) in block.stmts.iter().enumerate() {
                let ty = self.infer_stmt(stmt)?;
                if Some(i) == last_idx {
                    block_ty = ty;
                }
            }

            Ok(block_ty)
        })();
        self.scope.exit_block();
        result
    }
    /// #313：for 循环推断——`Expr::For`（表达式位置）与 `StmtKind::For`
    /// （infer_stmt，spawn 体/循环体内）共用，保证两条路径的元素类型推导
    /// 与循环上下文（E1102）一致。
    pub(super) fn infer_for_loop(
        &mut self,
        var: &str,
        var_mut: bool,
        iterable: &crate::ast::Expr,
        body: &crate::ast::Block,
        span: crate::util::span::Span,
    ) -> Result<MonoType> {
        let iter_ty = self.infer_expr(iterable)?;

        let element_type = match &iter_ty {
            MonoType::Generic { name, args } if name == "List" => args[0].clone(),
            MonoType::Generic { name, args } if name == "Range" && args.len() == 1 => {
                args[0].clone()
            }
            MonoType::Generic { name, .. } if name == "String" => MonoType::Char,
            MonoType::Generic { name, .. } if name == "Tuple" => self.solver.new_var(),
            MonoType::Generic { name, args } if name == "Dict" => {
                MonoType::make_tuple(vec![args[0].clone(), args[1].clone()])
            }
            _ => self.solver.new_var(),
        };

        self.loop_depth += 1;

        self.scope.enter_block();
        let result = self
            .try_add_var(var.to_string(), PolyType::mono(element_type), span, var_mut)
            .and_then(|_| self.infer_block(body, true, None));

        // 退出循环作用域时，将内部变量提升到外层，避免变量丢失
        self.promote_loop_vars_to_parent_scope();

        self.loop_depth -= 1;
        result
    }
    /// #313：if 推断——`Expr::If`（表达式位置）与 `StmtKind::If`
    /// （infer_stmt，spawn 体/循环体内）共用。
    pub(super) fn infer_if_expr(
        &mut self,
        condition: &crate::ast::Expr,
        then_branch: &crate::ast::Block,
        else_if_branches: &[(Box<crate::ast::Expr>, Box<crate::ast::Block>)],
        else_branch: Option<&crate::ast::Block>,
    ) -> Result<MonoType> {
        let cond_ty = self.infer_expr(condition)?;
        if cond_ty != MonoType::Bool {
            return Err(
                ErrorCodeDefinition::condition_type_mismatch(&format!("{}", cond_ty)).build(),
            );
        }

        self.scope.enter_block();
        let then_result = self.infer_block(then_branch, true, None);
        self.scope.exit_block();
        let _then_ty = then_result?;

        for (else_if_cond, else_if_block) in else_if_branches {
            let else_if_cond_ty = self.infer_expr(else_if_cond)?;
            if else_if_cond_ty != MonoType::Bool {
                return Err(ErrorCodeDefinition::condition_type_mismatch(&format!(
                    "{}",
                    else_if_cond_ty
                ))
                .build());
            }
            self.scope.enter_block();
            let else_if_result = self.infer_block(else_if_block, true, None);
            self.scope.exit_block();
            let _ = else_if_result?;
        }

        if let Some(else_block) = else_branch {
            self.scope.enter_block();
            let else_result = self.infer_block(else_block, true, None);
            self.scope.exit_block();
            else_result
        } else {
            Ok(MonoType::Void)
        }
    }
    /// 推断语句的类型
    ///
    /// RFC-010a 规则①：返回该语句作为块尾表达式时贡献的值类型——
    /// 表达式语句取表达式类型；赋值语句为 `Void`；`return` 为 `Never`（规则②）；
    /// 控制流语句取其块值。
    pub fn infer_stmt(
        &mut self,
        stmt: &crate::ast::Stmt,
    ) -> Result<MonoType> {
        // #324：挂当前节点 span，walk 内诊断构造自动获得位置
        let _current_span = crate::util::diagnostic::push_current_span(stmt.span);
        match &stmt.kind {
            // RFC-010a 规则①：语句的值——表达式语句取其表达式类型；赋值语句为
            // Void；`return` 为 Never（规则②）；控制流语句取其块值/运算值。
            crate::ast::StmtKind::Expr(expr) => self.infer_expr(expr),
            crate::ast::StmtKind::Assign {
                target,
                type_annotation,
                value,
                is_mut,
                span: stmt_span,
                ..
            } => {
                use crate::ast::Expr;
                let name = match target.as_ref() {
                    Expr::Var(n, _) => n.clone(),
                    _ => return Ok(MonoType::Void),
                };
                // 如果 value 是 Lambda，走函数推断
                if let Some(v) = value {
                    if let Expr::Lambda { params, .. } = v.as_ref() {
                        let param_types: Vec<MonoType> =
                            params.iter().map(|_| self.solver.new_var()).collect();
                        let return_type = type_annotation
                            .as_ref()
                            .map_or(MonoType::Void, |t| t.clone().into());
                        let fn_type = MonoType::Fn {
                            params: param_types,
                            return_type: Box::new(return_type),
                        };
                        self.try_add_var(
                            name.clone(),
                            PolyType::mono(fn_type),
                            *stmt_span,
                            *is_mut,
                        )?;
                        // #313：注册后仍需推断 lambda 体（Lambda 臂带 enter_fn/参数/
                        // 函数边界语义）——此前直接 return，spawn 体/循环体内嵌套
                        // lambda 的体从未被类型检查。注册类型来自注解，保持不变。
                        let _ = self.infer_expr(v)?;
                        return Ok(MonoType::Void);
                    }
                    // RFC-010a 附录D：`name = { ... }` 无注解时按内容推断（块值是尾表达式）；
                    // 非 Fn 注解→块值（立即求值，变量绑定块值类型）。
                    // 此前不论注解一律注册为 0 参函数，与 ir_gen 分流脱节（#343）。
                    if let Expr::Block(..) = v.as_ref() {
                        if crate::ast::Expr::block_binding_is_function(
                            type_annotation.as_ref(),
                            Some(v.as_ref()),
                        ) {
                            let fn_type = MonoType::Fn {
                                params: vec![],
                                return_type: Box::new(
                                    type_annotation
                                        .as_ref()
                                        .map_or(MonoType::Void, |t| t.clone().into()),
                                ),
                            };
                            self.try_add_var(
                                name.clone(),
                                PolyType::mono(fn_type),
                                *stmt_span,
                                *is_mut,
                            )?;
                            // #313：匿名绑定体仍须检查
                            let _ = self.infer_expr(v)?;
                            return Ok(MonoType::Void);
                        }
                        // 块值：走普通变量路径（下方按 value 推断 init_ty）
                    }
                }
                // 普通变量
                let init_ty = if let Some(expr) = value {
                    self.infer_expr(expr)?
                } else {
                    type_annotation
                        .as_ref()
                        .map_or_else(|| self.solver.new_var(), |t| t.clone().into())
                };
                // #313：注解与初值的 unify 校验（镜像 checker 侧 enforce_unify 语义）。
                // 此前 inferrer 侧丢弃注解，spawn 体/循环体内 `t: Int = "hello"`
                // 静默通过并按推断类型注册。
                if let (Some(ann), Some(_)) = (type_annotation, value) {
                    let ann_mono: MonoType = ann.clone().into();
                    // RFC-027 Phase 2.5：绑定注解位的谓词精化正格化——与
                    // `check_var_stmt_inner` 共用同一转换（refine_binding_annotation
                    // 判据单源）。#550：此前本臂直接用 raw Generic 统一，块局部
                    // 绑定（无注解块值 / if 分支 / 循环体 / spawn 体经 infer_block
                    // 走查到这里）的谓词注解不发生 Refined 转换，可满足值被 E1002
                    // 假拒绝。Refined 对统一透明（unify 入口剥基，RFC-027 §6.1）。
                    let ann_mono = statements::refine_binding_annotation(
                        ann,
                        ann_mono,
                        self.proof_fn_bases,
                        self.solver,
                    );
                    decide(
                        self.solver,
                        &init_ty,
                        &ann_mono,
                        Some(*stmt_span),
                        self.type_defs,
                        self.dep_env,
                    )
                    .map_err(|failure| {
                        failure.or_site(
                            ErrorCodeDefinition::type_mismatch(
                                &format!("{}", ann_mono),
                                &format!("{}", init_ty),
                            )
                            .at(*stmt_span)
                            .build(),
                        )
                    })?;
                }
                // spec §4.3「赋值优先」：与 `StatementChecker` 同一判定
                // （`ScopeManager::classify_binding`）——此前两处各写一份，
                // 导致规则不一致（E2010/E2013 在这里有、在那里没有）。
                use crate::frontend::core::sema::inference::scope::BindingAction;
                match self.scope.classify_binding(&name, *is_mut, value.is_none()) {
                    BindingAction::ImmutableReassign => {
                        return Err(ErrorCodeDefinition::immutable_assignment(&name)
                            .at(*stmt_span)
                            .build());
                    }
                    BindingAction::DuplicateDefinition => {
                        return Err(ErrorCodeDefinition::duplicate_definition(&name)
                            .at(*stmt_span)
                            .build());
                    }
                    BindingAction::Shadowing => {
                        return Err(ErrorCodeDefinition::variable_shadowing(&name)
                            .at(*stmt_span)
                            .build());
                    }
                    BindingAction::Reassign => {
                        // 6.9.4 P7 的镜像执行点：本 walker（spawn / lambda 体内的语句）
                        // 与 `StatementChecker::check_var_stmt` 共用**同一** `classify_binding`
                        // 判定，重赋值的 kill 也必须同口径——否则体内自产的等式事实在
                        // `y = …` 之后仍被当作证据（旧值证新值）。
                        if let Some(gamma) = self.gamma.as_deref_mut() {
                            gamma.kill(&name);
                        }
                        self.assign_var(&name, init_ty, *stmt_span, true)?;
                        return Ok(MonoType::Void);
                    }
                    BindingAction::Declare => {}
                }
                self.try_add_var(name.clone(), PolyType::mono(init_ty), *stmt_span, *is_mut)?;
                Ok(MonoType::Void)
            }
            // #313：以下语句种类此前落 `_ => Ok(())` 静默跳过——spawn 体/循环体经
            // infer_block 走到这里，If/For 中的语句从未被类型检查（类型错误编译通过，
            // 仅 IR 层内部错误兜底）。语义与 StatementChecker::check_stmt 对齐；
            // 无兜底臂：新增 StmtKind 变体将编译期报非穷尽 match。
            crate::ast::StmtKind::For {
                var,
                var_mut,
                iterable,
                body,
                ..
            } => {
                self.infer_for_loop(var, *var_mut, iterable, body, stmt.span)?;
                Ok(MonoType::Void)
            }
            crate::ast::StmtKind::If {
                condition,
                then_branch,
                else_if_branches,
                else_branch,
                ..
            } => self.infer_if_expr(
                condition,
                then_branch,
                else_if_branches,
                else_branch.as_deref(),
            ),
            // 元组解构赋值（镜像 StatementChecker::check_stmt 的 DestructureAssign 臂）
            crate::ast::StmtKind::DestructureAssign { names, rhs, span } => {
                let rhs_ty = self.infer_expr(rhs)?;
                let resolved_ty = self.solver.resolve_type(&rhs_ty);
                match &resolved_ty {
                    MonoType::Generic { name, args } if name == "Tuple" => {
                        if args.len() != names.len() {
                            return Err(ErrorCodeDefinition::type_mismatch(
                                &format!("Tuple({})", names.len()),
                                &format!("Tuple({})", args.len()),
                            )
                            .at(*span)
                            .build());
                        }
                        for (name, elem_ty) in names.iter().zip(args.iter()) {
                            self.try_add_var(
                                name.name.clone(),
                                PolyType::mono(elem_ty.clone()),
                                *span,
                                false,
                            )?;
                        }
                        Ok(MonoType::Void)
                    }
                    _ => {
                        for name in names {
                            let ty = self.solver.new_var();
                            self.try_add_var(name.name.clone(), PolyType::mono(ty), *span, false)?;
                        }
                        Ok(MonoType::Void)
                    }
                }
            }
            // RFC-010a 规则②：return : (T) -> Never（非局部退出，退出最近的函数边界）。
            // 值本身仍被推断（与 expected_return_type 统一），但语句类型是 Never，
            // 使其在 join 中被忽略。
            crate::ast::StmtKind::Return(Some(expr)) => {
                self.infer_expr(expr)?;
                Ok(MonoType::Never)
            }
            crate::ast::StmtKind::Return(None) => Ok(MonoType::Never),
            // 类型定义仅模块级合法（E1071，#295）；infer_stmt 只会在 spawn 体/
            // 循环体内遇到它——必为函数上下文，一律报错。
            // 例外（RFC-010）：`unsafe {}` 内允许类型定义（不透明类型封装）。
            crate::ast::StmtKind::TypeDefinition { name, .. } => {
                if self.unsafe_depth > 0 {
                    Ok(MonoType::Void)
                } else {
                    Err(ErrorCodeDefinition::type_def_only_at_module_level(name)
                        .at(stmt.span)
                        .build())
                }
            }
            // use 语句的模块注册依赖 StatementChecker 的环境（process_use_stmt），
            // inferrer 无模块上下文。真实代码中 use 已由 checker 处理；表达式位置的
            // 循环体内出现时显式接受，import 未注册时下游报 E1001（响亮失败）。
            crate::ast::StmtKind::Use { .. } => Ok(MonoType::Void),
            // 错误恢复占位符：报告错误但不 panic（镜像 StatementChecker::check_stmt）
            crate::ast::StmtKind::Error(span) => {
                Err(ErrorCodeDefinition::invalid_syntax("缺失语句")
                    .at(*span)
                    .build())
            }
        }
    }
}
