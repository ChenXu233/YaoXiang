//! 语句检查器的导入族：use 三形态、W1003 使用追踪、
//! E1113 限定调用事实登记、模块导出提取。
//!
//! 与 `super`（`statements/mod.rs`）的分界：本文件只放**导入机制的实现**；
//! 注入与状态面的 `set_*` / `take_*` / `drain_*` 访问器留在 `mod.rs`，
//! 使 mod.rs 保持「结构定义 + 构造族 + 注入面」一类职责（7.0.4 范本）。

use crate::util::diagnostic::{Diagnostic, ErrorCodeDefinition};

use crate::frontend::core::types::{MonoType, PolyType};
use crate::frontend::module::{Export, ExportKind, ModuleInfo};
use std::collections::HashMap;

use super::use_item_locals;
use super::{SemanticImportEvent, StatementChecker};
use crate::frontend::core::types::identity::Nominal;
use crate::frontend::core::types::mono::{Shape, StructBody, StructType};
use std::sync::Arc;

impl StatementChecker {
    /// #321 W1003：变量成功解析时调用——命中监视集的名字记为对应导入已使用
    pub(super) fn note_import_use(
        &mut self,
        name: &str,
    ) {
        if let Some(report_as) = self.import_watch.get(name) {
            let report_as = report_as.clone();
            self.imported_used.insert(report_as);
        }
    }
    /// #321 W1003：登记函数体级导入本地名（同时进监视集，随后的引用即可标记使用）
    fn note_body_import(
        &mut self,
        name: &str,
        span: crate::util::span::Span,
    ) {
        self.body_imports.push((name.to_string(), span));
        self.import_watch.insert(name.to_string(), name.to_string());
    }
    /// #321 W1003：函数体级整体导入的成员监视（导出成员名 → 模块别名）
    fn note_body_import_members(
        &mut self,
        alias: &str,
        module: &ModuleInfo,
        span: crate::util::span::Span,
    ) {
        self.note_body_import(alias, span);
        for name in module.exports.keys() {
            self.import_watch.insert(name.clone(), alias.to_string());
        }
    }
    /// #414：导入名冲突判定（RFC-029 §导入冲突「同名绑定直接报错」）。
    ///
    /// 两类冲突分流：
    /// - 撞先前的**显式导入** → E5006（重复导入）：同名本地名导两次，无论同模块
    ///   还是跨模块（含一条 use 语句内重复别名 `as m, m`——逐别名判定自然命中）；
    /// - 撞**本文件的现有绑定**（顶层值/函数，非前向占位、非导入名）→ E5008
    ///   （导入名冲突）。prelude 短名与先前导入都是 `imported=true`，不触发。
    ///
    /// 判定通过后把 (本地名 → 来源) 记入 import_sources。
    fn ensure_import_name_free(
        &mut self,
        name: &str,
        source: &str,
        span: crate::util::span::Span,
    ) -> Result<(), Box<Diagnostic>> {
        if self.import_sources.contains_key(name) {
            return Err(Box::new(
                ErrorCodeDefinition::duplicate_import(name).at(span).build(),
            ));
        }
        let collides = self
            .scope
            .get_var_info(name)
            .is_some_and(|info| !info.forward_declared && !info.imported);
        if collides {
            return Err(Box::new(
                ErrorCodeDefinition::import_name_conflict(name, source)
                    .at(span)
                    .build(),
            ));
        }
        self.import_sources
            .insert(name.to_string(), source.to_string());
        Ok(())
    }
    fn export_type(
        &mut self,
        export: &Export,
    ) -> MonoType {
        match export.kind {
            ExportKind::SubModule => {
                if let Some(sub_module) = self.module_registry.get(&export.full_path).cloned() {
                    return self.module_as_struct_type(&sub_module, &export.name);
                }
                self.default_callable_type()
            }
            _ => {
                // 优先级：**限定名精确签名** → **导出自身携带的类型** → 短名兜底。
                //
                // 短名兜底必须排最后：它按裸名查 native 表，`list.len` 的导出名是
                // `len`，会命中 `std.string.len`（`&String -> Int`）——签名完全错位
                // （D5 切换时实测）。导出自带 `mono_type`（来自模块源码的类型检查）
                // 才是权威来源，短名兜底只服务既有无 mono_type 的旧路径。
                let chosen = self
                    .native_signatures
                    .get(&export.full_path)
                    .cloned()
                    .or_else(|| export.mono_type.clone())
                    .or_else(|| self.native_signatures.get(&export.name).cloned())
                    .unwrap_or_else(|| self.default_callable_type());
                let chosen = crate::frontend::module::qualify_export_type(
                    &self.module_registry,
                    export,
                    chosen,
                );
                self.freshen_imported_type_vars(chosen)
            }
        }
    }
    /// 登记被导入泛型函数的声明参数名与形参约束，键由调用形态决定：
    /// 直接项导入按实际本地绑定名（含重命名别名），模块命名空间只按限定
    /// full_path 登记，不把成员裸名写进当前文件符号表。
    fn register_imported_generic_facts(
        &mut self,
        key: &str,
        export: &Export,
    ) {
        if let Some(tp) = &export.type_params {
            if !tp.is_empty() {
                self.generic_fn_type_params
                    .entry(key.to_string())
                    .or_insert_with(|| tp.clone());
            }
        }
        if let Some(bounds) = &export.type_param_bounds {
            if !bounds.is_empty() {
                self.generic_fn_type_bounds
                    .entry(key.to_string())
                    .or_insert_with(|| bounds.clone());
            }
        }
    }
    /// 把导出类型里的 `TypeVar` 换成本模块求解器的新变量。
    ///
    /// 导出的 `mono_type` 在定义模块的类型检查里生成，其中的 `TypeVar` 下标属于
    /// 那个校验器；直接带进本模块，编号会与本模块求解器自己的变量互串（跨模块
    /// 变量捕获），调用点甚至会把它们解析成无关的具体类型。这里的实例化保证导入
    /// 签名里的类型变量只属于当前求解器。
    fn freshen_imported_type_vars(
        &mut self,
        ty: MonoType,
    ) -> MonoType {
        let mut indices = std::collections::HashSet::new();
        crate::frontend::core::sema::inference::expressions::ExpressionInferrer::collect_type_var_indices(
            &ty, &mut indices,
        );
        if indices.is_empty() {
            return ty;
        }
        let mut substitutions = HashMap::new();
        for index in indices {
            substitutions.insert(index, self.solver.new_var());
        }
        crate::frontend::core::types::substitute::Substituter::new()
            .substitute_with_map(&ty, &substitutions)
    }
    fn module_as_struct_type(
        &mut self,
        module: &ModuleInfo,
        name: &str,
    ) -> MonoType {
        let fields =
            crate::frontend::module::namespace_member_fields(module.exports.values(), |export| {
                self.register_imported_generic_facts(&export.full_path, export);
                self.export_type(export)
            });

        MonoType::Struct(StructType::new(
            Nominal::flat(AsRef::<str>::as_ref(&(name)))
                .expect("type name must be bare and non-empty"),
            Vec::new(),
            Arc::new(StructBody::new(Vec::new(), fields, HashMap::new(), vec![])),
            Shape::Synthetic,
        ))
    }
    /// 导入面 `PolyType` 的重建（#539/#558 判据单源）：q=0 binder 非空才包
    /// `new_with_const`，与本地声明面 `check_fn_stmt` 的登记形态逐字一致。
    /// 两个登记口（[`Self::import_binding`] 的裸键 / [`Self::register_qualified_call_facts`]
    /// 的限定键）共用本构造器，保证两面的条目同构——判定函数对两侧零感知。
    fn import_poly(
        export: &Export,
        ty: MonoType,
    ) -> PolyType {
        if export.const_binders.is_empty() {
            PolyType::mono(ty)
        } else {
            PolyType::new_with_const(Vec::new(), export.const_binders.clone(), ty)
        }
    }
    fn import_binding(
        &mut self,
        binding_name: &str,
        definition_span: crate::util::span::Span,
        export: &Export,
        module: &ModuleInfo,
    ) {
        let ty = self.export_type(export);
        self.register_imported_generic_facts(binding_name, export);
        // E1113（6.9.2-B / issue #539）：导入函数与本地面**同权**——q=0 事实
        // 随 Export 跨界携带（定义方 `PolyType::const_binders` 与签名收集期
        // 槽位表的已登记形态直读，判据单源，不从签名形态反推），在此按
        // `check_fn_stmt` 的本地登记形态重建同构 `PolyType`（binder 非空才包
        // `new_with_const`，与本地两臂逐字一致），并把调用点形参名写进
        // `declared_call_site_params`（函数条目同款：`const_params` 留空、
        // q=0 名以 binder 清单为登记口）。判定函数零改动——本地面消费的
        // 两个事实在导入面就位后，同一段判定自然成立。
        // 键按**首登记为准**（`or_insert`，与函数面 `collect_function_signature`
        // 同口径）；E5006/E5008 已拦同名冲突，不存在跨导入争键。
        let poly = Self::import_poly(export, ty);
        // 标记为导入：导入名不是本文件的绑定，不参与 spec §4.3 的
        // 「沿作用域链查找」（否则 `ok = ...` 撞 `std.result.ok` 会误报 E2010）。
        // definition_span = use 行该项的名源位置：定义事件与引用 resolves_to
        // 同源落到 use 行（#433 余项：导入项跳转）。
        self.scope
            .add_imported_var(binding_name.to_string(), poly, definition_span);
        if !export.call_site_params.is_empty() {
            self.declared_call_site_params
                .entry(binding_name.to_string())
                .or_insert(crate::frontend::core::sema::checker::CallSiteSlots {
                    names: export.call_site_params.clone(),
                    const_params: Vec::new(),
                });
        }
        // 4.6.1：被导入符号在**定义文件**里有真实位置时（用户/vendor 模块
        // 的函数与常量导出），登记 use 行 span → 真实定义的映射；排空引用
        // 事件时据此把 resolves_to 重定向出本文件（跨文件跳转命中定义）。
        // std/native 导出两个位置都缺（definition_file/definition_span 为
        // None），不登记——resolves_to 维持落 use 行的现状语义。
        if let (Some(file), Some(def_span)) = (&module.definition_file, export.definition_span) {
            self.import_def_locations
                .insert(definition_span, (file.display().to_string(), def_span));
        }
    }
    /// 导入导出面携带的返回泛型函数目标：绑定到本地/命名空间成员，并把
    /// 定义方声明的 bounds 按目标全路径登记到当前文件调用环境。
    fn bind_imported_return_target(
        &mut self,
        local_name: &str,
        module: &ModuleInfo,
        export_name: &str,
    ) {
        let Some(target) = module.return_function_targets.get(export_name) else {
            return;
        };
        self.scope
            .set_return_function_target(local_name, Some(target.target.clone()));
        if let Some(bounds) = &target.bounds {
            self.generic_fn_type_bounds
                .entry(target.target.clone())
                .or_insert_with(|| bounds.clone());
        }
    }
    fn register_module_return_targets(
        &mut self,
        alias: &str,
        module: &ModuleInfo,
    ) {
        let mut members = HashMap::new();
        for (name, target) in &module.return_function_targets {
            if !module.exports.contains_key(name) {
                continue;
            }
            members.insert(name.clone(), target.target.clone());
            if let Some(bounds) = &target.bounds {
                self.generic_fn_type_bounds
                    .entry(target.target.clone())
                    .or_insert_with(|| bounds.clone());
            }
        }
        if !members.is_empty() {
            self.scope.set_module_member_return_targets(alias, members);
        }
    }
    /// E1113（6.9.2-B / issue #558）：整体导入的**限定调用键**事实登记。
    ///
    /// 限定调用 `lib.f(y)(42)` 的被调名由判定入口的 `callee_generic_name`
    /// （`inference/expressions/call/instantiation.rs`）定为 `{module_key}.{f}`
    /// ——`module_key` 取 use 路径（与 merged-IR 同源，`DefPath::project`
    /// 唯一拼接），**与本地别名无关**（`use lib` 与 `use lib as l` 产生同一个
    /// 键 `lib.f`）。判定按这个键查值环境与槽位表，而 #539 的登记键是显式
    /// 项导入的裸名（`use lib.{f}` → `f`）——限定形态下值条目与槽位条目双双
    /// 缺项，判定在入口即 `NotTarget`，静默放行（应报未报，A 类）。
    ///
    /// 本帮助函数在**每个 module_namespaces 登记点**（`use path` / `use path
    /// as alias` / `use path.{sub}` 命名空间项，与该表的既有插入点一一对应）
    /// 把该模块携带 q=0 事实的函数导出按限定键**同构**登记，判定函数零改动
    /// （#539 先例延续）：
    /// - 值条目：`add_imported_var`，与 [`Self::import_binding`] 同一登记口；
    ///   键带点，任何裸名查询（引用解析 / E2010 / 冲突判定）都不可达，唯一
    ///   消费者是判定的限定名查询；
    /// - 槽位条目：`declared_call_site_params`，首登记为准（import_binding
    ///   同口径）；`const_params` 留空，q=0 名以 [`Export::call_site_params`]
    ///   为登记口。
    ///
    /// 登记范围 = `const_binders` 非空的导出：const_names 为空的被调在判定里
    /// 本就是 `NotTarget`（q=0 空表早退），登记它们不产生任何新判定。类型取
    /// 导出自身携带的 [`Export::mono_type`]（已登记形态直读）：q=0 事实只可能
    /// 来自 yx 源导出面（native 与测试桩恒为空表，见 `Export::const_binders`
    /// 文档），该面 `mono_type` 恒为 `Some`——不经 `export_type`，避免给
    /// `generic_fn_type_params` 引入本修复面之外的键。span 传 dummy：限定键
    /// 不是用户可见绑定（不产生定义事件；导入项名的事件仍由 import_binding
    /// 按名源 span 登记不变）。
    fn register_qualified_call_facts(
        &mut self,
        module_key: &str,
        module: &ModuleInfo,
    ) {
        for export in module.exports.values() {
            if export.const_binders.is_empty() {
                continue;
            }
            let qualified_key =
                crate::frontend::core::types::identity::DefPath::item(module_key, &export.name)
                    .project();
            let ty = export
                .mono_type
                .clone()
                .unwrap_or_else(|| self.default_callable_type());
            self.scope.add_imported_var(
                qualified_key.clone(),
                Self::import_poly(export, ty),
                crate::util::span::Span::dummy(),
            );
            if !export.call_site_params.is_empty() {
                self.declared_call_site_params
                    .entry(qualified_key)
                    .or_insert(crate::frontend::core::sema::checker::CallSiteSlots {
                        names: export.call_site_params.clone(),
                        const_params: Vec::new(),
                    });
            }
        }
    }
    pub(in crate::frontend::core::sema) fn process_use_stmt(
        &mut self,
        path: &str,
        path_span: crate::util::span::Span,
        path_parts: &[crate::ast::SpannedIdent],
        items: &Option<Vec<crate::ast::SpannedIdent>>,
        alias: &Option<Vec<crate::ast::SpannedIdent>>,
        item_aliases: &Option<Vec<Option<crate::ast::SpannedIdent>>>,
    ) -> Result<(), Box<Diagnostic>> {
        let Some(module) = self.module_registry.get(path).cloned() else {
            // E5001：模块未找到（此前静默 return，错误延后成"unknown variable"）。
            // RFC-014 §项目模式：vendor 核心包源下缺依赖包时，
            // help 提示 `yaoxiang install`（Node 语义：不静默自动安装）。
            let mut builder = ErrorCodeDefinition::module_not_found(path).at(path_span);
            if let Some(vendor_root) = &self.vendor_root {
                // use 首段 = 包名；该包在 vendor 中无目录 → 视为缺依赖
                let pkg = path.split('.').next().unwrap_or(path);
                if !vendor_root.join(format!("{pkg}-")).exists() {
                    // help 走 locales per-site 键（issue #469 处 1）：文案随
                    // error_lang() 渲染，{pkg} 插值，不在发射点硬编成品串
                    builder = builder
                        .param("pkg", pkg)
                        .with_help_key("E5001.vendor_missing.help");
                }
            }
            return Err(Box::new(builder.build()));
        };

        // 语义导入事件（#433/LSP 语义索引）：模块解析成功即登记。
        // `imported_names` 只收显式项（`use path.{a, b}`）；整体导入/别名导入
        // 为空表——导入项名的绑定经 import_binding 走定义事件漏斗，
        // definition_span = use 行该项名源位置，引用侧 resolves_to 同源指回。
        self.semantic_imports.push(SemanticImportEvent {
            module_path: path.to_string(),
            imported_names: items
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|i| i.name)
                .collect(),
            span: path_span,
        });

