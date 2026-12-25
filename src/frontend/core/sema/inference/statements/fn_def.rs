//! 语句检查器的函数定义族：`check_fn_def` 入口、函数体走查与
//! 尾类型校验组、`check_fn_stmt` 的函数体语句遍历。
//!
//! 与 `super`（`statements/mod.rs`）的分界：本文件只放「函数定义 + 函数体」
//! 这条链；语句分派（`check_stmt`）在 `stmt.rs`，表达式分派在 `expr.rs`。

use super::StatementChecker;
use crate::ast::{classify_generic_params, Block, Expr, Param, Stmt};
use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::{MonoType, PolyType};
use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};

impl StatementChecker {
    /// 检查函数定义
    ///
    /// 在收集模式下，遇到错误不会短路返回，而是继续检查后续语句，
    /// 尽可能收集所有错误。
    pub fn check_fn_def(
        &mut self,
        name: &str,
        params: &[Param],
        body: &Block,
    ) -> Result<(), Box<Diagnostic>> {
        self.check_fn_def_with_subst(
            name,
            params,
            &body.stmts,
            None,
            body.span,
            &std::collections::HashMap::new(),
            None,
            &std::collections::HashMap::new(),
        )
    }
    /// 带 const 替换的 check_fn_def（const 泛型参数名 → 底层类型的 MonoType）
    ///
    /// `declared_value_params`：实现头第 i 位的**声明来源**（按位对齐到声明里
    /// 实现头所绑那一层的运行期值位，`ast::Type::impl_head_runtime_params`）。
    /// 体内绑定与 E1011 标注对照共用这一份——两者的声明侧口径必须相同。
    ///
    /// `type_param_vars`：类型参数名 → 新鲜类型变量，进参数链供体内值位置
    /// 引用（`Result(T, E).err(e)` 的 T/E）。
    // 与 check_fn_body 同款：声明侧来源分三路（声明值位 / const 替换 / 类型参数变量），
    // 来源不同不宜合并成结构体。仓库内 ir_gen / formatter 同类签名同样用本条。
    #[allow(clippy::too_many_arguments)]
    fn check_fn_def_with_subst(
        &mut self,
        name: &str,
        params: &[Param],
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        body_span: crate::util::span::Span,
        const_subst: &std::collections::HashMap<String, MonoType>,
        declared_value_params: Option<&[Param]>,
        type_param_vars: &std::collections::HashMap<String, MonoType>,
    ) -> Result<(), Box<Diagnostic>> {
        let expected_ret = self.expected_return_type.clone();
        self.check_fn_body(
            name,
            params,
            body_stmts,
            expression_body,
            body_span,
            const_subst,
            expected_ret,
            declared_value_params,
            type_param_vars,
        )
    }
    /// `check_fn_def_with_subst` 的实现体。
    ///
    /// `expected_ret`：声明的返回类型（None = 未标注）。用于 RFC-010a 规则①
    /// 的尾表达式类型检查——此前函数体从不与声明返回类型做统一，
    /// `f: () -> Int = { "s" }` 能编译通过、拖到运行时才报错。
    ///
    /// `value_params`：见 [`Self::check_fn_def_with_subst`]。
    // 形参已含 self 共 8 个：函数体检查需同时拿到声明返回类型（RFC-010a 规则①）
    // 与值级形参签名（#泛型柯里化下传），两者来源不同不宜合并。与仓库既有
    // lower/stmt.rs 的 `generate_function_ir` / formatter/handlers/stmt.rs 的同类签名一致。
    /// 直接检查表达式形态的函数体，并与语句形态共用尾类型记录。
    fn check_expression_body(
        &mut self,
        expression: &Expr,
    ) -> Result<(), Box<Diagnostic>> {
        let ty = self.check_expr(expression)?;
        self.last_expr_stmt_ty = Some(ty);
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    /// 实现头标注与声明同位的值级类型是否**指同一个类型**（声明驱动对照修复轮 F2）。
    ///
    /// 判据是结构相等，不是「可统一」：
    /// - 同 id 的未绑定变量 ↔ 同一变量；
    /// - 声明侧未绑定变量 ↔ 作者写回的同名类型参数 `TypeRef(name)`——`type_param_vars[name]`
    ///   就是声明里那个新鲜变量，属同一个类型，是「等价」而非「收窄」（std 里
    ///   `(xs: &Vec(T))` 这类写法全部走这条）；
    /// - 其余按构造逐层相等（`Ref` / `Fn` / `Generic` 递归，叶子走 `PartialEq`）。
    ///
    /// 具体标注 vs 未绑定类型变量 ⇒ **不相等**（收窄与放宽都不是对照一致），这正是旧
    /// 沙箱判据吞掉的那一类。
    fn annotation_matches(
        &self,
        declared: &MonoType,
        own: &MonoType,
        type_param_vars: &std::collections::HashMap<String, MonoType>,
    ) -> bool {
        match (declared, own) {
            (MonoType::TypeVar(a), MonoType::TypeVar(b)) => a == b,
            (MonoType::TypeVar(v), MonoType::TypeRef(n))
            | (MonoType::TypeRef(n), MonoType::TypeVar(v)) => {
                matches!(
                    self.solver
                        .resolve_type(type_param_vars.get(n.bare()).unwrap_or(&MonoType::Void)),
                    MonoType::TypeVar(w) if w == *v
                )
            }
            (MonoType::TypeVar(_), _) | (_, MonoType::TypeVar(_)) => false,
            (
                MonoType::Ref {
                    mutable: m1,
                    inner: i1,
                },
                MonoType::Ref {
                    mutable: m2,
                    inner: i2,
                },
            ) => m1 == m2 && self.annotation_matches(i1, i2, type_param_vars),
            (
                MonoType::Fn {
                    params: p1,
                    return_type: r1,
                    ..
                },
                MonoType::Fn {
                    params: p2,
                    return_type: r2,
                    ..
                },
            ) => {
                p1.len() == p2.len()
                    && p1
                        .iter()
                        .zip(p2.iter())
                        .all(|(a, b)| self.annotation_matches(a, b, type_param_vars))
                    && self.annotation_matches(r1, r2, type_param_vars)
            }
            (
                MonoType::Generic { name: n1, args: a1 },
                MonoType::Generic { name: n2, args: a2 },
            ) => {
                n1 == n2
                    && a1.len() == a2.len()
                    && a1
                        .iter()
                        .zip(a2.iter())
                        .all(|(a, b)| self.annotation_matches(a, b, type_param_vars))
            }
            _ => declared == own,
        }
    }
    // 形参已含 self 共 8 个：函数体检查需同时拿到声明返回类型（RFC-010a 规则①）
    // 与值级形参签名（#泛型柯里化下传），两者来源不同不宜合并。与仓库既有
    // lower/stmt.rs 的 `generate_function_ir` / formatter/handlers/stmt.rs 的同类签名一致。
    #[allow(clippy::too_many_arguments)]
    fn check_fn_body(
        &mut self,
        name: &str,
        params: &[Param],
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        body_span: crate::util::span::Span,
        const_subst: &std::collections::HashMap<String, MonoType>,
        expected_ret: Option<MonoType>,
        declared_value_params: Option<&[Param]>,
        type_param_vars: &std::collections::HashMap<String, MonoType>,
    ) -> Result<(), Box<Diagnostic>> {
        // 检查是否已经检查过
        if self.checked_functions.contains_key(name) {
            return Ok(());
        }

        // 标记为已检查
        self.checked_functions.insert(name.to_string(), true);

        // 保存当前顶层状态，进入函数后不再是顶层
        let was_top_level = self.is_top_level;
        self.is_top_level = false;

        // #311：函数体是循环上下文边界——外层循环的 break/continue 不可跨入
        let saved_loop_depth = self.loop_depth;
        self.loop_depth = 0;

        // #335 路径 A：函数上下文——体内嵌套泛型调用的请求以此为 containing_fn
        let prev_fn_context = self.scope.fn_context().map(str::to_owned);
        self.scope.set_fn_context(Some(name.to_string()));

        // 6.9.2-B 修复 F1：登记本帧的**编译期值参数名**（单值钉住判据）。
        // 名字集合来自 `const_subst` 键——与 `const_binders` 同一来源（`resolve_const_candidates`
        // 的命中者），故体里 `k: N` 的 `TypeRef("N")` 能凭它判成「编译期可求值」。
        let saved_const_binders = self
            .scope
            .set_const_binders(const_subst.keys().cloned().collect());

        // RFC-009 §2.3 捕获屏障：函数定义体不得借参数链读**外层帧**的值
        // （外层参数 / 语句绑定值）。屏障按当前参数链深度定格——此后 enter_fn
        // 压入的本函数参数层在屏障之上，照常可见；类型参数（编译期名）不挡。
        // 挡掉后由上层既有的「未解析变量」判定发 E1001（与捕获外层块局部同码同文案）。
        // 作用域：只有**函数定义体**；lambda 表达式体走 #254 创建点固化，行为不变。
        let saved_param_barrier = self.scope.enter_capture_barrier();

        // 创建函数作用域（#295 三链模型：参数层 + 新局部层，外层函数局部变量不可见）
        self.scope.enter_fn();

        // 形参标注冲突：实现头自带标注，而它与声明在同一
        // 形参位的值级类型不符 → E1011。旧行为是 parser 按位**覆盖**实现头的标注
        // （作者写的 String 直接丢弃）：实测 `f: (a: Int) -> Int = (a: String) => a`
        // check 绿、打印 1——声明与实现的分歧被静默择一。声明是权威源，冲突必须
        // 响亮；两者相容（精化剥除、const 替换后一致）时按既有口径保留标注形态。
        //
        // `value_params` 由绑定位按「值级签名末尾 N 位」对齐后传入（N = 实现
        // 形参数，见 check_fn_stmt 的 aligned_value_params），故这里按**前缀**
        // 一一对应：第 i 个实现对第 i 个值级位。
        if let Some(declared) = declared_value_params {
            for (i, param) in params.iter().enumerate().take(declared.len()) {
                let Some(own) = param.ty.as_ref() else {
                    continue;
                };
                let Some(declared_ty) = declared.get(i).and_then(|d| d.ty.clone()) else {
                    continue;
                };
                // 与下方绑定同款预处理：精化剥成基类型、const 参数按 const_subst
                // 替换——否则 `(n: N)` 这类合法写法会被误判成冲突。声明侧与作者标注
                // 走**同一份**替换/剥精化（两侧口径必须相同才能比较）。
                let own_ty = self
                    .mono_from_annotation(&own.clone())
                    .substitute(const_subst);
                let own_ty = self.strip_refined_value_type(own_ty);
                // 声明侧同样先剥**精化**：`IsPositive(N)` 与其基类型在值级是同一个
                // 类型（与标注路径同源，`strip_refined_value_type` 单点）。#523 回归：
                // parser 停止填参后，精化位才第一次走到「按声明取值」+ 结构比较这条路。
                let expected = self
                    .mono_from_annotation(&declared_ty)
                    .substitute(const_subst);
                let expected = self.strip_refined_value_type(expected);
                let expected = self.solver.resolve_type(&expected);

                let found = self.solver.resolve_type(&own_ty);
                // 判据 = **结构相等**，不是「求解器能统一」（声明驱动对照修复轮 F2 订正）：旧口径在
                // 克隆沙箱里 unify，把「具体标注 vs 未绑定类型变量」判为相容（变量绑成具体
                // 类型后随即丢弃），于是实现比声明更窄的约束被吞、编译期拒绝退化成运行期
                // 错误（实测 `pick: (T: Type) -> (x: T) -> T = (x: Int) => x + 1`：check 绿、
                // `pick(String)("hi")` 运行期 E6007）。结构比较不做任何绑定。
                if !self.annotation_matches(&expected, &found, type_param_vars) {
                    // 诊断里的「期望」要能读懂：声明侧是类型参数的未绑定变量时打印**参数名**
                    //（否则用户看到的是内部变量号 t38，看不出它指声明的 T）。
                    //
                    // 显示口径（类型身份补条款）：两侧都是类型时**一次**走
                    // `render_type_names`，同名不同身份（如 a.T vs b.T）按身份限定；
                    // TypeVar→声明形参名分支保持原文案（参数名不是类型，不参与冲突判定）。
                    let (expected_display, found_display) = match &expected {
                        MonoType::TypeVar(v) => {
                            let declared = type_param_vars.iter().find(|(_, ty)| {
                                matches!(self.solver.resolve_type(ty), MonoType::TypeVar(w) if w == *v)
                            });
                            match declared {
                                Some((name, _)) => (name.clone(), format!("{found}")),
                                None => {
                                    let names =
                                        crate::frontend::core::types::mono::render_type_names(&[
                                            &expected, &found,
                                        ]);
                                    (names[0].clone(), names[1].clone())
                                }
                            }
                        }
                        _ => {
                            let names = crate::frontend::core::types::mono::render_type_names(&[
                                &expected, &found,
                            ]);
                            (names[0].clone(), names[1].clone())
                        }
                    };
                    return Err(Box::new(
                        ErrorCodeDefinition::parameter_type_mismatch(
                            &expected_display,
                            &found_display,
                        )
                        .at(param.span)
                        .build(),
                    ));
                }
            }
        }

        // 添加参数到函数作用域。`declared_value_params` 按位置对应实现形参：声明是
        // 权威源，实现头的名字只决定体内用哪个名字引用第 i 个值。
        //
        // 旧口径要求「个数恰好相等」才按位取值，而 #295 会把签名里未出现于实现头的
        // 形参追加到参数表尾部 ⇒ 个数恒不等，按位取值整段失效、形参退回 fresh var：
        // 实测 `f: (a: Int) -> Int = (b) => b + "s"` 的 b 是 fresh var，`b + "s"`
        // 顺利 unify 成 String，check 绿、运行期 E6007。改名不该改变判据——按位对齐
        // 与名字无关，越界位（尾部追加的 curry 外层值参数）本就不在值级签名里。
        //
        // 只补空洞：参数自带标注时保留标注形态（TypeRef 名字是 IR 单态化按声明名
        // 改写的链路，替换成匿名 TypeVar 会断链——monomorphization.yx 嵌套泛型调用
        // 回归实证）；缺标注时取**声明标注原文**（parser 不再往实现头填声明类型之后，
        // 这是「实现头缺标注」的唯一来源；形态与旧口径逐字一致）。
        // 单值钉住（RFC-011 §4.1）：形参的**声明类型**就是本帧某个编译期值参数
        // （`k: N`）时，它的值在编译期已知——标记随**该绑定**入链（`VarInfo::pinned`）。
        // 判据必须取**替换前**的类型：下行 `substitute(const_subst)` 会把 N 换成
        // 基类型 Int(64)，替换后就分不出「钉住」与「普通 Int 形参」了。
        // 标记挂在绑定上（不是按名旁表）：同名新绑定（match 臂、块内遮蔽）不继承。
        for (i, param) in params.iter().enumerate() {
            let param_ty =
                if let (None, Some(declared)) = (param.ty.as_ref(), declared_value_params) {
                    // 与「形参自带标注」同款预处理：声明在位的类型若是精化（证明函数）形态，
                    // 必须先剥成基类型（#523 回归实证：parser 停填后精化位才第一次走这条路径）。
                    match declared.get(i).and_then(|d| d.ty.clone()) {
                        Some(declared_ty) => {
                            self.strip_refined_value_type(self.mono_from_annotation(&declared_ty))
                        }
                        None => self.solver.new_var(),
                    }
                } else {
                    // RFC-027 §6.1：形参**自带标注**时走的是注解（保留 TypeRef 声明名，
                    // 单态化依赖它），但精化标注必须剥成基类型——否则 `b: NonNegative(b)`
                    // 在体内是名义类型 `NonNegative(b)`，当值用报 E1012/E1002。
                    // 只剥证明函数名与 `Terminates`，普通类型名不受影响。
                    param
                        .ty
                        .as_ref()
                        .map(|t| self.mono_from_annotation(&t.clone()))
                        .map(|t| self.strip_refined_value_type(t))
                        .unwrap_or_else(|| self.solver.new_var())
                };
            // 钉住身份 = **本帧哪一个编译期值参数**（binder 名），不只是 bool：
            // C3 的钉住消去要把 `k` 消解回 `N`（P3），故这里就落成 binder 名。
            let pin_binder = match &param_ty {
                MonoType::TypeRef(q) if const_subst.contains_key(q.bare()) => Some(q.clone()),
                _ => None,
            };
            let param_ty = param_ty.substitute(const_subst);
            if let Some(binder) = pin_binder {
                self.add_pinned_param(
                    param.name.clone(),
                    PolyType::mono(param_ty),
                    param.is_mut,
                    param.span,
                    binder.bare().to_string(),
                );
            } else {
                self.add_param(
                    param.name.clone(),
                    PolyType::mono(param_ty),
                    param.is_mut,
                    param.span,
                );
            }
        }

        // const 泛型参数（如 `gt: (t: Int) -> ...` 的 t）也进参数链：
        // 函数体引用编译期常量参数合法（RFC-011 §4.1），类型为底层类型。
        for (const_name, const_ty) in const_subst {
            if !params.iter().any(|p| &p.name == const_name) {
                self.add_param(
                    const_name.clone(),
                    PolyType::mono(const_ty.clone()),
                    false,
                    crate::util::span::Span::default(),
                );
            }
        }

        // 类型参数进参数链（与值级签名同一批新鲜变量）：体内值位置引用
        // `Result(T, E)` 的 T/E 由此解析为类型级值。IR 层变体构造擦除类型位，
        // 不产生运行时形态。登记为**编译期名**：嵌套函数体引用外层类型参数
        // 不构成对外层帧的取值，故不被捕获屏障遮挡（`add_type_param`）。
        for (tp_name, tp_ty) in type_param_vars {
            if !params.iter().any(|p| &p.name == tp_name) {
                self.add_type_param(
                    tp_name.clone(),
                    PolyType::mono(tp_ty.clone()),
                    crate::util::span::Span::default(),
                );
            }
        }

        // #295：函数体推断期间，外层函数的局部变量不可见（函数不捕获外层局部变量）。
        // 外层函数的**参数**同样在读值意义上不可见——由上面的捕获屏障实现（RFC-009
        // §2.3）；本函数参数与全局/模块级名照常可见。类型参数（编译期名）不受遮挡。
        // 例外：lambda **表达式**体（#254 创建点固化）不走本屏障，行为保持原样。

        // 6.9.4 P5 / T17(a)：函数体是 **Γ 证据边界**。体外（模块层 / 外层分支）的
        // 常量等式事实不得进入本函数体——本体的同名形参是**新的运行期绑定**，拿外层
        // 同名事实当编译期证据会把运行期值错当常量（unsound）。体内自产的事实
        // （守卫 / 裸 assert）落在新深度，只在本体内可见，出体即亡。
        let saved_gamma_barrier = self.gamma.as_mut().map(|gamma| gamma.enter_barrier());

        if self.collect_all_errors {
            // 收集模式：收集所有错误，不短路
            let mut first_err = None;
            self.clear_tail_ty();
            let expression_result =
                expression_body.map(|expression| self.check_expression_body(expression));
            for stmt in body_stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    if first_err.is_none() {
                        first_err = Some(e.clone());
                    }
                    self.collect_error(*e);
                }
            }
            if let Some(Err(e)) = expression_result {
                if first_err.is_none() {
                    first_err = Some(e.clone());
                }
                self.collect_error(*e);
            }
            if let Err(e) = self.check_body_tail_type(
                body_stmts,
                expression_body,
                body_span,
                expected_ret.as_ref(),
            ) {
                if first_err.is_none() {
                    first_err = Some(e.clone());
                }
                self.collect_error(*e);
            }

            // 退出函数作用域前，保存所有变量（解决退出作用域后变量丢失的问题）
            self.function_local_vars.extend(self.scope.var_bindings());

            // 6.9.4 P5：退出函数体的 Γ 证据边界（与上方 enter_barrier 成对；
            // 两条退出路径都不能漏，否则体内事实泄漏成体外证据）
            if let (Some(gamma), Some(saved)) = (self.gamma.as_mut(), saved_gamma_barrier) {
                gamma.restore_barrier(saved);
            }

            // 退出函数作用域
            self.scope.exit_fn();
            self.scope.restore_capture_barrier(saved_param_barrier);
            self.is_top_level = was_top_level;
            self.loop_depth = saved_loop_depth;
            self.scope.set_const_binders(saved_const_binders.clone());
            self.scope.set_fn_context(prev_fn_context);

            match first_err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        } else {
            // 短路模式：遇到第一个错误立即返回
            let mut err = None;
            self.clear_tail_ty();
            let expression_result =
                expression_body.map(|expression| self.check_expression_body(expression));
            for stmt in body_stmts {
                if let Err(e) = self.check_stmt(stmt) {
                    err = Some(e);
                    break;
                }
            }
            if let Some(Err(e)) = expression_result {
                err = Some(e);
            }
            if err.is_none() {
                if let Err(e) = self.check_body_tail_type(
                    body_stmts,
                    expression_body,
                    body_span,
                    expected_ret.as_ref(),
                ) {
                    err = Some(e);
                }
            }

            // 退出函数作用域前，保存所有变量（解决退出作用域后变量丢失的问题）
            self.function_local_vars.extend(self.scope.var_bindings());

            // 6.9.4 P5：退出函数体的 Γ 证据边界（与上方 enter_barrier 成对；
            // 两条退出路径都不能漏，否则体内事实泄漏成体外证据）
            if let (Some(gamma), Some(saved)) = (self.gamma.as_mut(), saved_gamma_barrier) {
                gamma.restore_barrier(saved);
            }

            // 退出函数作用域
            self.scope.exit_fn();
            self.scope.restore_capture_barrier(saved_param_barrier);
            self.is_top_level = was_top_level;
            self.loop_depth = saved_loop_depth;
            self.scope.set_const_binders(saved_const_binders.clone());
            self.scope.set_fn_context(prev_fn_context);

            match err {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }
    }
    /// 检查函数体的**尾表达式**类型是否与声明的返回类型一致（RFC-010a 规则①）。
    ///
    /// 块的值 = 尾表达式的类型，**逐语句形态判定，不得早退**：
    ///
    /// - 空块 `{}`：值 `Void`
    /// - 末位为表达式 / `if`：walk 时记下的类型
    /// - 末位为其余语句（赋值、`for`、`use`、类型定义…）：值 `Void`
    /// - `return`：`Never`（爆炸原理放行）
    ///
    /// 早退曾让三条路径逃逸校验——RFC-010a「开放问题」第 5 条（#342）：`f: () -> Int = {}`（空块）、
    /// `f: () -> Int = { x = 5 }`（末位赋值）、`f: () -> Int = { for .. }`（末位 `for`）
    /// 均静默通过。RFC-010a 附录B「机制与保护分工」要求类型检查拦截此类不匹配，
    /// 故 `Void` 必须参与统一而非被跳过。
    ///
    /// `Never`（`return` 作尾表达式）按爆炸原理 `Never <: T` 一律放行。
    /// 块值类型（RFC-010a 规则①）——**单一口径**，尾校验与循环取块值共用。
    ///
    /// - 空块 `{}` → `Void`
    /// - 末位为表达式 / `if` → walk 时 `check_stmt` 记下的类型
    /// - 末位为 `return` → `Never`（爆炸原理放行）
    /// - 末位为其余语句（赋值、`for`、`use`、类型定义…）→ `Void`
    ///
    /// `None` = 该尾语句未经 walk（或为错误占位符），无可声明类型。
    ///
    /// 循环体也是 `{}` 块，故 `while` / `for` 的值同此规则（spec §2.9「所有 `{}`
    /// 块的值由尾表达式给出，无例外」）。
    fn body_value_ty(
        &self,
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
    ) -> Option<MonoType> {
        use crate::ast::StmtKind;
        if expression_body.is_some() {
            return self.last_expr_stmt_ty.clone();
        }
        let Some(last) = body_stmts.last() else {
            return Some(MonoType::Void);
        };
        match &last.kind {
            StmtKind::Expr(_) | StmtKind::If { .. } => self.last_expr_stmt_ty.clone(),
            StmtKind::Return(_) => Some(MonoType::Never),
            StmtKind::Error(_) => None,
            _ => Some(MonoType::Void),
        }
    }
    /// 块形态适配入口；循环与尾校验共用 body_value_ty 的同一实现。
    pub(super) fn block_value_ty(
        &self,
        body: &Block,
    ) -> Option<MonoType> {
        self.body_value_ty(&body.stmts, None)
    }
    fn check_body_tail_type(
        &mut self,
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        body_span: crate::util::span::Span,
        expected_ret: Option<&MonoType>,
    ) -> Result<(), Box<Diagnostic>> {
        let Some(expected) = expected_ret else {
            return Ok(());
        };
        // 未标注或标注为 Void 时无约束
        if *expected == MonoType::Void {
            return Ok(());
        }
        // 证明函数（`(x: Int) -> Type = x > 0`）：返回位是**元类型** Type，
        // 体是一个布尔谓词而不是 Type 值——尾表达式与返回位不同域，不适用尾校验。
        if matches!(expected, MonoType::MetaType { .. }) {
            return Ok(());
        }
        // 尾语句贡献的块值类型（单一口径见 `block_value_ty`）。
        //
        // 表达式语句与 `if` 的类型由 walk 时 `check_stmt` 顺手记下——
        // 不重走 `check_expr`（那会重复声明体内局部变量，E2002），
        // 也不事后重建（旧 `peek_expr_type` 只识字面量/变量，其余返回 None 便
        // 静默跳过，#354——`if` / `match` / 调用等全部逃逸）。
        let tail_ty: MonoType = match self.body_value_ty(body_stmts, expression_body) {
            Some(t) => t,
            // 未经 walk（被短路跳过）：无可校验的类型
            None => return Ok(()),
        };
        // `return` 作尾表达式：类型 Never，爆炸原理放行
        if tail_ty == MonoType::Never {
            return Ok(());
        }
        // 先推进推断再比较：`if` 等组合表达式的类型可能还是未解的约束变量
        let tail_ty = self.solver.resolve_type(&tail_ty);
        // RFC-026 §1.2：函数体是单一编译期 `ExternRef` 绑定（`f: (a: Int) -> Int = lib("sym")`），
        // 该表达式绑定的是外部符号本身而非函数返回值。
        if matches!(tail_ty, MonoType::ExternRef { .. })
            && (expression_body.is_some() || body_stmts.len() == 1)
        {
            return Ok(());
        }
        let expected = self.solver.resolve_type(expected);
        // 出口对照统一走 `exit_type_matches`（借用形 ↔ 值形对齐后判；与显式
        // `return` 的载荷对照同一份判据，见该方法的文档）。
        if !self.exit_type_matches(&tail_ty, &expected) {
            // #353：用 E1012（尾表达式与声明返回类型不符）而非 E1002，
            // 并把位置**指向注解**——真正该改的是注解，不是体的最后一行。
            //
            // 旧诊断用 E1002 指向表达式，作者看到「这个值有问题」；
            // 而值往往是完全正确的（如 `h: () -> Int = f` 中的 `f`）。
            //
            // 无尾表达式（空块 / 末位语句）时无表达式 span 可指，退到函数名。
            let at = self
                .tail_annotation_span
                .unwrap_or_else(|| body_stmts.last().map_or(body_span, |s| s.span));
            return Err(Box::new({
                let names =
                    crate::frontend::core::types::mono::render_type_names(&[&expected, &tail_ty]);
                ErrorCodeDefinition::return_type_mismatch(&names[0], &names[1])
                    .at(at)
                    .build()
            }));
        }
        Ok(())
    }
    /// 出口对照：先原样 unify，失败再做**借用形 ↔ 值形**对齐（RFC-010a 规则①②）。
    ///
    /// 判据顺序固定：
    /// 1. 原样 `unify`（成功即相容）；
    /// 2. 失败时按 [`MonoType::borrow_value_forms_match`] 判**形态**——只对**泛型位**
    ///    剥借用（`&T` 与 `T` 同形态），具体类型上的借用（`&Int` 与 `Int`）不算同形。
    ///
    /// 触发形态（合法程序）：`pick: (T: Type) -> (x: &T) -> T = (x) => x`。
    /// 体的返回值类型是 `&t`、声明的返回位是 `t`：直接 `unify(&t, t)` 会把 `t`
    /// 绑成 `&t`（occurs check 穿透借用位后改为报错）。
    ///
    /// **不是**「剥后还能统一」——那会把 `pick: (T: Type) -> (x: &T) -> Int = (x) => x`
    /// 这类真实不符也放行（`t` 被绑成 `Int`）。也不是「无条件剥借用」（见该判据的文档）。
    ///
    /// 因果链订正（验证轮实测）：6.8.3 之前这条对齐是**止崩的必需品**——
    /// 那时函数体形参的类型取自值级签名的替换结果，`&T` 与 `T` 都还是求解器变量，
    /// `unify(&t, t)` 会建立自指绑定 `t ↦ &t`，随后 `expand_type` 无限自递归爆栈；
    /// 只补 `contains_var` 的 `Ref` 臂（病灶 A）虽止崩但会把合法程序判成 E1012，
    /// 故当时记的是「A+B 必须同批」。6.8.3 把体内绑定改成取**声明标注原文**
    ///（`TypeRef("T")` 名义类型）之后，出口 unify 直接成功、走不到 bind ⇒ 自指绑定
    /// 与 `expand_type` 自递归都不可达（验证轮实测：关掉本对齐后 2950 条用例全过、
    /// 57 格借用矩阵零差异）。因此：**A 仍有承重**（`contains_var` / `contains_type_vars`
    /// 各有一条单元判据），**B 是防御性对齐**——它保住「借用形与值形同形态」这条语义
    ///（`&T` 与 `T` 在值位是同一个值），并拦住具体类型上的形态不符；承重判据在单元级
    ///（`types::tests::mono` 的真值表），端到端区分不了这一层。
    fn exit_type_matches(
        &mut self,
        found: &MonoType,
        expected: &MonoType,
    ) -> bool {
        if decide(
            &mut self.solver,
            found,
            expected,
            None,
            &self.type_defs,
            Some(&self.dep_env),
        )
        .is_ok()
        {
            return true;
        }
        // 判定前先解析到当前形态：`unify` 可能已部分绑定，形态判据看的是解析后的样子。
        let (found, expected) = (
            self.solver.resolve_type(found),
            self.solver.resolve_type(expected),
        );
        MonoType::borrow_value_forms_match(&found, &expected)
    }
    /// 清空尾表达式类型记录（进入新函数体前调用）。
    fn clear_tail_ty(&mut self) {
        self.last_expr_stmt_ty = None;
    }
    /// 检查 **return 值**与最近函数边界的值级返回位是否一致（RFC-010a 规则②）。
    ///
    /// [`Self::check_body_tail_type`] 只看块尾**语句形态**：末位是 `return` 时
    /// 块值是 `Never`（爆炸原理放行），载荷类型从不参与统一。而 lambda 尾
    /// 表达式糖（`=> expr` 解析成 `return expr`，parser/pratt/led.rs）使括号
    /// 返回声明的体末位恰是 `Return(Lambda)`——载荷类型不在此处统一就会
    /// 静默顶替声明的返回位（issue #501 形态 gb2：
    /// `g: () -> ((x: Int) -> Int) = () => () => inc` 的 `g()(1)` 运行期返回
    /// 0 参函数对象而非 `inc(1)`）。
    ///
    /// 豁免口径与 [`Self::check_body_tail_type`] 一致：
    /// - 无期望（未标注 / lambda 无调用点期望）→ 无约束；
    /// - `Void` 返回位（过程性 return）；
    /// - 元类型返回位（证明函数，体是谓词不是 Type 值）；
    /// - `Never` 载荷（solver 爆炸原理 `unify(Never, _)` 恒放行，solver.rs）。
    ///
    /// 位置：与 [`Self::check_body_tail_type`] 同款 #353 口径——优先指向声明
    /// 语句的注解（真正该改的是注解，不是体里那个值），无注解 span 时退到
    /// return 语句（lambda 体路径，`tail_annotation_span` 属最近声明）。
    pub(super) fn check_return_value_type(
        &mut self,
        found: &MonoType,
        stmt_span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        let Some(expected) = self.expected_return_type.clone() else {
            return Ok(());
        };
        if expected == MonoType::Void || matches!(expected, MonoType::MetaType { .. }) {
            return Ok(());
        }
        // 先推进推断再比较：载荷若是组合表达式，类型可能还是未解的约束变量
        let found = self.solver.resolve_type(found);
        let expected = self.solver.resolve_type(&expected);
        // 与块尾表达式对照同一份判据（`exit_type_matches`）：借用形与值形在
        // 值位是同一个值，先对齐再判。
        if !self.exit_type_matches(&found, &expected) {
            let at = self.tail_annotation_span.unwrap_or(stmt_span);
            return Err(Box::new({
                let names =
                    crate::frontend::core::types::mono::render_type_names(&[&expected, &found]);
                ErrorCodeDefinition::return_type_mismatch(&names[0], &names[1])
                    .at(at)
                    .build()
            }));
        }
        Ok(())
    }
    /// 为未注解绑定补全推断确定的返回位（非拒绝式，不新增诊断）。
    ///
    /// 未注解分支在体检查前注册的返回位是自由 `TypeVar` 且不设置
    /// `expected_return_type`，体尾 `return` 与尾表达式均不与它统一。这里收集体
    /// 检查已算出的载荷与尾值，先在克隆 solver 沙箱试统一——全部相容且结果不含
    /// 未解 TypeVar 时才提交真实 solver 并按声明键回写 `type_ledger`/`scope` 中的
    /// 函数类型；不一致或仍含变量时直接不写回，维持原有类型与诊断不变。
    fn bind_inferred_return_type(
        &mut self,
        name: &str,
        decl_stmt_key: usize,
        fn_type: MonoType,
        mut candidates: Vec<MonoType>,
        tail_ty: Option<MonoType>,
    ) {
        let MonoType::Fn { return_type, .. } = &fn_type else {
            return;
        };
        if let Some(tail) = tail_ty {
            candidates.push(tail);
        }
        candidates.retain(|ty| *ty != MonoType::Never);
        if candidates.is_empty() {
            return;
        }
        let mut trial = self.solver.clone();
        for ty in &candidates {
            if trial.unify(return_type, ty).is_err() {
                return;
            }
        }
        let resolved_ret = trial.resolve_type(return_type);
        if resolved_ret == MonoType::Never
            || crate::frontend::core::types::substitute::contains_type_vars(&resolved_ret)
        {
            return;
        }
        if self.solver.unify(return_type, &resolved_ret).is_err() {
            return;
        }
        let resolved_fn_type = self.solver.resolve_type(&fn_type);
        self.scope.update_var_type_at_declaration(
            name,
            decl_stmt_key,
            PolyType::mono(resolved_fn_type),
        );
    }

