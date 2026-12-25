//! 模块级编排：`check_module*`、checker 装配与导出面收割。
//!
//! 职责边界见父模块 `checker` 的模块文档；状态全走 `&self` / `&mut self` 的既有字段。

use super::*;

impl TypeChecker {
    /// 检查整个模块
    ///
    /// 在收集模式下，将收集所有错误后统一返回。
    ///
    /// `namespace`：本单元可见的类型级命名空间（`probe::TypeLevelNamespace`
    /// ——「名是不是谓词」的声明级事实， / #522）。单文件入口传
    /// `scan_one(module)`；多文件入口传全部单元的 scan 并集。无默认值——
    /// 漏接即编译错误，不存在默认空集的静默路径。
    pub fn check_module(
        &mut self,
        module: &Module,
        namespace: &crate::frontend::core::sema::probe::TypeLevelNamespace,
    ) -> TypeCheckResult {
        self.type_level_namespace = namespace.clone();
        self.check_module_impl(module, false)
    }

    /// 检查整个模块（收集所有错误模式）
    ///
    /// 启用错误收集模式后，类型检查器会尽可能多地收集错误，
    /// 而不是在第一个错误处停止。适用于 LSP 诊断场景。
    pub fn check_module_collect_all(
        &mut self,
        module: &Module,
        namespace: &crate::frontend::core::sema::probe::TypeLevelNamespace,
    ) -> TypeCheckResult {
        self.type_level_namespace = namespace.clone();
        self.check_module_impl(module, true)
    }
    /// 仅收集模块的顶层签名（RFC-029 多文件编排）。
    ///
    /// 跑 pass1（类型定义）+ pass2（函数/绑定签名），**不检查函数体**。
    /// 用于在构建 Registry 时提取每个文件顶层绑定的真实 `MonoType`。
    /// 函数体里的跨文件引用留到完整三遍（pass3）才检查，彼时 Registry 已就绪。
    ///
    /// `namespace`：Registry 阶段的谓词名可见面（#522）。
    /// 本方法**不执行第零遍**（`env.predicate_defs` 在此阶段为空）、导入
    /// 也未并——谓词判定只能走声明级 namespace，调用方（driver 的
    /// Registry 臂 / 嵌入 std）须传全部可见单元的 scan 并集。
    pub fn collect_signatures(
        &mut self,
        module: &Module,
        namespace: &crate::frontend::core::sema::probe::TypeLevelNamespace,
        predicate_defs: &std::collections::HashMap<
            String,
            crate::frontend::core::sema::predicate_resolver::PredicateDef,
        >,
    ) {
        self.type_level_namespace = namespace.clone();
        // 导入面先成形：pass2 的方法登记要按它定身份，
        // 漏建会让签名收集把本单元类型的方法落进无模块键位（静默错配）。
        self.env.install_import_face(module);
        // H1：先补种本单元谓词表，使 pass1 的记录模型分类看到内联命题体
        //（`Pos(v)` → `v > 0`），而不是 `Call{Pos,[v]}`。
        for (name, def) in predicate_defs {
            self.env.predicate_defs.insert(name.clone(), def.clone());
        }
        // pass1: 类型定义
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            if let crate::ast::StmtKind::TypeDefinition {
                name,
                type_annotation,
                definition,
                ..
            } = &stmt.kind
            {
                self.add_type_definition(name, definition, type_annotation.as_ref(), stmt.span);
            }
            // RFC-010：`unsafe {}` 内的类型定义提升到本作用域（块外可用）
            let mut hoisted = Vec::new();
            self.collect_unsafe_type_defs(stmt, &mut hoisted);
            for (name, definition, annotation, span) in hoisted {
                self.add_type_definition(&name, &definition, annotation.as_ref(), span);
            }
        }
        // pass2: 函数/绑定签名（使其可被前向引用）
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.collect_function_signature(stmt);
        }
        // 记录本模块每个函数的**声明期类型参数名**（按声明序）。
        //
        // 放在签名收集阶段：`embedded_std_module_info` 只跑这一步（不跑函数体），
        // 却需要把名字随导出一并暴露——跨模块调用（`list.len(v)`）的单态化
        // 依赖它们绑定签名里的 `TypeRef("A")`。
        {
            use crate::ast::{GenericParamKind, StmtKind};
            for stmt in &module.items {
                if let StmtKind::Assign {
                    target,
                    type_annotation,
                    ..
                } = &stmt.kind
                {
                    if let crate::ast::Expr::Var(name, _) = target.as_ref() {
                        // 参数位来自 `Type::Fn.params`（`fn_params_flat` 是唯一
                        // 取用入口，递归拍平全部 curry 组）。判据单点：
                        // `classify_generic_params` 收全量泛型形态——
                        // MetaType `(T: Type)`、接口约束 `(T: Add)`（RFC-011b）、
                        // const 候选 `(N: Int)`、类型级函数、Tuple 全 trait——
                        // 与 `StatementChecker` 同源，不再各写一份 matches!。
                        let params = type_annotation
                            .as_ref()
                            .map(crate::ast::Type::fn_params_flat)
                            .unwrap_or_default();
                        let generic_params = crate::ast::classify_generic_params(
                            &params,
                            &|n| {
                                crate::frontend::core::sema::probe::is_trait_bound_name(n, |x| {
                                    self.env.has_trait(x)
                                })
                            },
                            &crate::frontend::core::sema::probe::SemanticProbe,
                        );
                        // Const 候选过 RFC-011 §4.1 两步判定的第二步（精筛）：
                        // fn_params_flat 把全部 curry 组拍平，值参数段的
                        // `(n: Int)` 同样是 CONST_PARAM_TYPES 候选——只有成为 q=0
                        // 绑定（`quantity == Some(Zero)`）的候选才是真 const 泛型，
                        // 落空者不得进名字表（普通函数不填表 ⇒ 跨单元走既有路径）。
                        // 谓词应用的实参位是编译期表达式不是类型引用，照 RFC-027a 排除。
                        // 扫描面 = **整棵 `type_annotation`**（SPEC type-system §7.1：
                        // 「类型位置」指声明中的全部 `Type` 子树）。此前只扫返回位 +
                        // 返回位内层 Fn 的形参，漏掉本层形参自己的标注——`f: (N: Int, M: N)
                        // -> Int` 的 `N` 因此判不出 const 用途。判定单点是唯一分类器：
                        // 本面注入命名空间（`env.types` 的键，SPEC §7.1 的「已声明类型」
                        // 口径，与函数体面 `type_names` 同一集合）与谓词（声明级类型级
                        // 命名空间）两个问答，结论落在 `Param::quantity` 上。
                        let resolved_params = {
                            let cls = crate::ast::ParamClassifier {
                                is_const_param_type: &|n| {
                                    crate::frontend::core::sema::probe::is_const_param_type_name(n)
                                },
                                is_type_name: &|n| self.is_declared_type_name(n),
                                is_predicate: &|n| self.is_predicate_application(n),
                            };
                            let type_positions: Vec<&crate::ast::Type> =
                                type_annotation.iter().collect();
                            crate::ast::resolve_param_quantities(&params, &type_positions, &cls)
                        };
                        let selected: Vec<&crate::ast::GenericParam> = generic_params
                            .iter()
                            .filter(|p| {
                                matches!(p.kind, GenericParamKind::Type)
                                    || (matches!(p.kind, GenericParamKind::Const { .. })
                                        && resolved_params.iter().any(|rp| {
                                            rp.name == p.name
                                                && rp.quantity == Some(crate::ast::Quantity::Zero)
                                        }))
                            })
                            .collect();
                        let names: Vec<String> = selected.iter().map(|p| p.name.clone()).collect();
                        let bounds: Vec<Vec<MonoType>> = selected
                            .iter()
                            .map(|p| {
                                if matches!(p.kind, GenericParamKind::Type) {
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
                            self.declared_fn_type_params
                                .entry(name.clone())
                                .or_insert(names);
                            self.declared_fn_type_bounds
                                .entry(name.clone())
                                .or_insert(bounds);
                        }
                    }
                }
            }
        }

        // RFC-004: 函数签名就位后登记类型体绑定
        self.flush_pending_body_bindings();
    }
    /// StatementChecker 唯一构造点：两处构造点共用的注入清单。
    ///
    /// 共同注入面（改前两构造点逐字重复的 8 张表）在此一次登记；差集注入面
    /// 由 [`StatementCheckerBuildCtx`] 显式承载——主构造点传实值，懒构造点传
    /// `None`/`false`（= 改前懒构造点不注入、字段停在 `new()` 缺省的现状）。
    /// 除 `set_import_watch`（extend 语义）外各 setter 均为字段赋值，注入
    /// 次序不构成观察面。
    fn build_statement_checker(
        &mut self,
        ctx: StatementCheckerBuildCtx,
    ) -> inference::StatementChecker {
        // 6.9.4 P6（**唯一行为翻转点**）：生产 Γ 从 None 变 Some——分支守卫与裸
        // `assert` 的常量等式事实自此进入 q=0 槽的证据判定（此前单测可达、
        // 用户不可达）。两构造点同源（改前 init_body_checker 与 body_checker_mut
        // 的构造实参逐字相同）。
        let trait_table = self.env.trait_table.clone();
        let mut body_checker = inference::StatementChecker::new(
            self.env.solver(),
            Some(crate::frontend::core::sema::proof::assumptions::FlowSensitiveGamma::new()),
            self.dependent_type_env.clone(),
            trait_table,
        );
        // —— 共同注入面 ——
        // 方法身份的解析表（D-5）：表达式推断器的唯一身份入口
        body_checker.set_import_face(self.env.import_face.clone());
        // native 函数签名表；#577 裸名歧义短名表（Var 臂 E1116 判据）；
        // #387 arity 区间表；#454 形参名表（命名实参按名绑定的唯一来源）——
        // 四表随 `add_native_function_types` 同源灌装，随签名面同源传递
        body_checker.set_native_signatures(self.env.native_signatures.clone());
        body_checker.set_ambiguous_std_short_names(self.env.ambiguous_std_short_names.clone());
        body_checker.set_native_arities(self.env.native_arity.clone());
        body_checker.set_native_param_names(self.env.native_param_names.clone());
        // E1113（6.9.2-B）：调用点形参名表随签名面同源注入
        body_checker.set_declared_call_site_params(self.declared_call_site_params.clone());
        body_checker.set_generic_fn_type_bounds(self.declared_fn_type_bounds.clone());
        // 模块注册表（函数体/块作用域 use）；#396 模块别名集合——
        // 模块成员缺失报 E1043 而非 E1042
        body_checker.set_module_registry(self.env.module_registry.clone());
        body_checker.set_module_aliases(self.env.module_aliases.clone());
        // —— 单构造点的全量注入面（#598：不再有「传 None 即不注入」的第二种形态）——
        if let Some(vendor_root) = ctx.vendor_root {
            // RFC-014：vendor 根注入——缺依赖包的 E5001 追加 install 提示
            body_checker.set_vendor_root(vendor_root);
        }
        body_checker.set_generic_type_defs(ctx.generic_type_defs);
        // 方法绑定表与方法重载候选表（键都是方法身份，D-1/D-2）
        body_checker.set_method_bindings(ctx.method_bindings);
        body_checker.set_method_overloads(ctx.method_overloads);
        // RFC-011b: 接口实现登记表（finalize_interface_instantiations 已落表）
        body_checker.set_interface_impl_registry(ctx.interface_impl_registry);
        body_checker.set_sum_types(ctx.sum_types);
        body_checker.set_type_defs(ctx.type_defs);
        body_checker.set_type_identity_index(ctx.type_identity_index);
        body_checker.set_proof_fn_bases(ctx.proof_fn_bases);
        body_checker.set_predicate_names(ctx.predicate_names);
        body_checker.set_type_names(ctx.type_names);
        body_checker.set_const_functions(ctx.const_functions);
        // #321 W1003：模块级导入名监视集（函数体级 use 由
        // process_use_stmt 自行登记）；extend 语义
        body_checker.set_import_watch(ctx.import_watch);
        if ctx.collect_all {
            body_checker.set_collect_all_errors(true);
        }
        body_checker
    }
    /// 构建并安装函数体检查器（check_module_impl 与 #397 导出面收割共用）。
    ///
    /// **契约（#598）**：它是 `StatementChecker` 的**唯一安装点**——不存在
    /// 「懒构造」第二入口。直接调 [`Self::check_stmt`] 的调用方必须先调本函数，
    /// 否则 panic（未初始化不是可恢复的用户错误）。`pub(crate)` 的第二个用途是
    /// 单元测试的直构入口（`sema/tests` 与 `inference/tests` 的语句面用例）。
    ///
    /// 检查器本体经 [`Self::build_statement_checker`] 单点构造（差集 13 表
    /// 全量传实值）；本函数在其上同步两样东西：
    /// ① `env.vars`（native 短名标注为「导入」，避免 E2010 误报）；
    /// ② T3 顶层值绑定占位（前向引用名字可见，pass3/收割执行到时覆盖）。
    /// （W1003 模块级导入名监视集随构造差集注入面传入。）
    pub(crate) fn init_body_checker(
        &mut self,
        collect_all: bool,
    ) {
        // 双表分工（3.20.8 收单点，3.20.9 起来源换声明级——#522）：
        //
        // 1. `proof_fn_bases`——证明函数基类型表（RFC-027 Phase 2.5）：
        //    「返回 Type 的函数名 → 其基类型」。消费者是**剥精化取基类型**
        //    （inference/statements.rs 的 `strip_refined_value_type` 与证明函数
        //    `Refined { base, .. }` 正格化），需要 MonoType 值，不是排除判据。
        // 2. `predicate_names`——谓词名字集，**谓词排除判据的单一事实源**：
        //    即注入的类型级命名空间（`probe::TypeLevelNamespace`，内置谓词
        //    名 ∪ 全部可见单元的谓词声明名）。与 A 面（`collect_signatures`
        //    与 `collect_function_signature` 两个 `used_as_const_in_annotation`
        //    调用点）同一判定（`is_predicate_application` 现即 namespace
        //    查询），by construction 同源。消费者：inference/statements.rs
        //    const 用途精筛的 `is_predicate`——谓词应用的实参位是编译期
        //    表达式（值）不是类型引用，不得计入 const 泛型用途（RFC-027a）。
        //    3.20.9 前这里是「内置谓词 / `predicate_defs` / `env.vars` 三源
        //    并集逐名过滤」的检查期计算——Registry 阶段三臂不完整导致 #522
        //    假拒绝，已整体退役。
        let proof_fn_bases: HashMap<String, MonoType> = self
            .env
            .vars
            .iter()
            .filter_map(|(name, poly)| {
                if let MonoType::Fn {
                    params,
                    return_type,
                } = &poly.body
                {
                    if matches!(return_type.as_ref(), MonoType::MetaType { .. }) {
                        return params.first().map(|base| (name.clone(), base.clone()));
                    }
                }
                None
            })
            .collect();
        let predicate_names: HashSet<String> = self.type_level_namespace.predicates.clone();
        // SPEC §7.1：「被引用按命名空间解析」——类型命名空间与谓词集同一注入点，
        // 供唯一分类器回答「名字是类型还是编译期值参数」。注入面是 `env.types`
        // （本单元可见的**已声明类型**：用户声明类型 + use 导入的类型导出）；内置标量名
        // （`Int`/`Bool`/…）不经此表解析（`MonoType::from_builtin_name` 承担），
        // 故不在注入面内——**本表不含内置名**是事实，不是遗漏（SPEC §7.1 第 2 条的
        // 字面口径；放宽的代价与未裁决点见 `const_param::used_as_const_in_annotation`）。
        // 同一集合就是 checker 三面 `is_declared_type_name` 的回答——四处同源。
        let type_names: HashSet<String> = self.env.declared_type_names.clone();
        let body_checker = self.build_statement_checker(StatementCheckerBuildCtx {
            collect_all,
            vendor_root: self.vendor_root.clone(),
            generic_type_defs: self.env.generic_type_defs.clone(),
            method_bindings: self.env.method_bindings.clone(),
            method_overloads: self.env.method_overloads.clone(),
            interface_impl_registry: self.env.interface_impl_registry.clone(),
            sum_types: self.env.sum_types.clone(),
            // 类型定义表与 `env.types` **同型**（6.9.3d）：判等判定点的 δ 展开
            // 表直接复用这张注入表，不再剥成 `MonoType` 体——那样判等还得
            // 另造一张同内容表。
            type_defs: self.env.types.clone(),
            type_identity_index: self.env.type_identity_index().clone(),
            proof_fn_bases,
            predicate_names,
            type_names,
            const_functions: self.env.const_functions.clone(),
            import_watch: self.import_watch.clone(),
        });
        self.body_checker = Some(body_checker);

        // 将环境中的变量同步到 body_checker。
        //
        // 标注为「导入」：`env.vars` 里既有本文件的声明，也有
        // `add_native_function_types` 注入的 std native 短名（如 `ok`/`err`）。
        // 后者不是本文件的绑定——若不区分，用户写 `ok = ...` 会被 spec §4.3
        // 判定看成「重赋值不可变变量」→ 误报 E2010。
        // #414：use 登记的本地名（imported_names）同样按导入注入——pass3 的
        // 导入冲突判定（E5006/E5008）靠 `imported` 旗标区分「本文件绑定」与
        // 「本 use 语句的 pass2 预登记」，否则首条 use 就会撞上自己的同步产物。
        let use_local_names: Vec<String> =
            self.imported_names.iter().map(|(n, _)| n.clone()).collect();
        for (name, poly) in self.env.vars.clone() {
            // #577：native 短名的全集 = native_signatures 短名键 ∪ 歧义短名表——
            // 后者是本循环「注册过短名但被 #577 跳过三表」的那部分（std.list.next
            // 等）。判定必须并上它：std 单元体内对同名顶层函数绑定的赋值目标
            // （list.yx reduce 的 `next = f(acc, ..)`）依赖 imported 旗标豁免
            // E2010（见上注释）——只查 native_signatures 会因跳过注册而把这类
            // 条目误标成本文件绑定，改判重赋值报 E2010（std 嵌入单元全红）。
            let is_native = self.env.native_signatures.contains_key(&name)
                || self.env.ambiguous_std_short_names.contains_key(&name);
            if is_native || use_local_names.iter().any(|n| n == &name) {
                self.body_checker_mut().add_imported_var(name, poly);
            } else {
                self.body_checker_mut().add_var(
                    name,
                    poly,
                    false,
                    crate::util::span::Span::default(),
                );
            }
        }

        // T3：把 pass2 收集的顶层值绑定占位也注入 body_checker，
        // 使函数体内对后置绑定的引用（前向引用）能解析到名字。
        // pass3 执行到该语句时会重新推断并覆盖占位类型。
        for (name, poly) in self.early_value_bindings.clone() {
            self.body_checker_mut().add_forward_declared_var(name, poly);
        }
    }
    /// #397：导出面收割——对无标注的顶层值绑定跑与 pass3 相同的语句检查，
    /// 使推断出的具体类型落进 `env.vars`。此前这类绑定既不在签名表（函数
    /// 专属）也无标注可读，`extract_module_info` 的导出面直接丢弃它们，
    /// 导入方只能得到误导性报错。
    ///
    /// 收割前先在 body_checker 作用域里加工 `use`（块级 use 同一入口），
    /// 使初始化式引用其他模块名字的绑定（`use other;` 后 `v = other.greet()`）
    /// 也能推断。收割期间的诊断一律丢弃：这里只取类型，错误报告属于模块
    /// 自身的完整检查。
    pub fn harvest_untyped_value_bindings(
        &mut self,
        module: &crate::ast::Module,
    ) {
        use crate::ast::{Expr, StmtKind};
        // T3 占位先行：前向引用（`b = a + 1` 中 a 在后）名字可见，
        // 且 init_body_checker 的占位同步依赖这一步
        for stmt in &module.items {
            self.collect_value_binding_signature(stmt);
        }
        self.init_body_checker(false);

        // use 加工先行：块级 use 同一入口，模块别名进 body_checker 作用域
        for stmt in &module.items {
            if let StmtKind::Use {
                path,
                path_span,
                path_parts,
                items,
                alias,
                item_aliases,
                ..
            } = &stmt.kind
            {
                let _ = self.body_checker_mut().process_use_stmt(
                    path,
                    *path_span,
                    path_parts,
                    items,
                    alias,
                    item_aliases,
                );
            }
        }

        // 收割目标：裸名、无标注、非函数、签名表里没有的顶层绑定
        let targets: Vec<&crate::ast::Stmt> = module
            .items
            .iter()
            .filter(|stmt| match &stmt.kind {
                StmtKind::Assign {
                    target,
                    type_annotation,
                    value,
                    ..
                } => {
                    let Expr::Var(name, _) = target.as_ref() else {
                        return false;
                    };
                    if type_annotation.is_some() || self.env.vars.contains_key(name) {
                        return false;
                    }
                    let is_fn = value.as_ref().is_some_and(|v| {
                        matches!(v.as_ref(), Expr::Lambda { .. })
                            || Expr::block_binding_is_function(
                                type_annotation.as_ref(),
                                Some(v.as_ref()),
                            )
                    });
                    !is_fn
                }
                _ => false,
            })
            .collect();

        for stmt in targets {
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            // 诊断丢弃：收割只取类型；错误由模块自身编译时的完整检查报告
            let _ = self.body_checker_mut().check_stmt(stmt);
            if let StmtKind::Assign { target, .. } = &stmt.kind {
                let Expr::Var(name, _) = target.as_ref() else {
                    continue;
                };
                // 推断类型落在 body_checker 的 global 链（#295：模块级绑定）
                if let Some(poly) = self.body_checker_global_type(name) {
                    self.env.vars.entry(name.clone()).or_insert(poly);
                }
            }
        }
    }
    /// body_checker global 链上某绑定的类型（收割读回用）。
    fn body_checker_global_type(
        &self,
        name: &str,
    ) -> Option<PolyType> {
        self.body_checker
            .as_ref()
            .and_then(|bc| bc.scope_globals().get(name))
            .map(|info| info.poly.clone())
    }
    /// 检查整个模块的内部实现
    fn check_module_impl(
        &mut self,
        module: &Module,
        collect_all: bool,
    ) -> TypeCheckResult {
        // 导入面先成形：三遍里的方法键与类型身份
        // 都按它解析。
        self.env.install_import_face(module);

        // 第零遍：登记编译期谓词定义（#377-3）。
        // 必须先于 pass1/pass2（签名与类型定义的精化标注要能解析到谓词体），
        // 且独立成遍，使谓词的定义与使用不受声明序约束。
        self.collect_predicate_defs(module);

        // 第一遍：收集所有类型定义
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            if let crate::ast::StmtKind::TypeDefinition {
                name,
                type_annotation,
                definition,
                ..
            } = &stmt.kind
            {
                self.add_type_definition(name, definition, type_annotation.as_ref(), stmt.span);
            }
            // RFC-010：`unsafe {}` 内的类型定义提升到本作用域（块外可用）
            let mut hoisted = Vec::new();
            self.collect_unsafe_type_defs(stmt, &mut hoisted);
            for (name, definition, annotation, span) in hoisted {
                self.add_type_definition(&name, &definition, annotation.as_ref(), span);
            }
        }

        // B.3 §五声明面：证据字段路径必须是「谓词唯一形参名 + 该记录类型的 evidence 字段」。
        // 唯一校验点（判定面只判模型/槽；应用面判基名一致性）。
        self.validate_predicate_witness_paths(module.span);

        // 第二遍：收集所有函数签名（使其可被前向引用）
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.collect_function_signature(stmt);
        }

        // 第二遍（补）：收集顶层值绑定的类型（T3 前向引用）。
        // 必须在函数签名之后（避免把函数当值绑定），且在函数体检查之前
        // （使函数体内的引用能解析到后置绑定）。
        for stmt in &module.items {
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.collect_value_binding_signature(stmt);
        }

        // RFC-004: 函数签名就位后登记类型体绑定
        self.flush_pending_body_bindings();

        // RFC-011a 阶段2: 接口实例化完整性检查（Self 替换 + 签名匹配 + 实现证明）
        self.finalize_interface_instantiations();

        // B-01：接口实现登记完整后，校验本模块泛型应用的类型参数约束（E4001）。
        // 放在 finalize 之后：用户类型的接口实现条目此时才齐（提前判会误杀
        // `Pair(Vec3)` 这类合法实例化）。
        self.finalize_type_param_bounds(module.span);

        // 收集所有导出项

        // #371/#372：注解里的类型名校验。
        //
        // 放在此处（而非签名收集时）是因为 `use` 导入的类型、接口、泛型构造器、
        // std 导出都在前面各步才陆续进 env——提前校验会把 `Vec`/`Iterator`/
        // `Error` 这类合法名误判为未知（实测踩过）。
        //
        // 递归进函数体（B6）：此前只扫 module.items，函数体内同样的错拼
        // （`main = { g: (a: BogusType) -> Int = ... }`）完全逃逸校验。
        for stmt in &module.items {
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            self.check_annotation_type_names(stmt);
        }

        // RFC-024: spawn 位置检查
        for err in spawn::placement::check_spawn_placement(module) {
            self.add_error(err);
        }

        // 初始化函数体检查器（构建 + 三张表同步，与导出面收割共用）
        self.init_body_checker(collect_all);

        // 第三遍：检查所有语句（包括函数体）
        for stmt in &module.items {
            // #324：模块级阶段挂当前语句 span，诊断自动获得位置
            let _module_span_guard = crate::util::diagnostic::push_current_span(stmt.span);
            if let Err(e) = self.body_checker_mut().check_stmt(stmt) {
                self.add_error(*e);
            }
        }
        self.validate_recorded_task_safe_calls();
        self.validate_recorded_task_boundary_captures();

        // Phase 2.5: 检查精化类型绑定
        // L0（免 Z3 快速检查）跳过精化证明；L1/L2 按需对带精化标注的绑定执行证明。
        let mut proof_calls = Vec::new();
        if self.verify_level != crate::frontend::config::VerifyLevel::L0 {
            let refined_diags = self.collect_refined_binding_checks(module, &mut proof_calls);
            self.env.errors.extend_errors(refined_diags);
        }

        // 收集 body_checker 中累积的错误（收集模式下产生的）
        if let Some(ref mut bc) = self.body_checker {
            for err in bc.drain_collected_errors() {
                self.env.errors.add_error(err);
            }
        }

        // RFC-027 §7 分层终止检查（在类型检查之后、约束求解之前运行）：
        // - L0：免 Z3 快速检查，跳过终止检查；
        // - L1（默认）：仅检查显式 `Terminates(m)` 测度义务；无显式测度时完全不获取
        //   共享 Z3 单例（普通程序零 Z3 开销，且精化变量不隐式触发未标注循环的 E4021）；
        // - L2：完整验证模式，同时对带精化变量的 `while` 循环与显式 `Terminates(m)`
        //   执行终止证明；两者均空时同样跳过 Z3 单例获取。
        let (term_results, unjudged_termination_obligations) = match self.verify_level {
            crate::frontend::config::VerifyLevel::L0 => (Vec::new(), 0),
            crate::frontend::config::VerifyLevel::L1 | crate::frontend::config::VerifyLevel::L2 => {
                let refined_vars = if self.verify_level == crate::frontend::config::VerifyLevel::L2
                {
                    self.collect_refined_var_names(module)
                } else {
                    std::collections::HashSet::new()
                };
                let measures = self.collect_termination_measures(module);
                if refined_vars.is_empty() && measures.is_empty() {
                    (Vec::new(), 0)
                } else {
                    let param_assumptions = self.collect_param_refinements();
                    let builtin_len_plan_ids: std::collections::HashSet<
                        crate::util::plan_id::PlanId,
                    > = self
                        .body_checker
                        .as_ref()
                        .map(|bc| bc.builtin_len_calls.keys().copied().collect())
                        .unwrap_or_default();
                    let call_ownership = self
                        .body_checker
                        .as_ref()
                        .map(|bc| bc.call_ownership.clone())
                        .unwrap_or_default();
                    let mut std_len_namespaces: std::collections::HashSet<String> =
                        ["std.list", "std.string", "std.dict"]
                            .into_iter()
                            .map(str::to_string)
                            .collect();
                    for (prefix, target) in &self.module_namespaces {
                        if matches!(target.as_str(), "std.list" | "std.string" | "std.dict") {
                            std_len_namespaces.insert(prefix.clone());
                        }
                    }
                    for alias in ["list", "string", "dict"] {
                        let expected_mod = format!("std.{alias}");
                        if self.env.import_face.namespace_module(alias)
                            == Some(expected_mod.as_str())
                        {
                            std_len_namespaces.insert(alias.to_string());
                        }
                    }
                    crate::frontend::core::sema::proof::smt::backend::with_shared_solver(
                        crate::frontend::core::sema::proof::smt::backend::SolverConsumer::Termination,
                        |solver| {
                            let mut term_checker =
                                crate::frontend::core::sema::layers::termination::TerminationChecker::new()
                                    .set_refined_vars(refined_vars)
                                    .set_measures(measures)
                                    .set_param_assumptions(param_assumptions)
                                    .set_builtin_len_plan_ids(builtin_len_plan_ids)
                                    .set_std_len_namespaces(std_len_namespaces)
                                    .set_call_ownership(call_ownership)
                                    .with_solver(solver);
                            let results = term_checker.check_module(module, self.env());
                            let unjudged = crate::frontend::core::sema::layers::termination::count_unjudged_obligations(
                                term_checker.measure_verdicts(),
                                term_checker.well_founded_verdicts(),
                            );
                            (results, unjudged)
                        },
                    )
                }
            }
        };
        for result in term_results {
            match result.into_result() {
                Ok(()) => {} // 证明通过，无需诊断
                Err(diag) => self.add_error(diag),
            }
        }

        // RFC-027: 所有权检查 — 在终止检查之后、约束求解之前运行
        // 分析借用令牌冲突、Move/Drop/Clone/Mut 语义（RFC-009a §系统谓词清单）
        // #256：类型账本从推断层移交，供 Move/Dup 分类
        // #265：经证明管线入口 check_ownership，分支守卫注入假设栈
        // L0 模式下关闭回边 SMT 逻辑切断（保守不调 Z3，零 Z3 开销）
        let (release_plan, escaped_refs, ownership_degradation) = {
            //  (d)：输入取自 body_checker（#256 账本 +
            // #335 G3 调用点所有权表）。缺失即降级为空输入并留诊断（第三项），
            // 在下方 warnings 汇聚点发射——静默降级曾是「静默不动作」通道。
            let (ledger, call_ownership, degradation) = self.ownership_inputs(module.span);
            // 顶层值绑定的事实存放在 StatementChecker 的 global 链，作为
            // 所有权分类的显式输入，与函数级类型账本一起移交。
            let global_var_types = self
                .body_checker
                .as_ref()
                .map(|body_checker| {
                    body_checker
                        .scope_globals()
                        .iter()
                        .map(|(name, info)| (name.clone(), info.poly.clone()))
                        .collect::<HashMap<_, _>>()
                })
                .unwrap_or_default();
            let mut proof_ctx =
                crate::frontend::core::sema::proof::context::ProofContext::new(&self.env);
            let allow_smt = self.verify_level != crate::frontend::config::VerifyLevel::L0;
            let (ownership_results, plan, escaped_refs) =
                crate::frontend::core::sema::layers::ownership::check_ownership_with_smt(
                    &mut proof_ctx,
                    module,
                    &self.env,
                    &ledger,
                    &global_var_types,
                    &call_ownership,
                    allow_smt,
                );
            for result in ownership_results {
                match result {
                    Ok(()) => {}
                    Err(ProofFailure::Disproved(model)) => {
                        // SpawnCycleViolation 的检测发生在全模块 ref 图上，模型无
                        // 语句级 span——挂模块 span 兜底，避免 spanless 构造在
                        // build() 走 debug panic / release 降级 E8001（显式 .at() 仍优先）
                        let _model_guard = crate::util::diagnostic::push_current_span(module.span);
                        self.add_error(model.into_diagnostic());
                    }
                    // 01-architecture §义务账本：所有权层
                    // Unproven 不得被空臂吞掉——记账（proof_calls 上抛，与
                    // 5179/5318/5448 三处精化分支同一契约）+ 诊断（into_result
                    // 既定转换路径，不新造第二个 Unproven→Diagnostic 实现）。
                    result @ Err(ProofFailure::Unproven { .. }) => {
                        if let Err(ProofFailure::Unproven {
                            proof_calls: calls, ..
                        }) = &result
                        {
                            proof_calls.extend(calls.iter().cloned());
                        }
                        // 同 Disproved 臂：spanless 构造前挂模块 span 兜底（#324）
                        let _model_guard = crate::util::diagnostic::push_current_span(module.span);
                        if let Err(diag) = result.into_result() {
                            self.add_error(diag);
                        }
                    }
                }
            }
            (plan, escaped_refs, degradation)
        };

        // 求解所有约束
        let solve_result = self.env.solver().solve();
        if let Err(constraint_errors) = solve_result {
            for e in constraint_errors {
                let mut diag = e.error;
                diag.span = Some(e.span);
                self.add_error(diag);
            }
        }

        // 语义收集：遍历 AST 构建 SemanticDB
        // 即便类型检查存在错误（如语法或类型错误），我们也要尽可能收集当前的语义 token，保证代码染色等功能
        self.collect_semantic_tokens(module);

        // 语义事件排空（#433/LSP 语义索引）：绑定期采集的定义/引用/导入事件落 SemanticDB。
        // 定义与引用经 VarInfo.definition_span 同源衔接（resolves_to → DefId），
        // dummy 定义（导入名/占位）不入列，对应引用的 resolves_to 落空 DefId，
        // 跳转按 precise-only 返回 None。同 (名字, span) 去重——同一绑定
        // 经多条路径重复登记时保第一条。
        if let Some(bc) = self.body_checker.as_mut() {
            let file_path = self.env.module_name.clone();
            let mut seen_defs: HashSet<(String, crate::util::span::Span)> = HashSet::new();
            for ev in bc.take_binding_events() {
                if seen_defs.insert((ev.name.clone(), ev.span)) {
                    let def = semantic_db::DefinitionInfo {
                        def_id: semantic_db::DefId {
                            file_path: file_path.clone(),
                            span: ev.span,
                        },
                        name: ev.name,
                        kind: ev.kind,
                        span: ev.span,
                        file_path: file_path.clone(),
                        type_info: ev.type_info,
                        signature: None,
                    };
                    self.semantic_db.add_definition(&file_path, def);
                }
            }
            let (refs, imports) = (bc.take_reference_events(), bc.take_import_events());
            // 4.6.1：跨文件导入项的 resolves_to 重定向——引用命中的绑定
            // 是 use 行导入名（定义事件落 use 行），其真实定义在定义文件里
            // 时（import_def_locations 登记表），DefId 指向真实定义位置，
            // 跨文件跳转因此命中定义而非 use 行；std/native 导入无登记，
            // 维持落 use 行的现状。
            let import_def_locations = bc.take_import_def_locations();
            for r in refs {
                let resolves_to = match import_def_locations.get(&r.resolves_to_span) {
                    Some((def_file, def_span)) => semantic_db::DefId {
                        file_path: def_file.clone(),
                        span: *def_span,
                    },
                    None => semantic_db::DefId {
                        file_path: file_path.clone(),
                        span: r.resolves_to_span,
                    },
                };
                let r#ref = semantic_db::ReferenceInfo {
                    name: r.name,
                    span: r.span,
                    file_path: file_path.clone(),
                    resolves_to,
                };
                self.semantic_db.add_reference(&file_path, r#ref);
            }
            for imp in imports {
                self.semantic_db.add_import(
                    &file_path,
                    semantic_db::ImportInfo {
                        module_path: imp.module_path,
                        imported_names: imp.imported_names,
                        span: imp.span,
                    },
                );
            }
        }

        // 收集错误（无论有无错误都收进 result.diagnostics）。
        //
        // 4.2.7 去重：同一诊断事实（同码同 span 同消息）可经多条通道重复
        // 汇入——收集点的 collected_errors/Err 双通道（pass-3 与 drain 各
        // 收一份，嵌套作用域还会经外层收集点再收）、注解校验的签名形参与
        // 整体注解双访（E1003/E1103）、所有权层同点双发（E2014/E2018）。
        // 诊断是位置事实，重复报告不携带信息——模块结果边界统一去重，
        // 保首次出现、顺序不变（4.2.5 基线实证 64 个语料条目带重复副本）。
        let mut seen: HashSet<(String, Option<crate::util::span::Span>, String)> = HashSet::new();
        let mut diagnostics = Vec::new();
        for d in self.errors() {
            if seen.insert((d.code.clone(), d.span, d.message.clone())) {
                diagnostics.push(d.clone());
            }
        }

        // 构建类型检查结果
        // 合并 StatementChecker 中的局部变量类型到 bindings
        let mut bindings = self.env.vars.clone();
        let mut local_var_types = HashMap::new();

        // 从 body_checker.vars 获取局部变量类型，并合并三链模型的 globals（#295 重构：
        // 模块级绑定（如 `result = id(42)`）在 ScopeManager.globals，不在 vars() 中）
        if let Some(ref bc) = self.body_checker {
            for (name, poly) in bc.vars() {
                // 只添加 env.vars 中不存在的局部变量类型
                if !bindings.contains_key(&name) {
                    bindings.insert(name.clone(), poly.clone());
                }
                // 收集局部变量的 MonoType（用于 IR 生成器错误消息）
                local_var_types.insert(name, poly.body);
            }
            // 补入**已退出作用域**的块内声明（#D1）。
            //
            // `vars()` 遍历的是当前存活的 `local_scopes`，而 `exit_block`
            // 会 pop 掉块层——`while`/`if` 等体内声明的变量因此不在 `vars()` 中。
            // 但 IR 生成发生在类型检查**之后**，`for` 的迭代器派发需要这些变量的
            // 静态类型（`generate_for_loop_ir` 取不到类型即报 E3004 `<unknown>`）。
            //
            // `type_ledger` 正是为此存在的机制：注释标明「作用域 pop 后条目保留，
            // 供下游按位置查询」（scope.rs）。此处据它补齐类型表，
            // 使块内声明对 IR 生成可见。
            //
            // 按语句位置排序后覆盖写入：同名变量取**最后**一条（即最内层/最强制的
            // 那次声明），与词法遮蔽的直觉一致。
            //
            // #601：**函数值类型的身份冲突**名字不导出——它们在别的函数 / 块里是
            // 不同绑定、签名也不同，名字投影给不出唯一答案；lower 侧按各自的函数
            // 形参槽 / 表达式事实取类型（不拿一个函数的签名顶另一个函数的同名参数）。
            // 其余同名冲突仍按旧口径（最后写入者），不改变既有合法程序的类型事实。
            let ambiguous = bc.ambiguous_local_names();
            let mut ledger_entries: Vec<_> = bc.var_type_ledger().iter().collect();
            ledger_entries.sort_by_key(|((stmt_key, _), _)| *stmt_key);
            for ((_stmt_key, name), poly) in ledger_entries {
                if ambiguous.contains(name) {
                    continue;
                }
                local_var_types
                    .entry(name.clone())
                    .or_insert_with(|| poly.body.clone());
            }
            for (name, info) in bc.scope_globals() {
                if !bindings.contains_key(name) {
                    bindings.insert(name.clone(), info.poly.clone());
                }
            }
        }

        // 同时从 env.vars 收集非全局绑定（函数）的局部变量
        for (name, poly) in &self.env.vars {
            // 排除函数（函数名首字母小写或者是已知的函数）
            let is_function =
                matches!(poly.body, crate::frontend::core::types::MonoType::Fn { .. });
            if !is_function && !local_var_types.contains_key(name) {
                local_var_types.insert(name.clone(), poly.body.clone());
            }
        }

        // 注意：由于 body_checker.solver 是克隆的，无法通过 solver.resolve() 来解析类型变量。
        // 幸运的是，assign_var 方法已经将更新后的类型写回到了 scope 中，
        // 所以这里直接使用 scope 中的类型即可，不需要额外 resolve。
        // （注：如果后续需要支持更复杂的泛型推导，可能需要重新设计 solver 的共享机制）

        // 从 body_checker 收集实例化请求
        let instantiation_requests = if let Some(ref bc) = self.body_checker {
            bc.instantiation_requests.clone()
        } else {
            Vec::new()
        };

        // RFC-011a §6: 从 body_checker 收集存在类型强制点（ir_gen 包装注入用）
        let try_expr_impls = if let Some(ref bc) = self.body_checker {
            bc.try_expr_impls.clone()
        } else {
            Vec::new()
        };
        let operator_dispatches = if let Some(ref bc) = self.body_checker {
            bc.operator_dispatches.clone()
        } else {
            Vec::new()
        };
        let existential_coercions = if let Some(ref bc) = self.body_checker {
            bc.existential_coercions.clone()
        } else {
            Vec::new()
        };
        // #389：match scrutinee 推断类型（ir_gen 按 span 回查）
        let match_scrutinee_types = if let Some(ref bc) = self.body_checker {
            bc.match_scrutinee_types.clone()
        } else {
            HashMap::new()
        };
        // 调用点结果类型（PlanId 键控：调用点 `PlanId` 键控；ir_gen 按同一身份回查）。
        // 收敛在导出点做一次：记录点存原样推断结果（`dict.new()` 一类要等使用点才收敛）。
        let expr_result_types = match self.body_checker.as_ref() {
            Some(bc) => bc.finalize_expr_result_types(),
            None => HashMap::new(),
        };
        let builtin_len_calls = self
            .body_checker
            .as_ref()
            .map(|bc| bc.builtin_len_calls.clone())
            .unwrap_or_default();

        // #321 W1003：未使用导入警告（Warning 级，不阻断编译，经 warnings 通道流出）
        let import_warnings = self.collect_unused_import_warnings(module);

        // 求解器缺失时终止性测度义务判 Unjudged——「未判」≠「成立」，
        // 义务存在而判不了必须让用户知情（Warning 级，不阻断——同 W1003 契约）
        let mut warnings = import_warnings;
        //  (d)：所有权层输入降级（无 body_checker）留痕——
        // 生产路径不可达（`init_body_checker` 先行），一旦发射即阶段契约被破坏。
        warnings.extend(ownership_degradation);
        if unjudged_termination_obligations > 0 {
            warnings.push(
                ErrorCodeDefinition::termination_obligations_unjudged(
                    unjudged_termination_obligations,
                )
                .build(),
            );
        }

        // 编译期不可求值的 const 泛型约束——事实链
        //（environment → ExpressionInferrer → StatementChecker）在此汇聚，
        // 发射 W1063（Warning 级，不阻断——与 W1003 同一契约）
        if let Some(ref bc) = self.body_checker {
            for (span, constraint) in &bc.unevaluable_const_constraints {
                warnings.push(
                    ErrorCodeDefinition::const_generic_unevaluable(constraint)
                        .at(*span)
                        .build(),
                );
            }
        }

        TypeCheckResult {
            module_name: self.env.module_name.clone(),
            diagnostics,
            bindings,
            local_var_types,
            semantic_db: std::mem::take(&mut self.semantic_db),
            trait_table: self.env.trait_table.clone(),
            proof_calls, // Phase 2.5 预留：证明调用收集
            release_plan,
            escaped_refs,
            instantiation_requests,
            existential_coercions,
            try_expr_impls,
            match_scrutinee_types,
            expr_result_types,
            builtin_len_calls,
            overload_resolutions:
                crate::frontend::core::sema::types::OverloadResolutions::from_entries(
                    self.body_checker
                        .as_ref()
                        .map(|bc| bc.overload_resolutions.clone())
                        .unwrap_or_default(),
                ),
            operator_dispatches,
            implementation_proofs: self.env.implementation_proofs.clone(),
            interface_impl_registry: self.env.interface_impl_registry.clone(),
            sum_types: self.env.sum_types.clone(),
            // 和类型参数名表：与 sum_types 同键（类型身份）。模板表已是身份键控，
            // 因此直接按身份过滤，不再经本地键往返。
            sum_type_param_names: self
                .env
                .generic_type_defs
                .iter()
                .filter(|(identity, _)| self.env.sum_types.contains_key(*identity))
                .map(|(identity, def)| (identity.clone(), def.type_param_names.clone()))
                .collect(),
            type_identity_by_local_key: self.env.type_identity_by_local_key().clone(),
            type_identity_index: self.env.type_identity_index().clone(),
            module_namespaces: std::mem::take(&mut self.module_namespaces),
            method_def_ir_names: std::mem::take(&mut self.method_def_ir_names),
            record_models: self.env.record_models.clone(),
            warnings,
        }
    }
    /// 取所有权层输入：类型账本（#256）+ 调用点所有权解析表（#335 G3）。
    ///
    /// `body_checker` 缺失 ⇒ 空输入——所有权分析退化为「什么都不冲突」
    /// （**静默不动作**，语义修正分流 C 类 / 02 §S5 (d)）。返回值第三项即该降级的
    /// 留痕诊断，调用方经 warnings 通道发射（不阻断编译）。
    ///
    /// 抽成方法而非就地 `unwrap_or_default()`：生产路径上 `init_body_checker`
    /// 先于所有权阶段执行、输入恒存在，降级分支**不可达**——只有把判据抽出来
    /// 才能用钉测试钉住它（见 `tests/checker.rs`）。
    pub(in crate::frontend::core::sema) fn ownership_inputs(
        &self,
        span: crate::util::span::Span,
    ) -> (
        HashMap<(usize, String), PolyType>,
        crate::frontend::core::sema::inference::call_ownership::CallOwnershipTable,
        Option<Diagnostic>,
    ) {
        match self.body_checker.as_ref() {
            Some(body_checker) => (
                body_checker.var_type_ledger().clone(),
                body_checker.call_ownership.clone(),
                None,
            ),
            // 降级必须留痕——空账本照跑（保守方向不变），
            // 但诊断随 warnings 通道上抛（02 §S5 (d) 的「无警告」缺口）
            None => (
                HashMap::new(),
                Default::default(),
                Some(
                    ErrorCodeDefinition::ownership_analysis_degraded()
                        .at(span)
                        .build(),
                ),
            ),
        }
    }
    /// 取 body_checker 的可变引用。
    ///
    /// **契约（#598）**：调用前必须已经 [`Self::init_body_checker`]。此前这里有一个
    /// 「懒构造」第二入口：只注入 8 张共同表、差集 13 表传 None——同一份检查器有两条
    /// 构造路径、两张必须同步的清单（收敛后差集已显式化为 13 个 Option 参数，
    /// 但懒构造点仍逐字传 None）。生产不可达（唯一幸存入口是 `pub check_stmt` 直调），
    /// 却要永久维护第二份清单，且两条路径对同一源码给不同诊断（类型/方法/运算条目表
    /// 在懒路径缺失）。已删除：安装点唯一（`init_body_checker`），未初始化即内部缺陷。
    pub(super) fn body_checker_mut(&mut self) -> &mut inference::StatementChecker {
        self.body_checker
            .as_mut()
            .expect("body_checker 未初始化：check_stmt 须在 init_body_checker 之后调用（#598）")
    }
    /// 收集函数签名（第一遍扫描）
    /// 收集 `unsafe { ... }` 块内直接嵌套的类型定义（RFC-010：块内类型定义
    /// 交给上一作用域，使其在块外可用）。
    ///
    /// 递归处理嵌套的 unsafe 块；只取块体**直接**包含的 TypeDefinition
    /// （更深层的块由各自的父块负责）。返回 (name, definition, 签名注解, span)
    /// 以便调用方在 pass1 中统一注册。
    fn collect_unsafe_type_defs(
        &self,
        stmt: &crate::ast::Stmt,
        out: &mut Vec<(
            String,
            crate::ast::Type,
            Option<crate::ast::Type>,
            crate::util::span::Span,
        )>,
    ) {
        fn walk_expr(
            e: &crate::ast::Expr,
            out: &mut Vec<(
                String,
                crate::ast::Type,
                Option<crate::ast::Type>,
                crate::util::span::Span,
            )>,
        ) {
            use crate::ast::{Expr, StmtKind};
            match e {
                Expr::Unsafe { body, .. } => {
                    for s in &body.stmts {
                        if let StmtKind::TypeDefinition {
                            name,
                            type_annotation,
                            definition,
                            ..
                        } = &s.kind
                        {
                            out.push((
                                name.clone(),
                                definition.clone(),
                                type_annotation.clone(),
                                s.span,
                            ));
                        }
                        collect_unsafe_type_defs_pub(s, out);
                    }
                }
                Expr::If {
                    then_branch,
                    else_if_branches,
                    else_branch,
                    ..
                } => {
                    for s in &then_branch.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                    for (_, b) in else_if_branches {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                    if let Some(b) = else_branch {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                }
                Expr::Block(b) => {
                    for s in &b.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                }
                _ => {}
            }
        }
        fn collect_unsafe_type_defs_pub(
            stmt: &crate::ast::Stmt,
            out: &mut Vec<(
                String,
                crate::ast::Type,
                Option<crate::ast::Type>,
                crate::util::span::Span,
            )>,
        ) {
            use crate::ast::StmtKind;
            match &stmt.kind {
                StmtKind::Expr(e) => walk_expr(e, out),
                StmtKind::Assign { value: Some(v), .. } => walk_expr(v, out),
                StmtKind::If {
                    then_branch,
                    else_if_branches,
                    else_branch,
                    ..
                } => {
                    for s in &then_branch.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                    for (_, b) in else_if_branches {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                    if let Some(b) = else_branch {
                        for s in &b.stmts {
                            collect_unsafe_type_defs_pub(s, out);
                        }
                    }
                }
                StmtKind::For { body, .. } => {
                    for s in &body.stmts {
                        collect_unsafe_type_defs_pub(s, out);
                    }
                }
                _ => {}
            }
        }

        collect_unsafe_type_defs_pub(stmt, out);
    }
}
