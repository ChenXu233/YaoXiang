//! use/导入装配族：pass2 `use` elaboration 的登记面。
//!
//! 三块职责，全部只在 `checker` 模块内可见（`pub(super)` = 迁出前「模块内私有」的
//! 同一可见面，`sema::checker::*` 再导出面不变）：
//! - **导出装配**：整模块 / 别名 / 分组导入的模块 Struct 与逐导出登记
//!   （`register_module_as_struct` / `register_use_export` / `register_type_payload`，
//!   后者把类型导出载荷写进导入方三张表）；
//! - **W1003 未使用导入**：本地名登记、成员监视集、命中标记、模块尾汇总；
//! - **语义 token 的 use 根**：`add_use_module_root` 供 `semantic_tokens` 收集
//!   `use` 的命名空间根（分组/符号导入不算根）。
//!
//! 状态全走 `&mut self` 的既有字段（`imported_names` / `import_watch` /
//! `import_used` / `module_namespaces` / `env`），不新增字段、不新增判据。

use super::*;
use crate::frontend::core::types::mono::{Shape, StructBody};
use std::sync::Arc;

impl TypeChecker {
    /// 将模块注册为 Struct 类型（包含所有导出作为字段）
    /// native/未知导出的宽松类型占位（fresh var -> Void）。
    ///
    /// ponytail: std native FFI 边界本就丢类型精度，用宽松占位是诚实的永久状态，
    /// 不是临时 hack。用户模块走 export.mono_type 的完整真实类型。
    fn loose_native_type(&mut self) -> MonoType {
        MonoType::Fn {
            params: vec![self.env.solver().new_var()],
            return_type: Box::new(MonoType::Void),
        }
    }

    /// 导出的注册类型：有真实类型用真实的（用户模块），否则走宽松占位（native）。
    fn export_register_type(
        &mut self,
        export: &crate::frontend::module::Export,
    ) -> MonoType {
        let ty = export
            .mono_type
            .clone()
            .unwrap_or_else(|| self.loose_native_type());
        crate::frontend::module::qualify_export_type(&self.env.module_registry, export, ty)
    }

    pub(super) fn register_module_as_struct(
        &mut self,
        _module_path: &str,
        module_alias: &str,
        module: &crate::frontend::module::ModuleInfo,
    ) {
        let mut fields = Vec::new();
        for export in module.exports.values() {
            let field_ty = self.export_register_type(export);
            // 命名空间成员不是构造参数：旧表示用**空**默认值向量表达（required=0，
            // 任意实参数被接受）。单列无法表达长度不匹配，故逐字段写 `has_default`
            // 以保持旧 arity 行为（零行为；见提交信息的报告）。
            fields.push(crate::frontend::core::types::mono::StructFieldInfo {
                name: export.name.clone(),
                ty: field_ty,
                quantity: None,
                is_mut: false,
                has_default: true,
            });
        }
        let module_ty = MonoType::Struct(crate::frontend::core::types::mono::StructType::new(
            Nominal::flat(AsRef::<str>::as_ref(&(module_alias)))
                .expect("type name must be bare and non-empty"),
            Vec::new(),
            Arc::new(StructBody::new(Vec::new(), fields, HashMap::new(), vec![])),
            Shape::Synthetic,
        ));
        self.env.module_aliases.insert(module_alias.to_string());
        self.env
            .add_var(module_alias.to_string(), PolyType::mono(module_ty));
    }