    /// 检查函数语句
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_fn_stmt(
        &mut self,
        name: &str,
        type_annotation: Option<&crate::ast::Type>,
        params: &[Param],
        body_stmts: &[Stmt],
        expression_body: Option<&Expr>,
        _span: crate::util::span::Span,
        name_span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        // 签名形参的唯一来源：注解里的 Type::Fn 链（6.5.2：不再有并行形参表）
        let signature = type_annotation
            .map(crate::ast::Type::fn_params_flat)
            .unwrap_or_default();
        // #353：记录绑定语句的位置，供尾表达式不符时指向它（而非体的末行）。
        // 真正该改的是注解所在的声明，不是体里那个（可能完全正确的）值。
        self.tail_annotation_span = Some(_span);
        // RFC-011b：收集约束形参（`T: Add` 的标注名为接口名）——定义体内
        // 运算符延迟派发的依据
        {
            let constraints: Vec<(String, String)> = signature
                .iter()
                .filter_map(|p| match &p.ty {
                    Some(crate::ast::Type::Name { name: n, .. })
                        if self.trait_table.has_trait(n)
                            || crate::frontend::core::sema::operator_interfaces::spec(n)
                                .is_some() =>
                    {
                        Some((p.name.clone(), n.clone()))
                    }
                    _ => None,
                })
                .collect();
            self.current_fn_param_constraints = if constraints.is_empty() {
                None
            } else {
                Some(constraints.into_iter().collect())
            };
        }
        let generic_params = classify_generic_params(
            &signature,
            &|name| {
                crate::frontend::core::sema::is_trait_bound_name(name, |x| {
                    self.trait_table.has_trait(x)
                })
            },
            // const 参数可接受的类型名：唯一权威在 L3 的探针
            &crate::frontend::core::sema::probe::SemanticProbe,
        );

        // 检查是否与结构体重名
        if let Some(existing) = self.scope.get_var(name) {
            if let MonoType::Struct(_) = &existing.body {
                return Err(Box::new(
                    ErrorCodeDefinition::duplicate_definition(name)
                        .at(_span)
                        .build(),
                ));
            }
        }

        // 记录本函数的声明序类型参数名（调用点做类型参数替换时要用）。
        // 只登记非空的情况，避免污染普通函数。
        // #511：收名与登记口同规——Type 参数全收；Const 候选按用途精筛
        // （`const_binders` 即 `resolve_const_candidates` 的命中者）收，
        // 落空候选（值参数段的 `(n: Int)`）不得混入。块体在下方
        // `resolved`/`const_binders` 就绪后执行。
        let type_generic_params: Vec<_> = generic_params
            .iter()
            .filter(|p| matches!(p.kind, crate::ast::GenericParamKind::Type))
            .collect();

        // 解析器只按语法已知的 `Type` 擦除类型形参；`(T: TaskSafe)` 这类接口约束
        // 由语义层分类为类型形参，但解析器可能把 RHS lambda 合成一层以该形参为值
        // 参数的包装。若体恰为该包装（唯一语句是内层 lambda）且外层参数名全属当前
        // 类型形参，则剥回作者写的值函数，后续注册与体检查都使用真实值形参。
        let normalized_implementation =
            if !type_generic_params.is_empty() && body_stmts.len() == 1 && !params.is_empty() {
                let type_names: std::collections::HashSet<&str> = type_generic_params
                    .iter()
                    .map(|param| param.name.as_str())
                    .collect();
                if params
                    .iter()
                    .all(|param| type_names.contains(param.name.as_str()))
                {
                    match &body_stmts[0].kind {
                        crate::ast::StmtKind::Expr(expr) => match expr.as_ref() {
                            Expr::Lambda {
                                params: inner_params,
                                body: inner_body,
                                ..
                            } => Some((inner_params.clone(), inner_body.stmts.clone())),
                            _ => None,
                        },
                        _ => None,
                    }
                } else {
                    None
                }
            } else {
                None
            };
        let (params, body_stmts): (&[Param], &[Stmt]) = match &normalized_implementation {
            Some((inner_params, inner_body)) => (inner_params, inner_body),
            None => (params, body_stmts),
        };

        // === 函数 const 泛型判定（量词事实） ===
        // 判定不在这里发生：唯一分类器由唯一解析源 `ast::resolve_param_quantities`
        // 调用，结论写成 `Param::quantity == Some(Zero)`（量词读数 / issue #533）；
        // `const_binders` 只是该事实的投影。
        let resolved_params = {
            // RFC-027a：谓词应用的实参位是编译期表达式（值）而非类型引用
            //（`Terminates(b)` 的 `b`），不得计入 const 用途——见
            // `ast::name_used_as_type` 的 `is_predicate` 参数。
            // 判据单源（3.20.9 / #522 起来源换声明级）：读 `predicate_names`——
            // checker.rs 注入点从类型级命名空间（`probe::TypeLevelNamespace`）clone
            // 传入，与 A 面（`is_predicate_application`，判据即同一 namespace 查询）
            // 同一判据源 by construction。
            //
            // 命名空间问答注入本面的「已声明类型」集合（`type_names`，与下方
            // `ParamClassifier::is_type_name` 同一事实源，也与 checker 三面的
            // `is_declared_type_name` 同一集合）：候选名解析到已声明类型 ⇒
            // 与形参无关，候选落空（SPEC §7.1 第 1、2 条）。
            //
            // 「类型位置」= 声明的**全部 `Type` 子树**（SPEC type-system §7.1）：形参标注、
            // 返回类型、内层 `Fn` 的形参类型都是同一棵树的子树。只扫「返回位 + 返回位
            // 内层 Fn 的形参标注」会**漏掉本层形参自己的标注** ⇒ `f: (N: Int, M: N) -> Int`
            // 里 `M: N` 的 `N` 从未计入用途 ⇒ `const_binders` 为空 ⇒ `M` 的标注停在裸名
            // `N`（实测 E1012「expected int64, found N」）。`Fn` 臂本就递归形参与返回位，
            // 故整棵树一次收口，不按位置分情况。
            let cls = crate::ast::ParamClassifier {
                is_const_param_type: &|n| {
                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                },
                is_type_name: &|n| self.type_names.contains(n),
                is_predicate: &|n| self.predicate_names.contains(n),
            };
            let type_positions: Vec<&crate::ast::Type> = type_annotation.iter().copied().collect();
            crate::ast::resolve_param_quantities(&signature, &type_positions, &cls)
        };

        let resolved = crate::frontend::core::sema::const_param::resolve_const_candidates(
            &generic_params,
            &resolved_params,
            type_generic_params.len(),
        );
        let const_binders: Vec<crate::frontend::core::types::const_data::ConstVarDef> =
            resolved.const_binders;

        // #511：声明序类型参数名填表（Type 全收 + 用途命中的 const 参数）。
        // 按声明序合排：`generic_params` 就是签名声明序，filter 保序即可。
        {
            let const_names: std::collections::HashSet<&str> =
                const_binders.iter().map(|c| c.name.as_str()).collect();
            let selected: Vec<&crate::ast::GenericParam> = generic_params
                .iter()
                .filter(|p| {
                    matches!(p.kind, crate::ast::GenericParamKind::Type)
                        || (matches!(p.kind, crate::ast::GenericParamKind::Const { .. })
                            && const_names.contains(p.name.as_str()))
                })
                .collect();
            let names: Vec<String> = selected.iter().map(|p| p.name.clone()).collect();
            let bounds: Vec<Vec<MonoType>> = selected
                .iter()
                .map(|p| {
                    if matches!(p.kind, crate::ast::GenericParamKind::Type) {
                        p.constraints
                            .iter()
                            .map(|constraint| self.mono_from_annotation(constraint))
                            .collect()
                    } else {
                        Vec::new()
                    }
                })
                .collect();
            if !names.is_empty() {
                self.generic_fn_type_params.insert(name.to_string(), names);
                self.generic_fn_type_bounds.insert(name.to_string(), bounds);
            }
        }

        // 声明驱动的形参对照：实现写的每一位形参都必须有
        // 声明的运行期形参位与之对应。声明侧位数 = 签名里不占编译期位的形参总数
        //（类型泛型位与用途分析命中的 const 泛型位不占运行期槽；**柯里外层位占**——
        // `gt: (t: Int) -> (x: Int) -> Bool = (x) => x > t` 的 t 在体内是可引用的
        // 运行期值，见下方的 #295 补参）。
        //
        // **口径订正（实测）**：曾按「实现头所绑那一层」的位数（最内层组）
        // 对照，意图让柯里与平铺同码——但柯里声明的实现头**本就该列出全部柯里值位**：
        // `add3: (a: Int) -> (b: Int) -> (c: Int) -> Int = (a, b, c) => a + b + c` 是
        // 既有可运行写法（tests/integration/curry_codegen.rs 与 curry_execution.rs 各
        // 有一条判据），按层对照会把它判成 E1112。故按**拍平**的运行期值位对照
        //（`runtime_value_params`）：它回答的正是「调用要按序给几个值」，与 E1112 的
        // 文案（declares N parameters）同义。
        //
        // 另记（既有缺口，本批不修）：**柯里声明配多形参实现头的绑定本身不通**——形参多于
        // 所绑那一层时，那几位的类型取不到声明来源。实测：
        // `(A: Int) -> (B: String) -> String = (x, y) => y` 报 E3006（变量在 IR 阶段未解析）、
        // `= (x, y) => y.len()` 报 E1053（对未解析类型变量取字段）、`= (x, y) => x` 报 E1012。
        // 故「`(x, y) => 1` 不报 E1112」不等于绑定成功：该格函数体不引用形参，仅因不暴露才
        // 静默通过；`add3` 三层同型也只是 unify 成立。E1112 维持拍平口径的理由是
        // 「元数 = 调用要按序给几个值」，与绑定是否接通无关。
        // 登记见任务 6.8.3 的提交信息
        // §八「残留」第 1 条。
        //
        // 多出的位没有值可绑：旧行为静默接受，实测 `f: () -> Int = (a: Int) => a`
        // check 绿、运行期 f() 拿到 void（`f() + 1` 到运行期才报 E6007）。
        // 反向（实现少于声明）不在此报：缺席的位由下方 #295 用声明名补齐，函数照常
        // 按声明的元数调用——那是「实现不给某个位起名」，不是「多出一个位」。
        //
        // 位置取**最早可判定点**（注册/环境变更之前）：此处报错不得留下
        // expected_return_type / result_err_stack 的半更新状态。
        if matches!(type_annotation, Some(crate::ast::Type::Fn { .. })) {
            // 运行期值位个数取**权威切法**（与 parser / ir_gen 同一 helper），
            // 不再各自用「签名剔除类型名 / const 名」另算一份。
            // **实现头绑定序列**（形参 − 类型参数 − 编译期值参数，SPEC §7.1）：调用点
            // 实参序列另算（编译期值参数仍占实参位，RFC-011 §4.1 的 factorial 例即如此）。
            let cls = crate::ast::ParamClassifier {
                is_const_param_type: &|n| {
                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                },
                is_type_name: &|n| self.type_names.contains(n),
                is_predicate: &|n| self.predicate_names.contains(n),
            };
            let declared_value_slots = type_annotation
                .map(|t| t.runtime_value_params_cls(&cls).len())
                .unwrap_or(0);
            if params.len() > declared_value_slots {
                return Err(Box::new(
                    ErrorCodeDefinition::implementation_param_count_mismatch(
                        name,
                        declared_value_slots,
                        params.len(),
                    )
                    .at(params[declared_value_slots].span)
                    .build(),
                ));
            }
        }

        // 将函数自身注册到变量环境中。
        //
        // 两个产物，别混：
        // - **注册形态**（registered，进 scope 给调用点）：类型泛型嵌套剥掉
        //   类型层（调用点由类型推断填充，RFC-011）；const 柯里化与闭包包装
        //   保持柯里形态（`f: (N: Int) -> (n: N) -> Int` 的 `f(42)(5)` 是两次
        //   应用）。
        // - **值级形态**（value_sig，给函数体）：函数体到底是哪层函数——
        //   闭包包装形态（parser 对 `-> ((b: Int) -> R) = (b) => ...` 且首组
        //   含值参数时包成「外层返回内层 lambda」）的体是**外层**函数；
        //   其余（curried 泛型、普通函数）的体是**最内层**值函数。
        //
        // 类型参数名 → 新鲜类型变量（与签名同一批变量）：函数体值位置引用
        // 类型参数（如 `Result(T, E).err(e)` 的 T/E）以此为解析依据。
        let mut value_sig: Option<(Vec<MonoType>, MonoType)> = None;
        let mut inferred_fn_binding: Option<(usize, MonoType)> = None;
        let mut type_param_vars: std::collections::HashMap<String, MonoType> =
            std::collections::HashMap::new();
        if let Some(type_ann) = type_annotation {
            if let crate::ast::Type::Fn {
                params: param_types,
                return_type,
            } = type_ann
            {
                // RFC-027 §6.1：形参上的精化标注同样是**透明**的——`b` 的值就是
                // 它的基类型。此前这里用裸 `MonoType::from`，精化形参停在名义形态
                // `NonNegative(b)`，于是 1) 体内 `b` 当值用报 E1012/E1002，
                // 2) 任何调用方传入基类型都报 E1002（**连 `f(5)` 都被拒**，
                // 不是谓词校验，是个坏类型）。故与返回位同规剥除。
                let funnel_params: Vec<MonoType> = param_types
                    .iter()
                    .filter_map(|p| p.ty.as_ref())
                    .map(|t| self.mono_from_annotation(t))
                    .collect();
                let fn_param_types: Vec<MonoType> = funnel_params
                    .into_iter()
                    .map(|t| self.strip_refined_value_type(t))
                    .collect();
                let fn_return_type = self.mono_from_annotation(&return_type.clone());
                // RFC-027：值级返回位的精化剥除（`IsPositive(5)` → `Int`；
                // `Terminates(b)` → 新鲜变量）。不剥则 `Refined` 直接参与 return
                // 统一 → E1002。精化是编译期约束，不是运行时类型。
                let fn_return_type = self.strip_refined_value_type(fn_return_type);

                // RFC-004 括号语义：返回位注解是 `(T)` / `(r: P)` ⇔ 柯里链条
                // 终止——声明的形态是「本函数返回一个 `T` 类型的**值**」。值级
                // 分解时 `value_ret` 必须保持内层 Fn **整体**，不得被下方 while
                // 剥层吸收为参数组（issue #501 形态 A：否则 expected 被剥到
                // 最内层标量）。与 parser 的 paren_return 包装判定同源
                //（`Type::is_paren_complete`）。
                let paren_return_ann = return_type.is_paren_complete();

                // 闭包包装形态（体是外层函数本体）的三种 parser 标记：
                //
                // - `Expr(Lambda)`：parser paren_return 包装合成「外层 lambda 体
                //   = [作者 lambda]」（parser/statements/declarations.rs，#501
                //   形态 C / 语料 03-semantics/paren_return_fn.yx 的 mk）；
                // - `Return(Some(Lambda))`：裸 Fn 链柯里的 RHS 外层 lambda 体是
                //   单表达式（嵌套 lambda），parser 箭头糖把单表达式体糖成
                //   `return` 语句（parser/pratt/led.rs；#501 形态 add——
                //   integration test_curried_fn_assign_and_call，形态 gb2 的
                //   判据测试 paren_return_decomposition）；
                // - `Expr(Return(Some(Lambda)))`：作者在块体里**手写** return
                //   语句且载荷是 lambda——`parse_return_stmt`（parser/statements/
                //   control_flow.rs）的表示是 `StmtKind::Expr` 包 `Expr::Return`，
                //   与箭头糖的 `StmtKind::Return` 是两种并存表示。类型泛型 +
                //   括号返回声明（`(T: Type) -> ((v: T) -> Box(T))`）下，漏认
                //   该形态会落进下方类型泛型注册分支剥一层，expected 被剥到
                //   最内层标量，E1012 假拒绝（issue #546）。
                //
                // 三者同轴：体是外层函数本体（吃外层参数、产出内层函数值），
                // 不是最内层值函数——RFC-004 括号语义 + RFC-010 §3 的统一推论，
                // value_sig 必须取外层整体，不得被下方 while 剥层吸收（剥层把
                // expected_return_type 剥到最内层标量，与体的 return 载荷
                //（内层 Fn）错配成 E1012，#501 形态 A 同一轴）。
                let wrapped_closure = body_stmts.len() == 1
                    && match &body_stmts[0].kind {
                        crate::ast::StmtKind::Expr(e) => match e.as_ref() {
                            crate::ast::Expr::Lambda { .. } => true,
                            // 作者手写 return 的载荷 lambda（issue #546）
                            crate::ast::Expr::Return(Some(payload), _) => {
                                matches!(payload.as_ref(), crate::ast::Expr::Lambda { .. })
                            }
                            _ => false,
                        },
                        crate::ast::StmtKind::Return(Some(e)) => {
                            matches!(e.as_ref(), crate::ast::Expr::Lambda { .. })
                        }
                        _ => false,
                    };

                let mut subst = std::collections::HashMap::new();
                for gp in &type_generic_params {
                    let fresh_var = self.solver.new_var();
                    subst.insert(gp.name.clone(), fresh_var.clone());
                    type_param_vars.insert(gp.name.clone(), fresh_var);
                }
                // 6.8.7（A 路径，用户裁决 2026-11-05）：const binder **不进**注册签名的
                // 替换表——`(n: N)` 的 `TypeRef("N")` 保留为「可定点替换的记号」，
                // 由调用点的 `collect_const_arg_instantiation_request` 按
                // `Literal(42)` 定点替换（6.8.5 同一 helper）。此前在这里把 N 抹成
                // Int(64)，`n: N` 的单值约束因此从未被强制（实测 `f(42)(5)` 通过）。
                // 体内检查另有自己的 `const_subst`（见下方 check_fn_def_with_subst），
                // 不受本条影响。
                let substituted_ret = fn_return_type.clone().substitute(&subst);
                let substituted_params: Vec<MonoType> = fn_param_types
                    .iter()
                    .map(|t| t.clone().substitute(&subst))
                    .collect();

                let (registered_params, registered_ret) = if wrapped_closure {
                    // 闭包包装：整体替换后的柯里形态（体检查走外层）
                    (substituted_params, substituted_ret)
                } else if !type_generic_params.is_empty() {
                    // 类型泛型：
                    // - 嵌套形态（`(T: Type, E: Type) -> ((self: &Result(T, E)) -> Bool)`）
                    //   return_type 整体是内层 Fn，替换后剥出值级参数与返回类型；
                    // - 平铺形态（`mk: (A: Type, item: A) -> Box(A)`）**不剥也不替换**，
                    //   保持 TypeRef 名字的完整槽位形态——调用点 monomorphize 按
                    //   声明名（TypeRef）绑类型实参、split_curry 按位消化类型槽，
                    //   提前替换成 TypeVar 会断开声明名链路（generic_slot_alignment
                    //   回归实证）。
                    if let MonoType::Fn {
                        params: inner_params,
                        return_type: inner_ret,
                        ..
                    } = substituted_ret
                    {
                        (inner_params, *inner_ret)
                    } else {
                        (fn_param_types, fn_return_type)
                    }
                } else {
                    // const 柯里 / 普通函数：整体替换后的形态
                    (substituted_params, substituted_ret)
                };

                // 值级形态：闭包包装（体是外层本体，三种标记见上）与返回位
                // 括号声明的完整类型（RFC-004，链条终止）都取外层整体——
                // `value_ret` 保持内层 Fn 整体（issue #501 形态 A/B）；否则
                //（裸 Fn 链柯里且体不是外层 lambda 本体：平铺柯里、const 柯里、
                // 类型泛型柯里）体是最内层值函数，while 剥层照旧
                //（generic_slot_alignment 回归实证背书）。
                let (value_params, value_ret) = if wrapped_closure || paren_return_ann {
                    (registered_params.clone(), registered_ret.clone())
                } else {
                    let mut vp = registered_params.clone();
                    let mut vr = registered_ret.clone();
                    while let MonoType::Fn {
                        params: inner_params,
                        return_type: inner_ret,
                        ..
                    } = vr
                    {
                        vp = inner_params;
                        vr = *inner_ret;
                    }
                    (vp, vr)
                };

                value_sig = Some((value_params, value_ret));

                let fn_type = MonoType::Fn {
                    params: registered_params,
                    return_type: Box::new(registered_ret),
                };
                let poly = if const_binders.is_empty() {
                    PolyType::mono(fn_type)
                } else {
                    PolyType::new_with_const(Vec::new(), const_binders.clone(), fn_type)
                };
                self.scope.add_var(name.to_string(), poly, false, name_span);
            }
        } else {
            let param_types: Vec<MonoType> = params
                .iter()
                .map(|p| {
                    p.ty.as_ref()
                        .map(|t| self.mono_from_annotation(&t.clone()))
                        .unwrap_or_else(|| self.solver.new_var())
                })
                .collect();

            let fn_type = MonoType::Fn {
                params: param_types,
                return_type: Box::new(self.solver.new_var()),
            };
            let decl_stmt_key = self.scope.current_stmt_key();
            self.scope.add_var(
                name.to_string(),
                PolyType::mono(fn_type.clone()),
                false,
                name_span,
            );
            inferred_fn_binding = Some((decl_stmt_key, fn_type));
        }

        // Result 错误类型（用于 `?` 运算符检查）——取值级返回类型的 E 位
        //（已替换为新鲜类型变量，不再是悬空的 TypeRef 名字）
        let fn_result_err = value_sig.as_ref().and_then(|(_, ret)| match ret {
            m if m.is_result() => {
                let args = m.generic_args().unwrap();
                Some(args[1].clone())
            }
            _ => None,
        });
        self.result_err_stack.push(fn_result_err);

        // 预期返回类型（用于 return 语句类型检查）——值级返回类型
        self.expected_return_type = value_sig.as_ref().map(|(_, ret)| ret.clone());

        // 补充 curry 后续组的值参数（如 `factorial: (N: Int) -> (n: N) -> Int` 的 `n`）。
        // 跳过：Type 泛型参数（编译期擦除）、用途分析注册的 const 泛型参数（经 const_subst 注册）。
        // 注（#295）：classify 为 Const 但用途分析未命中的参数（如 `gt: (t: Int) -> ...` 的 t
        // 仅在 body 值位置引用）是普通值参数，必须补进 params——此前两头落空，
        // body 引用报 Unknown variable。
        let type_param_names: std::collections::HashSet<&str> = type_generic_params
            .iter()
            .map(|p| p.name.as_str())
            .collect();
        let const_binder_names: std::collections::HashSet<&str> =
            const_binders.iter().map(|cb| cb.name.as_str()).collect();

        // 实现头第 i 位的**声明来源**：按位对齐到声明里「实现头所绑那一层」的运行期
        // 值位（`ast::Type::impl_head_runtime_params`，与 parser 合成块体实现头同一个
        // helper—— 收口，6.8.3 F1d）。两件事共用这一份列表，
        // 不再各切一刀：① E1011 的标注对照（声明侧类型）；② 体内形参绑定（声明标注原文）。
        //
        // **必须是声明标注原文**（不是值级签名替换后的形态）：`TypeRef("T")` 是单态化
        // 按声明名改写调用点实参的链路，替换成匿名 TypeVar 会断链（parser 停填后这是
        // 「实现头缺标注」的唯一来源；实测跨单元泛型链停在 `b.g` 未特化）。
        //
        // 只取前 N 位（N = 实现头形参数）：下方 #295 补参追加的位不走这里。个数不等时
        // 多出的实现形参没有声明位（例如柯里声明配多形参实现头——那是既有缺口，
        // 见提交信息的登记：绑定路径未接通，本批不扩面）。
        let declared_value_params: Option<Vec<Param>> = type_annotation.map(|ann| {
            let cls = crate::ast::ParamClassifier {
                is_const_param_type: &|n| {
                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                },
                is_type_name: &|n| self.type_names.contains(n),
                // 与 const 用途精筛同一事实源（`predicate_names`，3.20.8 起单点）。
                is_predicate: &|n| self.predicate_names.contains(n),
            };
            let layer_params: Vec<Param> = ann
                .impl_head_runtime_params(
                    &|n| {
                        self.trait_table.has_trait(n)
                            || crate::frontend::core::sema::operator_interfaces::spec(n).is_some()
                    },
                    &cls,
                )
                .into_iter()
                .take(params.len())
                .collect();
            let layer_params_is_empty = layer_params.is_empty();
            layer_params
                .into_iter()
                .chain(if layer_params_is_empty {
                    // 柯里类型绑定：外层组只有 `(T: TaskSafe)` 类型形参，`impl_head_layer`
                    // 看不到返回位内层的值形参。此时从拍平签名剔除类型/const 形参得到
                    // 声明值形参，避免实现体值形参退化成与 T 失去关联的 fresh TypeVar。
                    signature
                        .iter()
                        .filter(|p| {
                            !type_param_names.contains(p.name.as_str())
                                && !const_binder_names.contains(p.name.as_str())
                        })
                        .cloned()
                        .collect::<Vec<_>>()
                        .into_iter()
                } else {
                    Vec::new().into_iter()
                })
                .take(params.len())
                .collect()
        });

        let mut params: Vec<Param> = params.to_vec();
        for p in &signature {
            if !type_param_names.contains(p.name.as_str())
                && !const_binder_names.contains(p.name.as_str())
                && !params.iter().any(|ep| ep.name == p.name)
            {
                params.push(p.clone());
            }
        }

        // 如果有 const 泛型参数，构建 subst 传给 check_fn_def_with_subst
        let const_subst = if !const_binders.is_empty() {
            let mut subst = std::collections::HashMap::new();
            for cb in &const_binders {
                let base_ty = match cb.kind {
                    crate::frontend::core::types::const_data::ConstKind::Int(_) => {
                        MonoType::Int(64)
                    }
                    crate::frontend::core::types::const_data::ConstKind::Bool => MonoType::Bool,
                    crate::frontend::core::types::const_data::ConstKind::Float(_) => {
                        MonoType::Float(64)
                    }
                };
                subst.insert(cb.name.clone(), base_ty);
            }
            subst
        } else {
            std::collections::HashMap::new()
        };

        let task_safe_scope = type_generic_params
            .iter()
            .map(
                |param| crate::frontend::core::sema::task_safe::LexicalTypeParam {
                    name: param.name.clone(),
                    bounds: param
                        .constraints
                        .iter()
                        .map(|constraint| self.mono_from_annotation(constraint))
                        .collect(),
                    type_var: match type_param_vars.get(&param.name) {
                        Some(MonoType::TypeVar(type_var)) => Some(*type_var),
                        _ => None,
                    },
                },
            )
            .collect::<Vec<_>>();
        let saved_task_safe_scope =
            std::mem::replace(&mut self.current_task_safe_scope, task_safe_scope);
        let saved_inferred_returns = std::mem::take(&mut self.inferred_return_types);
        let out = self.check_fn_def_with_subst(
            name,
            &params,
            body_stmts,
            expression_body,
            _span,
            &const_subst,
            declared_value_params.as_deref(),
            &type_param_vars,
        );
        let inferred_returns =
            std::mem::replace(&mut self.inferred_return_types, saved_inferred_returns);

        if out.is_ok() {
            if let Some((decl_stmt_key, fn_type)) = inferred_fn_binding {
                let tail_ty = self.body_value_ty(body_stmts, expression_body);
                self.bind_inferred_return_type(
                    name,
                    decl_stmt_key,
                    fn_type,
                    inferred_returns,
                    tail_ty,
                );
            }
        }

        // Clear expected return type after function body checking
        self.expected_return_type = None;

        // 退出函数 Result 上下文
        let _ = self.result_err_stack.pop();
        self.current_fn_param_constraints = None;
        self.current_task_safe_scope = saved_task_safe_scope;

        out
    }
}
