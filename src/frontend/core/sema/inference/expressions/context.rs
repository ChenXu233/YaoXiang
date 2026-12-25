//! 注入面、身份/表查询与作用域委托族。
//!
//! 与 `super`（`expressions/mod.rs`）的分界：本文件只放「把外部状态放进推断器」
//! 与「按身份键查注入表」两类面；表达式语义在 `expr.rs` / `operators.rs` /
//! `match.rs`，调用裁决在 `call/`。方法迁出前已是 `pub` / `pub(super)`。

use super::ExpressionInferrer;
use crate::frontend::core::sema::environment::MethodOverloadCandidates;
use crate::frontend::core::sema::import_face::ImportFace;
use crate::frontend::core::sema::inference::existential;
use crate::frontend::core::sema::judgement::decide;
use crate::frontend::core::types::eval::written_table::TypeTable;
use crate::frontend::core::types::identity::DefPath;
use crate::frontend::core::types::{MonoType, PolyType, TypeConstraintSolver};
use crate::util::diagnostic::{ErrorCodeDefinition, Result};
use std::collections::{HashMap, HashSet};

impl<'a> ExpressionInferrer<'a> {
    /// 获取求解器引用（可变）
    pub fn solver(&mut self) -> &mut TypeConstraintSolver {
        self.solver
    }
    /// #321 W1003：注入导入名监视集（StatementChecker 委托表达式检查前调用）
    pub fn set_import_watch(
        &mut self,
        names: &HashMap<String, String>,
    ) {
        self.import_watch
            .extend(names.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    /// #321 W1003：取走已使用名集合（委托方回收合并）
    pub fn take_import_used(&mut self) -> HashSet<String> {
        std::mem::take(&mut self.imported_used)
    }
    /// 注入模块别名集合（#396）：FieldAccess 在模块别名上取成员失败时按
    /// 模块语义报 E1043，而非 struct 语义的 E1042。
    pub fn set_module_aliases(
        &mut self,
        aliases: &'a std::collections::HashSet<String>,
    ) {
        self.module_aliases = Some(aliases);
    }
    /// 注入模块别名 → 模块限定键表（限定调用的实例化请求用，见字段注释）。
    pub fn set_module_namespaces(
        &mut self,
        namespaces: &'a HashMap<String, String>,
    ) {
        self.module_namespaces = Some(namespaces);
    }
    /// #321 W1003：变量成功解析时调用——命中监视集的名字记为已使用
    pub(super) fn note_import_use(
        &mut self,
        name: &str,
    ) {
        if let Some(report_as) = self.import_watch.get(name) {
            let report_as = report_as.clone();
            self.imported_used.insert(report_as);
        }
    }
    /// RFC-011a §6：在"具体→存在"兼容判定通过的位置收集包装点。
    /// 成员违规（具体类型未实现接口）以 E1101 返回。
    pub(crate) fn collect_existential_coercions(
        &mut self,
        expr: &crate::ast::Expr,
        expected: &MonoType,
    ) -> Result<()> {
        let (mut coercions, errors) = existential::collect_existential_coercions(
            self.solver,
            self.scope,
            self.type_defs,
            self.generic_type_defs,
            expr,
            expected,
        );
        if let Some(err) = errors.into_iter().next() {
            return Err(err);
        }
        self.existential_coercions.append(&mut coercions);
        Ok(())
    }
    /// 设置方法绑定表（键是方法身份）
    pub fn set_method_bindings(
        &mut self,
        bindings: &'a HashMap<DefPath, MonoType>,
    ) {
        self.method_bindings = bindings;
    }
    /// 设置导入面（D-5）：方法身份的解析只经它
    pub(super) fn mono_from_annotation(
        &self,
        ty: &crate::ast::Type,
    ) -> MonoType {
        match self.import_face {
            Some(face) => face.mono_from_annotation(ty),
            None => MonoType::from(ty.clone()),
        }
    }
    pub fn set_import_face(
        &mut self,
        face: &'a ImportFace,
    ) {
        self.import_face = Some(face);
    }
    /// 写出类型名 → 类型身份：委托导入面的**唯一实现**。
    ///
    /// 只有经 TypeDefinition 声明的类型解析出身份；幻名/类型族/内建/类型参数
    /// 返回 None（调用方保持平路径）。
    pub(super) fn type_identity(
        &self,
        written: &str,
    ) -> Option<crate::frontend::core::types::identity::Nominal> {
        self.import_face?.type_identity(
            crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(written),
        )
    }
    /// 把刚由**写出名**构造出的平路径类型升格为身份（构造器/变体/枚举路径）。
    ///
    /// 与 [`Self::mono_from_annotation`] 同一个解析器：构造器产生的类型名与
    /// 注解侧的类型名必须成对注入，否则 `T(...)` 与 `x: T` 在判等点分属
    /// 平路径与身份、合法程序被误拒。
    pub(super) fn resolve_identity(
        &self,
        ty: MonoType,
    ) -> MonoType {
        match self.import_face {
            Some(face) => {
                crate::frontend::core::types::substitute::resolve_nominal_identities(&ty, &|w| {
                    face.type_identity(
                        crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(w),
                    )
                })
            }
            None => ty,
        }
    }
    /// 写出名 → 名义类型（解析不到保持平路径）：查表/判等前的统一形状。
    pub(super) fn nominal_for(
        &self,
        written: &str,
    ) -> crate::frontend::core::types::identity::Nominal {
        self.type_identity(written).unwrap_or_else(|| {
            crate::frontend::core::types::identity::Nominal::flat(written)
                .expect("type name must be bare and non-empty")
        })
    }
    /// 名义类型 → `env.types` 的本地表项（L3-1b S4 的唯一消费入口）。
    ///
    /// 平路径（内建/类型参数/单文件类型）本地键就是裸名——与今天同一条事实；
    /// 带模块身份查派生索引（身份→本地键）。**带模块但没有索引项 = 查不到**，
    /// 不回落到裸名：同名不同模块的两个类型正是在裸名上重合的。
    pub(super) fn type_def(
        &self,
        nominal: &crate::frontend::core::types::identity::Nominal,
    ) -> Option<&'a PolyType> {
        let defs = self.type_defs;
        if nominal.module().is_empty() {
            return defs.get(nominal.bare());
        }
        let key = self.type_identity_index?.get(nominal)?;
        defs.get(key.as_str())
    }
    /// δ 展开（**只用于操作分发**）：把类型别名逐跳展开到它的定义体。
    ///
    /// 判据：RFC-010 §5 的类型别名与本体同义（`IntList: Type = List(Int)`），
    /// 别名上必须能做与本体相同的操作。判等路径早已在归一化里做 δ 展开
    /// （`layers/equivalence.rs` 的 `normalize_type`），但**操作分发**（索引、
    /// 字段访问）此前只认一层、且只认 `Struct` 体——于是 `x: IntList = [1,2,3];
    /// x[0]` 报「不可索引」、链式别名 `A: Type = B; B: Type = P` 上取字段报
    /// 「非结构体」（#623）。
    ///
    /// 只沿 `TypeRef` 链走：别名指向别名时下一跳继续，`visited` 防环、跳数上限
    /// 兜底；展开不到本体就返回原类型——**宁可少展开，不许猜**。
    ///
    /// **不改写已记录的类型**：调用方仍用展开前的类型做诊断，用户看到的仍是
    /// 自己写的别名。
    pub(super) fn expand_alias_chain(
        &self,
        ty: MonoType,
    ) -> MonoType {
        /// 别名链跳数上限：超过即判为病态输入，保持原类型（不是语义界限，
        /// 只是防环的第二道闸——环由 `visited` 先拦）。
        const MAX_ALIAS_HOPS: usize = 16;
        let mut visited: std::collections::HashSet<
            crate::frontend::core::types::identity::Nominal,
        > = std::collections::HashSet::new();
        let mut current = ty;
        for _ in 0..MAX_ALIAS_HOPS {
            let MonoType::TypeRef(nominal) = &current else {
                return current;
            };
            let nominal = nominal.clone();
            if !visited.insert(nominal.clone()) {
                return current;
            }
            let Some(body) = self.type_def(&nominal) else {
                return current;
            };
            if body.body == current {
                return current;
            }
            current = body.body.clone();
        }
        current
    }
    /// 名义类型 → 泛型类型定义模板（与 [`Self::type_def`] 同一本地键口径）。
    /// 写名 → 泛型模板（写名经类型表的唯一解析点；标量表与模板表同一身份口径）。
    pub(super) fn generic_def_by_written(
        &self,
        written: &str,
    ) -> Option<&'a crate::frontend::core::sema::environment::GenericTypeDef> {
        self.type_defs
            .resolve_written(written)
            .and_then(|identity| self.generic_type_defs.get(&identity))
    }
    pub(super) fn generic_def(
        &self,
        nominal: &crate::frontend::core::types::identity::Nominal,
    ) -> Option<&'a crate::frontend::core::sema::environment::GenericTypeDef> {
        self.generic_type_defs.get(nominal)
    }
    /// 写名是否为已判定的和类型（写名经类型表的唯一解析点）。
    pub(super) fn has_sum_type(
        &self,
        written: &str,
    ) -> bool {
        self.type_defs
            .resolve_written(written)
            .is_some_and(|identity| self.sum_types.contains_key(&identity))
    }
    /// 名义类型 → 和类型变体表。
    ///
    /// 登记表键 = 身份：**平坦**名义是写名（整模块导入的 scrutinee 类型会以
    /// flat(裸名) 出现），经类型表的唯一解析点换身份后再查；模块化身份直接按
    /// 身份查——不按裸名猜模块。
    pub(super) fn sum_variants(
        &self,
        nominal: &crate::frontend::core::types::identity::Nominal,
    ) -> Option<&'a Vec<crate::frontend::core::sema::environment::SumVariantDef>> {
        if nominal.module().is_empty() {
            let identity = self.type_defs.resolve_written(nominal.bare())?;
            return self.sum_types.get(&identity);
        }
        self.sum_types.get(nominal)
    }
    /// 方法身份的解析入口：委托导入面的**唯一实现**（不在这里另判一份）
    pub fn method_key(
        &self,
        written_type: &str,
        method: &str,
    ) -> Option<DefPath> {
        self.import_face?.method_key(
            crate::frontend::core::sema::import_face::WrittenTypeName::from_ast(written_type),
            method,
        )
    }
    /// Nominal→方法键：委托导入面的唯一实现；仅由 receiver_method_key 使用。
    fn method_key_for_nominal(
        &self,
        nominal: &crate::frontend::core::types::identity::Nominal,
        method: &str,
    ) -> Option<DefPath> {
        self.import_face?.method_key_for_nominal(nominal, method)
    }
    /// 方法键：**接收者身份优先**（D-6），否则按静态类型名解析（D-5）。
    ///
    /// 为什么需要这一档：跨单元**同名类型**（`a.Temp` / `b.Temp`）的接收者在
    /// 类型层面都是 `Struct{name:"Temp"}`，静态类型名在导入面里是歧义名；只有
    /// 绑定登记时写出的名字（`TempA` / `TempB`）能区分它们。非 `Var` 接收者
    /// 没有绑定表可查，退回静态类型名（不猜）。
    pub(super) fn receiver_method_key(
        &self,
        receiver: &crate::ast::Expr,
        nominal: &crate::frontend::core::types::identity::Nominal,
        method: &str,
    ) -> Option<DefPath> {
        if let crate::ast::Expr::Var(name, _) = receiver {
            if let Some(identity) = self.scope.type_identity(name) {
                return Some(DefPath::method(&identity.module, &identity.name, method));
            }
        }
        // 身份优先：模块非空时直接用 (module, 定义名) 取路径；module 为空（flat/
        // 单文件/幻名）必须回落到字符串路径——那里还承担 `is_conflicted` 拒绝面。
        if !nominal.module().is_empty() {
            // 带模块的身份**不得**回落到裸名写名解析：裸名可能命中同名别名/
            // 本单元同名类型，正是同名串味。查不到就是没有方法键。
            return self.method_key_for_nominal(nominal, method);
        }
        self.method_key(nominal.bare(), method)
    }
    /// 该身份下的候选签名（与会话内的形参名组同序）
    pub(super) fn overload_candidates(
        &self,
        key: &DefPath,
    ) -> Option<&'a Vec<MonoType>> {
        self.method_overloads
            .and_then(|m| m.get(key))
            .map(|group| &group.candidates)
    }
    /// 该身份下的声明期形参名组（缺表 = 名字不可用，不按名匹配）
    pub(super) fn overload_param_names(
        &self,
        key: &DefPath,
    ) -> Option<&'a Vec<Vec<String>>> {
        self.method_overloads
            .and_then(|m| m.get(key))
            .map(|group| &group.param_names)
    }
    /// RFC-011b: 注入接口实现登记表（运算符查询的唯一判据）
    pub fn set_interface_impl_registry(
        &mut self,
        registry: &'a HashMap<
            String,
            Vec<crate::frontend::core::sema::environment::InterfaceImplEntry>,
        >,
    ) {
        self.interface_impl_registry = registry;
    }
    /// RFC-010: 注入和类型登记表
    pub fn set_sum_types(
        &mut self,
        sum_types: &'a HashMap<
            crate::frontend::core::types::identity::Nominal,
            Vec<crate::frontend::core::sema::environment::SumVariantDef>,
        >,
    ) {
        self.sum_types = sum_types;
    }
    /// 设置类型定义表
    pub fn set_type_defs(
        &mut self,
        defs: &'a TypeTable,
    ) {
        self.type_defs = defs;
    }
    /// 注入 `env.types` 的派生索引（身份→本地键）；与 `set_type_defs` 同源，
    /// 由 StatementChecker 的 macro 借用传入。本批不查询，S4 的字段/方法解析用。
    pub fn set_type_identity_index(
        &mut self,
        index: &'a HashMap<crate::frontend::core::types::identity::Nominal, String>,
    ) {
        self.type_identity_index = Some(index);
    }
    /// 派生索引只读访问（S3 建面，S4 查询）。
    #[allow(dead_code)]
    pub fn type_identity_index(
        &self
    ) -> Option<&'a HashMap<crate::frontend::core::types::identity::Nominal, String>> {
        self.type_identity_index
    }
    /// 设置泛型类型定义表
    pub fn set_generic_type_defs(
        &mut self,
        defs: &'a HashMap<
            crate::frontend::core::types::identity::Nominal,
            crate::frontend::core::sema::environment::GenericTypeDef,
        >,
    ) {
        self.generic_type_defs = defs;
    }
    /// 设置证明函数基类型表（RFC-027 Phase 2.5 / #523）。
    /// StatementChecker 随委托注入——与注册期 `proof_fn_bases` 同一张表，
    /// 剥精化判据因此单源（见 `strip_refined_with_proof_fns`）。
    pub fn set_proof_fn_bases(
        &mut self,
        bases: &'a HashMap<String, MonoType>,
    ) {
        self.proof_fn_bases = bases;
    }
    /// 设置 native 导出形参名表（#454）
    pub fn set_native_param_names(
        &mut self,
        names: &'a HashMap<String, crate::frontend::core::sema::environment::ExportParamInfo>,
    ) {
        self.native_param_names = names;
    }
    /// 设置调用点形参名表（E1113 的槽位判据，见字段文档）
    pub fn set_declared_call_site_params(
        &mut self,
        params: &'a HashMap<String, crate::frontend::core::sema::checker::CallSiteSlots>,
    ) {
        self.declared_call_site_params = params;
    }
    /// 设置 native arity 区间表（#387）
    pub fn set_native_arities(
        &mut self,
        arities: &'a HashMap<String, (usize, Option<usize>)>,
    ) {
        self.native_arity = arities;
    }
    /// 设置裸名歧义的标准库短名表（issue #577，Var 臂 E1116 判据）
    pub fn set_ambiguous_std_short_names(
        &mut self,
        names: &'a HashMap<String, Vec<String>>,
    ) {
        self.ambiguous_std_short_names = Some(names);
    }
    /// RFC-011b：当前函数的约束形参（定义体延迟派发）
    pub fn set_current_fn_param_constraints(
        &mut self,
        constraints: Option<&'a HashMap<String, String>>,
    ) {
        self.current_fn_param_constraints = constraints;
    }
    /// RFC-011a §3：方法重载候选（候选签名 + 声明期形参名同组）
    pub fn set_method_overloads(
        &mut self,
        overloads: &'a HashMap<DefPath, MethodOverloadCandidates>,
    ) {
        self.method_overloads = Some(overloads);
    }
    /// 注入当前函数**声明注解**的位置（#353 口径）：return 值类型不符的诊断
    /// 指向注解，与语句形态 check_return_value_type 同一落点。
    pub fn set_return_annotation_span(
        &mut self,
        span: Option<crate::util::span::Span>,
    ) {
        self.return_annotation_span = span;
    }
    /// 期望类型（方法重载按期望返回决议）
    pub fn set_current_expected(
        &mut self,
        expected: Option<MonoType>,
    ) {
        self.current_expected = expected;
    }
    /// 注入泛型函数的声明序类型参数名表（调用点做类型参数替换的依据）。
    pub fn set_generic_fn_type_params(
        &mut self,
        params: &'a HashMap<String, Vec<String>>,
    ) {
        self.generic_fn_type_params = params;
    }
    /// 注入泛型函数约束表。
    pub(in crate::frontend::core::sema::inference) fn set_generic_fn_type_bounds(
        &mut self,
        bounds: &'a HashMap<String, Vec<Vec<MonoType>>>,
    ) {
        self.generic_fn_type_bounds = bounds;
    }
    /// 注入当前函数的词法类型参数范围。
    pub(in crate::frontend::core::sema::inference) fn set_current_task_safe_scope(
        &mut self,
        scope: &'a [crate::frontend::core::sema::task_safe::LexicalTypeParam],
    ) {
        self.current_task_safe_scope = scope;
    }
    /// 设置依赖类型环境（效应查询）
    pub fn set_dep_env(
        &mut self,
        dep_env: &'a crate::frontend::core::types::eval::dependent_types::DependentTypeEnv,
    ) {
        self.dep_env = Some(dep_env);
    }
    /// 设置流敏感假设集 Γ（效应注入）
    pub fn set_gamma(
        &mut self,
        gamma: &'a mut crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma,
    ) {
        self.gamma = Some(gamma);
    }
    /// 添加变量到当前作用域
    pub fn add_var(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
    ) {
        self.scope
            .add_var(name, poly, is_mut, crate::util::span::Span::default());
    }
    /// 添加参数（lambda 参数，lambda 体可继承）
    pub fn add_param(
        &mut self,
        name: String,
        poly: PolyType,
        is_mut: bool,
        definition_span: crate::util::span::Span,
    ) {
        self.scope.add_param(name, poly, is_mut, definition_span);
    }
    /// 尝试添加变量到当前作用域
    ///
    /// `span` 转发给 `definition_span`（#433/LSP 语义索引）：for/推导式等表达层级
    /// 绑定的定义事件需要真实声明位置，跳转定义靠它落 `DefId`。
    pub fn try_add_var(
        &mut self,
        name: String,
        poly: PolyType,
        span: crate::util::span::Span,
        is_mut: bool,
    ) -> Result<()> {
        self.scope.add_var(name, poly, is_mut, span);
        Ok(())
    }
    /// 获取变量（从最内层作用域开始查找）
    pub fn get_var(
        &self,
        name: &str,
    ) -> Option<&PolyType> {
        self.scope.get_var(name)
    }
    /// 变量赋值操作 - 统一处理变量赋值并写回 scope
    ///
    /// 统一变量类型并写回 scope，确保后续类型推断能获取最新类型。
    /// 如果变量不存在，则创建新变量。
    /// 这是修复 for 循环等场景类型丢失的关键方法。
    /// 关键：直接使用右侧表达式的类型（new_ty），而不是依赖 solver.resolve()。
    ///
    /// `enforce_unify`：右值是否必须与变量当前类型统一（与带注解初值同口径，
    /// 失败报 E1002）。`x = <右值>` 形式的重赋值必须为 true——此前直接覆写导致
    /// 类型可变（Int 变量可赋 String），漏检到运行时 E6007 才爆（工作流验证 Bug 1）。
    /// false 仅用于无初值注解绑定的占位覆写路径（顶层预注册占位类型随后被
    /// 真实注解类型覆写，覆写是该流程的承重墙，见 rfc011 编译期求值测试）。
    pub fn assign_var(
        &mut self,
        name: &str,
        new_ty: crate::frontend::core::types::MonoType,
        span: crate::util::span::Span,
        enforce_unify: bool,
        assigned_target: Option<&str>,
    ) -> Result<()> {
        if enforce_unify {
            if let Some(poly) = self.scope.get_var(name) {
                let declared = poly.body.clone();
                if let Err(failure) = decide(
                    self.solver,
                    &new_ty,
                    &declared,
                    Some(span),
                    self.type_defs,
                    self.dep_env,
                ) {
                    let declared_target = self
                        .scope
                        .get_var_info(name)
                        .and_then(|info| info.function_target.clone());
                    let declared_params = declared_target
                        .as_deref()
                        .and_then(|key| self.generic_fn_type_params.get(key))
                        .cloned()
                        .unwrap_or_default();
                    let assigned_params = assigned_target
                        .and_then(|key| self.generic_fn_type_params.get(key))
                        .cloned()
                        .unwrap_or_default();
                    if super::super::function_alias::function_values_alpha_equivalent(
                        self.solver,
                        &declared,
                        &new_ty,
                        &declared_params,
                        &assigned_params,
                    ) {
                        self.scope
                            .update_var(name, crate::frontend::core::types::PolyType::mono(new_ty));
                        return Ok(());
                    }
                    return Err(failure.or_site({
                        let names = crate::frontend::core::types::mono::render_type_names(&[
                            &declared, &new_ty,
                        ]);
                        ErrorCodeDefinition::type_mismatch(&names[0], &names[1])
                            .at(span)
                            .build()
                    }));
                }
            }
        }
        // 直接使用右侧表达式的类型更新变量（变量不存在则新建，保持原行为）
        // 注意：new_ty 已经是解析后的正确类型（如 List<Int>），不需要额外 resolve
        self.scope
            .update_var(name, crate::frontend::core::types::PolyType::mono(new_ty));
        Ok(())
    }
    /// 退出循环作用域时，将内部声明的变量提升到外层作用域
    ///
    /// 解决循环退出后变量丢失的问题，确保 IR 生成阶段能获取变量类型。
    pub(super) fn promote_loop_vars_to_parent_scope(&mut self) {
        let current_scope_vars = self.scope.current_scope_vars();

        // 退出当前 scope
        self.scope.exit_block();

        // 将循环内声明的变量添加到外层 scope，保留可变性
        for (name, info) in current_scope_vars {
            self.scope.add_var(
                name,
                info.poly,
                info.is_mut,
                crate::util::span::Span::default(),
            );
        }
    }
    /// 进入新的作用域
    pub fn enter_scope(&mut self) {
        self.scope.enter_block();
    }
    /// 退出当前作用域
    pub fn exit_scope(&mut self) {
        self.scope.exit_block();
    }
    /// 获取当前作用域层级
    pub fn scope_level(&self) -> usize {
        self.scope.scope_level()
    }
    /// #311：语句检查器（StatementChecker）自己递归走 for 体，委托表达式检查时
    /// 把 checker 侧循环深度传入，保证 E1102 判定跨两个 walker 一致
    pub fn set_loop_depth(
        &mut self,
        depth: usize,
    ) {
        self.loop_depth = depth;
    }
    /// 语句侧镜像 set_loop_depth：委托表达式检查时把函数边界深度传入
    /// （命名函数体内 is_top_level=false → 1，模块初始化层 → 0），
    /// 保证 E1109（return 函数外）判定跨两个 walker 同源
    pub fn set_fn_depth(
        &mut self,
        depth: usize,
    ) {
        self.fn_depth = depth;
    }
}