    /// 注册单个导出
    /// - `use_alias`: 是否使用别名模式，为 true 时注册名为 prefix，否则为 export.name
    pub(super) fn register_use_export(
        &mut self,
        prefix: &str,
        export: &crate::frontend::module::Export,
        use_alias: bool,
        span: crate::util::span::Span,
    ) {
        let register_name = if use_alias {
            prefix.to_string()
        } else {
            export.name.clone()
        };

        match export.kind {
            crate::frontend::module::ExportKind::SubModule => {
                // 子模块作为命名空间
                let sub_module_path = export.full_path.clone();
                let mut fields = Vec::new();
                let mut payload_type_exports = Vec::new();
                if let Some(sub_module) = self.env.module_registry.get(&sub_module_path).cloned() {
                    for sub_export in sub_module.exports.values() {
                        let field_ty = self.export_register_type(sub_export);
                        // 同命名空间口径（旧表示为空默认值向量 ⇒ required=0）。
                        fields.push(crate::frontend::core::types::mono::StructFieldInfo {
                            name: sub_export.name.clone(),
                            ty: field_ty,
                            quantity: None,
                            is_mut: false,
                            has_default: true,
                        });
                        // 分组 use（`use std.{result}`）与整模块 use 同权：子模块内
                        // 带载荷的 Type 导出按裸名补镜像——裸名构造
                        // （`Result(Int, String)`）与 match 变体解构的变体集
                        // （sum_types）都依赖这份注册，与整模块导入臂同一规则。
                        if matches!(sub_export.kind, crate::frontend::module::ExportKind::Type)
                            && sub_export.type_payload.is_some()
                        {
                            payload_type_exports.push(sub_export.clone());
                        }
                    }
                }
                let module_ty =
                    MonoType::Struct(crate::frontend::core::types::mono::StructType::new(
                        Nominal::flat(AsRef::<str>::as_ref(&(export.name.clone())))
                            .expect("type name must be bare and non-empty"),
                        Vec::new(),
                        Arc::new(StructBody::new(Vec::new(), fields, HashMap::new(), vec![])),
                        Shape::Synthetic,
                    ));
                // 分组导入的子模块命名空间（`use std.{result}` 后 `result.nope`）
                // 同样按模块语义报 E1043。
                self.env.module_aliases.insert(register_name.clone());
                self.env.add_var(register_name, PolyType::mono(module_ty));
                for sub_export in &payload_type_exports {
                    self.register_use_export(&sub_export.name, sub_export, false, span);
                }
            }
            crate::frontend::module::ExportKind::Type => {
                // 类型导出：镜像本地类型定义，同时注册到类型空间与值空间，
                // 使构造（Point(...)）与字段访问（p.x）能解析结构体。
                // 类型空间已有同名（native 类型家族经 with_std 预载，如 std.result
                // 的 Error）时不得用宽松类型覆盖值空间——否则该名字在值位置
                // 不再解析为类型名，和类型实参报 E1002。
                if self.env.get_var(&register_name).is_some()
                    || self.env.types.contains_written(&register_name)
                {
                    return;
                }
                // 量词必须随导入类型表示一起落地（在 add_type/add_var **之前**）：
                // Registry 签名可能丢字段量词，构造 arity 与字段访问读的是这里。
                let ty = self.export_register_type(export);
                let ty = match export
                    .type_payload
                    .as_ref()
                    .and_then(|p| p.record_model.as_ref())
                {
                    Some(model) => {
                        crate::frontend::core::sema::record_model::apply_quantities(ty, Some(model))
                    }
                    None => ty,
                };
                let poly = PolyType::mono(ty);
                // 不透明声明没有 Struct/Enum 实体可供 TypeTable 推断；别名也使用定义方身份。
                match &poly.body {
                    MonoType::TypeRef(id)
                        if !id.module().is_empty() && id.project() == export.full_path =>
                    {
                        self.env.add_type_with_identity(
                            register_name.clone(),
                            poly.clone(),
                            id.clone(),
                        );
                    }
                    _ => self.env.add_type(register_name.clone(), poly.clone()),
                }
                // 定义名同源镜像：IR/构造 arity 按定义名查（B.4 §五.4）。
                if let Some(model) = export
                    .type_payload
                    .as_ref()
                    .and_then(|payload| payload.record_model.as_ref())
                {
                    if model.name != register_name {
                        self.env.add_type(model.name.clone(), poly.clone());
                    }
                }
                // #524 甲案：谓词 def 随导出携带、按 use 门控在此并入导入方
                // `env.predicate_defs`（模板面：正格化 `IsPositive(N)` → `N > 0`），
                // 并同构登记 proof-fn 形态变量（剥基类型面：`proof_fn_bases` 的
                // 判据源）——两样与本地面 `add_type_definition` 的登记产物完全
                // 同权（vars 最终值同为 Fn 形态，Struct poly 只留类型空间）。
                // 门控即调用面：本函数只被 use 语句选中的导出调用，未导入的
                // 谓词不进表 ⇒ 解析失败（正确行为，2026-11-03 用户裁决）。
                if let Some(def) = &export.predicate_def {
                    // 模板面（#524 甲案，语义不变）：def 按 use 门控并入
                    // `env.predicate_defs`——正格化（`try_resolve` 阶段 1 /
                    // `refine_predicate_from_ast_args` 臂 1）的唯一模板源。
                    self.env
                        .predicate_defs
                        .insert(register_name.clone(), def.clone());
                }
                if let Some(params) = &export.proof_fn_params {
                    // #527/#551：单参数与多参数谓词**同通道**——形参清单随导出
                    // 携带（定义方 vars 的已登记形态直读，`orchestrator::
                    // extract_module_info`）。经形态构造单源 `proof_fn_type`
                    // 重建**与本地面 `add_type_definition`（RFC-027 Phase 2.5
                    // 分支）完全同构**的 proof-fn 形态变量——「导入谓词与本地面
                    // 同权」（#524 甲案）在全部 proof-fn 形态成立。
                    // #551 前单参数形态曾按 `def.param_type` 重建：无标注形参时
                    // `collect_predicate_defs` 的 Int(64) 默认值会造出本地面没有
                    // 的形参表（本地面 Phase 2.5 臂丢弃无标注形参）——两臂构造
                    // 的 Fn 形态分歧，本地拒绝、导入放行。
                    // **不并入 `env.predicate_defs`**（上面的 def 臂才是模板面
                    // 入口）：多参数谓词在本地面的第零遍同样不登记——导入面
                    // 照抄即同权，E1093 设计面不扩权（多参数的元数检查走
                    // `lookup_proof_fn_base_type` 按全形参判）。
                    self.env.add_var(
                        register_name.clone(),
                        PolyType::mono(
                            crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_type(
                                params,
                            ),
                        ),
                    );
                } else if let Some(def) = &export.predicate_def {
                    // 兜底（#524 原构造）：vars 直读拿不到形态的路径（导出面
                    // 未走 `extract_module_info` 的构造点——现网导出面全部经它
                    // 或显式双 None，常态不达）按 def.param_type 重建。
                    // 第三类（不达本臂，列于此防误读）：Assign 形态谓词的
                    // Function/Constant 导出——kind 非 Type 不进 Type 臂，
                    // `proof_fn_params` 恒 None，其 proof-fn 形态变量由导出
                    // `mono_type` 直读携带（下方 `_ =>` 臂 `export_register_type`
                    // 原样入值空间），def 并入模板面即同权，无需重建。
                    self.env
                        .add_var(
                            register_name.clone(),
                            PolyType::mono(crate::frontend::core::sema::predicate_resolver::PredicateDef::proof_fn_type(
                                std::slice::from_ref(&def.param_type),
                            )),
                        );
                } else {
                    self.env.add_var(register_name.clone(), poly);
                }
                // 跨模块类型传播：恢复定义方三张表（泛型模板 / 和类型变体 /
                // 接口实现登记）——变体构造、match 变体解构、`?` 与运算符
                // 分发的唯一判据都在这三张表里
                self.register_type_payload(&register_name, export, span);
            }
            _ => {
                // 如果变量已存在（比如已经是 Struct 类型），则跳过
                if self.env.get_var(&register_name).is_some() {
                    return;
                }
                let ty = self.export_register_type(export);
                self.env.add_var(register_name.clone(), PolyType::mono(ty));
                // #524 甲案：Assign 形态谓词（Function 导出，mono_type 已是
                // proof-fn 形态）只差约束体模板——def 同样按 use 门控并入，
                // 模板面与 TypeDefinition 形态同权，不降级为不透明 Call。
                if let Some(def) = &export.predicate_def {
                    self.env.predicate_defs.insert(register_name, def.clone());
                }
            }
        }
    }