        match (items.as_ref(), alias.as_ref()) {
            // use path
            (None, None) => {
                let module_alias = path.split('.').next_back().unwrap_or(path);
                // 绑定名源位置 = 路径末段 token（本地名就是它，如 `use std.io` 的 io）
                let binding_span = path_parts.last().map(|p| p.span).unwrap_or_default();
                // #414：同名绑定直接报错（RFC-029 §导入冲突）
                self.ensure_import_name_free(module_alias, path, path_span)?;
                // 模块限定键登记（限定调用的实例化请求用，见字段注释）：
                // use 路径即该模块的 module_key（orchestrator::discover_with_used 以
                // use 路径作 DiscoveredFile.module_key，ir_gen 的限定名前缀同源）
                self.module_namespaces
                    .insert(module_alias.to_string(), path.to_string());
                // E1113（#558）：限定调用的值/槽位事实按限定键同构登记（判定
                // 按 `{module_key}.{f}` 查表——键与别名无关，见帮助函数文档）
                self.register_qualified_call_facts(path, &module);
                // #321 W1003：登记导入本地名与导出成员监视
                self.note_body_import_members(module_alias, &module, path_span);
                let module_ty = self.module_as_struct_type(&module, module_alias);
                self.scope.add_var(
                    module_alias.to_string(),
                    PolyType::mono(module_ty),
                    false,
                    binding_span,
                );
                self.register_module_return_targets(module_alias, &module);
            }
            // use path as alias（#414：单/多别名统一——每个别名各绑一份模块 record）
            (None, Some(aliases)) => {
                for module_alias in aliases {
                    self.ensure_import_name_free(&module_alias.name, path, path_span)?;
                    // 模块限定键登记：别名与模块键分离（`use lib as l` → l → lib）
                    self.module_namespaces
                        .insert(module_alias.name.clone(), path.to_string());
                    // #321 W1003：登记导入本地名与导出成员监视
                    self.note_body_import_members(&module_alias.name, &module, path_span);
                    let module_ty = self.module_as_struct_type(&module, &module_alias.name);
                    self.scope.add_var(
                        module_alias.name.clone(),
                        PolyType::mono(module_ty),
                        false,
                        module_alias.span,
                    );
                    self.register_module_return_targets(&module_alias.name, &module);
                }
                // E1113（#558）：限定调用键与别名无关（`use lib as l` 的调用
                // `l.f(...)` 仍按 `{path}.{f}` 查表）——整个 use 语句登记一次，
                // 多别名不重复
                self.register_qualified_call_facts(path, &module);
            }
            // use path.{a, b} / use path.{a as x}（#245：仅内联别名）
            (Some(item_names), _) => {
                // 逐项本地名一次收集（3.24.3 t3 F5）：别名解析只此一处。
                let locals = use_item_locals(item_names, item_aliases);
                for (i, item) in item_names.iter().enumerate() {
                    // 本地名：内联别名（#245）优先，名源位置随别名 token；
                    // 无别名时随项名 token——绑定与 use 行该项同源
                    let (local_name, local_span) = (&locals[i].0, locals[i].1);
                    // E5003：导出未找到（此前静默跳过，用户只看到下游 unknown variable）
                    let Some(export) = module.exports.get(&item.name).cloned() else {
                        return Err(Box::new(
                            ErrorCodeDefinition::export_not_found(&item.name, path)
                                .at(path_span)
                                .build(),
                        ));
                    };
                    // #414：同名字项导入两次直接报错（RFC-029 §导入冲突）
                    self.ensure_import_name_free(
                        local_name,
                        &format!("{path}.{}", item.name),
                        path_span,
                    )?;
                    // 子模块项是命名空间头（`use std.{io as printer}` 后
                    // `printer.println`）——模块限定键随导出携带的 full_path
                    // （同 TypeChecker 侧 #415 的登记判据）。函数/常量/类型项不是
                    // 命名空间，不入表。
                    if matches!(export.kind, ExportKind::SubModule) {
                        self.module_namespaces
                            .insert(local_name.to_string(), export.full_path.clone());
                        // E1113（#558）：子模块命名空间头的限定调用键同构登记——
                        // registry 直查与 export_type 的 SubModule 臂同一取模判据
                        if let Some(sub) = self.module_registry.get(&export.full_path).cloned() {
                            self.register_qualified_call_facts(&export.full_path, &sub);
                        }
                    }
                    // #321 W1003：登记导入本地名（内联别名优先）
                    self.note_body_import(local_name, path_span);
                    self.import_binding(local_name, local_span, &export, &module);
                    self.bind_imported_return_target(local_name, &module, &item.name);
                }
            }
        }
        Ok(())
    }
}