    /// 跨模块类型传播：把类型导出载荷写入导入方 env 的三张表
    /// （`generic_type_defs` / `sum_types` / `interface_impl_registry`）。
    /// 无载荷（普通记录类型导出、native 导出）为空操作。
    fn register_type_payload(
        &mut self,
        name: &str,
        export: &crate::frontend::module::Export,
        span: crate::util::span::Span,
    ) {
        let Some(payload) = &export.type_payload else {
            return;
        };
        // B.4 §五.1①：完整性校验——重算模型指纹，不符即硬错误且不注册。
        if let Some(model) = &payload.record_model {
            if model.signature_hash() != payload.signature_hash {
                self.add_error(
                    crate::util::diagnostic::ErrorCodeDefinition::import_error(
                        &export.full_path,
                        "证据载荷指纹不一致",
                    )
                    .at(span)
                    .build(),
                );
                return;
            }
        }
        if let Some(def) = &payload.type_def {
            self.env.add_generic_type_def(name.to_string(), def.clone());
        }
        if !payload.sum_variants.is_empty() {
            self.env
                .add_sum_type(name.to_string(), payload.sum_variants.clone());
        }
        for (interface_name, entry) in &payload.interface_impls {
            let mut entry = entry.clone();
            if matches!(interface_name.as_str(), "Dup" | "Drop") {
                if let Some((module, _)) = export.full_path.rsplit_once('.') {
                    if let Some(identity) = crate::frontend::core::types::identity::Nominal::item(
                        module,
                        &entry.impl_type,
                    ) {
                        for arg in &mut entry.args {
                            match arg {
                                crate::frontend::core::types::MonoType::TypeRef(name)
                                    if name.module().is_empty()
                                        && name.bare() == entry.impl_type =>
                                {
                                    *name = identity.clone();
                                }
                                crate::frontend::core::types::MonoType::Struct(ty)
                                    if ty.identity.module().is_empty()
                                        && ty.identity.bare() == entry.impl_type =>
                                {
                                    ty.identity = identity.clone();
                                }
                                crate::frontend::core::types::MonoType::Enum(ty)
                                    if ty.name.module().is_empty()
                                        && ty.name.bare() == entry.impl_type =>
                                {
                                    ty.name = identity.clone();
                                }
                                crate::frontend::core::types::MonoType::Generic {
                                    name, ..
                                } if name.module().is_empty() && name.bare() == entry.impl_type => {
                                    *name = identity.clone();
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            self.env.add_interface_impl(interface_name, entry);
        }
        // B.4 §五.1②：恢复记录模型（本地名键 + 定义名同源双键）。
        if let Some(model) = &payload.record_model {
            let mut imported = model.clone();
            imported.from_payload = true;
            // 键 = 身份：本地名与定义名两个写名解析到同一身份（同一模型只有一条）。
            self.env.add_record_model(name, imported.clone());
            if name != model.name {
                self.env.add_record_model(&model.name, imported);
            }
            // 量词同源（B.2/B.4）：导入类型表示可能来自 Registry 签名（字段
            // quantity 未随模型携带）；用刚恢复的模型把 witness 量词写回
            // `types`/`vars` 的同名 Struct，构造 arity 与字段访问共享这一份。
            for key in [name, model.name.as_str()] {
                for poly in [self.env.types.get_mut(key), self.env.vars.get_mut(key)]
                    .into_iter()
                    .flatten()
                {
                    if let crate::frontend::core::types::mono::MonoType::Struct(structure) =
                        &mut poly.body
                    {
                        // 装配期写点：字段表按 args 现算 ⇒ 改完重建一份 body（共享时 Arc::make_mut 分叉），
                        // 不再有『就地改定义体』的通道。
                        let mut fields = structure.instantiated_fields();
                        for (index, field) in fields.iter_mut().enumerate() {
                            if model.is_witness(index) {
                                field.quantity = Some(crate::ast::Quantity::Zero);
                            }
                        }
                        *structure = crate::frontend::core::types::mono::StructType::new(
                            structure.identity.clone(),
                            structure.args.clone(),
                            Arc::new(StructBody::new(
                                structure.body.params.clone(),
                                fields,
                                structure.body.methods.clone(),
                                structure.body.interfaces.clone(),
                            )),
                            structure.shape,
                        );
                    }
                }
            }
        }
    }

    /// #321 W1003：登记导入的本地名（pass2 use elaboration 处调用；
    /// 重复登记由发射处按名去重，首次出现的位置优先呈现）
    pub(super) fn record_import_name(
        &mut self,
        name: &str,
        span: crate::util::span::Span,
    ) {
        self.imported_names.push((name.to_string(), span));
        self.import_watch.insert(name.to_string(), name.to_string());
    }

    /// #321 W1003：整体导入（`use std.io` / `use std.io as i`）的成员监视——
    /// 导出成员名（print 等）解析命中同样使模块别名视为已使用，
    /// 覆盖"导入模块后裸调导出函数"的常见形态（native 注册路径）。
    pub(super) fn watch_import_members(
        &mut self,
        alias: &str,
        module: &crate::frontend::module::ModuleInfo,
    ) {
        for name in module.exports.keys() {
            self.import_watch.insert(name.clone(), alias.to_string());
        }
    }

    /// #321 W1003：pass2 解析点命中监视集时标记对应导入已使用
    pub(super) fn note_import_use(
        &mut self,
        name: &str,
    ) {
        if let Some(report_as) = self.import_watch.get(name) {
            let report_as = report_as.clone();
            self.import_used.insert(report_as);
        }
    }

    /// #321 W1003：汇总未使用导入（模块级 + 函数体级），产出 Warning 诊断。
    ///
    /// 使用判定三层并集：① 表达式解析（body_checker 导入监视集命中，作用域
    /// 感知）；② pass2 解析点（外部绑定等）；③ 语法级兜底
    /// [`DeadCodeAnalyzer::collect_ident_refs`]——match 模式、spawn 体、类型
    /// 注解等 Var 推断臂看不到的引用位置，宁多收（漏报方向）不漏收（误报方向）。
    /// 诊断进 TypeCheckResult.warnings 通道——混入 diagnostics 会被管线按错误
    /// 计数，破坏非阻断契约。
    pub(super) fn collect_unused_import_warnings(
        &mut self,
        module: &crate::ast::Module,
    ) -> Vec<Diagnostic> {
        let (body_imports, used_refs) = match self.body_checker.as_mut() {
            Some(bc) => bc.drain_import_tracking(),
            None => (Vec::new(), HashSet::new()),
        };
        let mut used = used_refs;
        // pass2 解析点（外部绑定等）标记的已使用名与 body 侧并集
        used.extend(std::mem::take(&mut self.import_used));
        // 语法级兜底：模式/类型注解/spawn 体等位置的标识符引用
        used.extend(super::super::passes::dead_code::DeadCodeAnalyzer::collect_ident_refs(module));
        let mut seen = HashSet::new();
        let mut warnings = Vec::new();
        for (name, span) in self.imported_names.iter().chain(body_imports.iter()) {
            if used.contains(name) || !seen.insert(name.clone()) {
                continue;
            }
            warnings.push(ErrorCodeDefinition::unused_import(name).at(*span).build());
        }
        warnings
    }

    pub(super) fn add_use_module_root(
        &self,
        imported_module_roots: &mut HashSet<String>,
        path: &str,
        items: &Option<Vec<crate::ast::SpannedIdent>>,
        alias: &Option<Vec<crate::ast::SpannedIdent>>,
    ) {
        if items.is_some() {
            return;
        }

        if self.env.module_registry.has_module(path) {
            if let Some(aliases) = alias {
                if aliases.len() == 1 {
                    imported_module_roots.insert(aliases[0].name.clone());
                    return;
                }
            }

            if let Some(last) = path.split('.').next_back() {
                if !last.is_empty() {
                    imported_module_roots.insert(last.to_string());
                }
            }
            return;
        }

        // use std.io.print / use std.io.print as p 属于符号导入，不是命名空间根
        if let Some(dot_pos) = path.rfind('.') {
            let module_path = &path[..dot_pos];
            if self.env.module_registry.has_module(module_path) {
                return;
            }
        }

        // 回退策略：未知路径按旧行为处理
        if let Some(aliases) = alias {
            if aliases.len() == 1 {
                imported_module_roots.insert(aliases[0].name.clone());
                return;
            }
        }
        if let Some(last) = path.split('.').next_back() {
            if !last.is_empty() {
                imported_module_roots.insert(last.to_string());
            }
        }
    }
}
